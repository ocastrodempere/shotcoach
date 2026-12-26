"""Match mode: fixed-camera match video -> match analytics dataset.

Pipeline (all local, CPU):
  scan ball centroids -> split tracked runs into flight windows -> fit each
  flight (x linear, y quadratic in time) -> keep windows whose descending
  branch reaches the calibrated rim -> make/miss + miss type -> project the
  release point onto the court with a 4-point paint homography (with release
  height correction) -> zone, distance, parabola metrics, xFG -> match.json
  in the same schema the analytics UI consumes (shotcoach.match.v1).

Only shots are inferred from the video. Rebounds, fouls, turnovers, assists
and player identity are not guessed: the coach assigns players and fixes any
shot in the review screen, which rewrites the same event list.
"""

from __future__ import annotations

import json
import math
import time
from datetime import date
from pathlib import Path
from typing import Callable

import cv2
import numpy as np

# FIBA half-court geometry in metres. Court frame: x across the width
# (-7.5 left .. +7.5 right), z from the baseline (0) to half-court (14).
HOOP_X = 0.0
HOOP_Z = 1.575
RIM_HEIGHT = 3.05
RIM_RADIUS_M = 0.225
COURT_HALF_WIDTH = 7.5
COURT_LENGTH = 14.0
PAINT_HALF = 2.45
PAINT_LEN = 5.8
THREE_RADIUS = 6.75
CORNER_X = 6.6
CORNER_Z = HOOP_Z + math.sqrt(THREE_RADIUS * THREE_RADIUS - CORNER_X * CORNER_X)

STAGES = [
    ("scan", "Escaneo del vídeo", "Detección del balón (modelo PTZ propio, D-FINE, YOLOv8n o color HSV) y, con cámara móvil, seguimiento del encuadre por homografía sobre el parqué."),
    ("flights", "Segmentación de vuelos", "Los puntos del balón se agrupan en vuelos y se ajusta la parábola de cada uno."),
    ("shots", "Clasificación de tiros", "Anotado o fallado por geometría balón-aro; tipo de fallo y descarte de pases y botes."),
    ("metrics", "Posición y métricas", "Homografía de la pintura, altura de salida, distancia, zona, ángulo de entrada y xFG."),
    ("write", "Generación del dataset", "Eventos de tiro, acciones (ataques, bloqueos, saques…), marcador, cuartos y match.json listo para la interfaz."),
]

_ORANGE_LO = np.array([5, 70, 70])
_ORANGE_HI = np.array([24, 255, 255])


class YoloBallDetector:
    """COCO sports-ball detector (YOLOv8n ONNX) returning the ball centroid.

    Used in real gym footage, where the wooden floor shares the ball's hue
    and colour segmentation alone locks onto the floor/posters.
    """

    def __init__(self, model_path, conf: float = 0.25):
        import onnxruntime as ort

        self.session = ort.InferenceSession(str(model_path), providers=["CPUExecutionProvider"])
        self.input_name = self.session.get_inputs()[0].name
        self.conf = conf

    def __call__(self, frame: np.ndarray):
        size = 640
        h, w = frame.shape[:2]
        scale = min(size / w, size / h)
        nw, nh = int(round(w * scale)), int(round(h * scale))
        canvas = np.full((size, size, 3), 114, dtype=np.uint8)
        resized = cv2.resize(frame, (nw, nh))
        pad_x, pad_y = (size - nw) // 2, (size - nh) // 2
        canvas[pad_y:pad_y + nh, pad_x:pad_x + nw] = resized
        blob = cv2.cvtColor(canvas, cv2.COLOR_BGR2RGB).astype(np.float32) / 255.0
        blob = np.transpose(blob, (2, 0, 1))[None, :, :, :]
        pred = self.session.run(None, {self.input_name: blob})[0][0].T  # (8400, 84)
        scores = pred[:, 36]  # 4 box coords + COCO class 32 (sports ball)
        boxes = []
        for (cx, cy, bw, bh), s in zip(pred[:, :4], scores):
            if s >= self.conf:
                boxes.append([cx - bw / 2, cy - bh / 2, bw, bh, float(s)])
        if not boxes:
            return None
        idx = cv2.dnn.NMSBoxes([[b[0], b[1], b[2], b[3]] for b in boxes],
                               [b[4] for b in boxes], self.conf, 0.45)
        if len(idx) == 0:
            return None
        x, y, bw, bh = boxes[int(idx.flatten()[0])][:4]
        cx = (x + bw / 2 - pad_x) / scale
        cy = (y + bh / 2 - pad_y) / scale
        return (float(cx), float(cy))


def _clamp(v: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, v))


def _apply(H, x: float, y: float) -> tuple[float, float]:
    v = H @ np.array([x, y, 1.0])
    return (float(v[0] / v[2]), float(v[1] / v[2]))


# ── Calibration ─────────────────────────────────────────────────────────────
class _Camera:
    """Pinhole camera recovered from the 4 paint corners.

    The floor homography (image px -> court metres) plus the assumption of a
    centred principal point and square pixels gives the focal length, the
    rotation/translation and therefore the projection of any 3D point
    (x across, y height, z from baseline). That lets us place the ball on the
    court at a given height (release 2.1 m, rim 3.05 m) instead of assuming
    the ball is on the floor.
    """

    def __init__(self, paint, width: int, height: int, rim=None):
        self.width = width
        self.height = height
        src = np.array([[p[0] * width, p[1] * height] for p in paint], dtype=np.float32)
        dst = np.array(
            [[-PAINT_HALF, 0.0], [PAINT_HALF, 0.0], [-PAINT_HALF, PAINT_LEN], [PAINT_HALF, PAINT_LEN]],
            dtype=np.float32,
        )
        H = cv2.getPerspectiveTransform(src, dst)
        if not np.all(np.isfinite(H)):
            raise ValueError("Calibración de pintura degenerada: marca las 4 esquinas de la pintura")
        G = np.linalg.inv(H)
        cx, cy = width / 2.0, height / 2.0
        g1, g2 = G[:, 0], G[:, 1]
        u1, v1, c1 = g1[0] - cx * g1[2], g1[1] - cy * g1[2], g1[2]
        u2, v2, c2 = g2[0] - cx * g2[2], g2[1] - cy * g2[2], g2[2]
        f2 = None
        denom = c2 * c2 - c1 * c1
        if abs(denom) > 1e-12:
            cand = (u1 * u1 + v1 * v1 - u2 * u2 - v2 * v2) / denom
            if cand > 0:
                f2 = cand
        if f2 is None and abs(c1 * c2) > 1e-12:
            cand = -(u1 * u2 + v1 * v2) / (c1 * c2)
            if cand > 0:
                f2 = cand
        if f2 is None or not ((0.15 * width) ** 2 <= f2 <= (6.0 * width) ** 2):
            f2 = (0.9 * width) ** 2
        f = math.sqrt(f2)

        def pose(focal: float):
            K = np.array([[focal, 0.0, cx], [0.0, focal, cy], [0.0, 0.0, 1.0]])
            M = np.linalg.inv(K) @ G
            # Cheirality: the court must be in front of the camera. The
            # homography sign is arbitrary, so flip it when the paint centre
            # lands behind the image plane.
            probe = M @ np.array([0.0, 0.5 * PAINT_LEN, 1.0])
            if probe[2] < 0:
                M = -M
            scale = 2.0 / (np.linalg.norm(M[:, 0]) + np.linalg.norm(M[:, 1]))
            r1 = M[:, 0] * scale
            r2 = M[:, 1] * scale
            t = M[:, 2] * scale
            r3 = np.cross(r2, r1)
            return K @ np.column_stack([r1, r3, r2, t])

        if rim is not None:
            # The rim (0, 3.05, 1.575) is a known 3D point above the floor:
            # use it to pick the focal length that projects it onto the
            # marked rim pixel. Falls back to the homography estimate when
            # the rim is not given.
            ru, rv = float(rim["u"]) * width, float(rim["v"]) * height
            best = None
            for cand in np.geomspace(0.3 * width, 4.0 * width, 90):
                P = pose(float(cand))
                v = P @ np.array([HOOP_X, RIM_HEIGHT, HOOP_Z, 1.0])
                if v[2] <= 1e-6:
                    continue
                err = math.hypot(v[0] / v[2] - ru, v[1] / v[2] - rv)
                if best is None or err < best[0]:
                    best = (err, float(cand))
            if best is not None:
                lo, hi = best[1] * 0.85, best[1] * 1.15
                for cand in np.linspace(lo, hi, 60):
                    P = pose(float(cand))
                    v = P @ np.array([HOOP_X, RIM_HEIGHT, HOOP_Z, 1.0])
                    if v[2] <= 1e-6:
                        continue
                    err = math.hypot(v[0] / v[2] - ru, v[1] / v[2] - rv)
                    if err < best[0]:
                        best = (err, float(cand))
                f = best[1]
        self.P3 = pose(f)
        self.H = H
        self.focal = f
        self._h_cache: dict[float, np.ndarray] = {}

    def _Hh_inv(self, height: float) -> np.ndarray:
        key = round(float(height), 3)
        if key not in self._h_cache:
            Hh = np.column_stack([self.P3[:, 0], self.P3[:, 2], self.P3[:, 3] + height * self.P3[:, 1]])
            self._h_cache[key] = np.linalg.inv(Hh)
        return self._h_cache[key]

    def court_at(self, px: float, py: float, height: float) -> tuple[float, float]:
        v = self._Hh_inv(height) @ np.array([px, py, 1.0])
        return (float(v[0] / v[2]), float(v[1] / v[2]))

    def project(self, x: float, y: float, z: float):
        v = self.P3 @ np.array([x, y, z, 1.0])
        if v[2] <= 1e-6:
            return None
        return (float(v[0] / v[2]), float(v[1] / v[2]))

    def vertical_scale(self, x: float, z: float, height: float) -> float:
        a = self.project(x, height, z)
        b = self.project(x, height + 1.0, z)
        if a is None or b is None:
            return 20.0
        return max(1.0, math.hypot(a[0] - b[0], a[1] - b[1]))


# ── Court zones (real FIBA half-court) ──────────────────────────────────────
def zone_for(x: float, z: float, shot_type: str = "2P") -> str:
    if shot_type == "FT":
        return "ft"
    dx = x - HOOP_X
    dz = z - HOOP_Z
    dist = math.hypot(dx, dz)
    if abs(x) >= CORNER_X and z <= CORNER_Z:
        return "corner_l" if x < 0 else "corner_r"
    if dist > THREE_RADIUS:
        if abs(x) <= PAINT_HALF:
            return "three_c"
        return "three_l" if x < 0 else "three_r"
    if abs(x) <= PAINT_HALF:
        return "paint_center" if z <= PAINT_LEN else "mid_center"
    if z - HOOP_Z <= abs(x):
        return "wing_l_top" if x < 0 else "wing_r_top"
    return "wing_l_mid" if x < 0 else "wing_r_mid"


def shot_type_for(zone: str) -> str:
    if zone == "ft":
        return "FT"
    return "3P" if zone in ("corner_l", "corner_r", "three_l", "three_c", "three_r") else "2P"


def points_for(shot_type: str) -> int:
    return 3 if shot_type == "3P" else 1 if shot_type == "FT" else 2


def xfg_for(shot_type: str, zone: str, distance_m: float) -> float:
    """Simple expected-field-goal model (zone + distance)."""
    if shot_type == "FT":
        return 0.76
    if shot_type == "3P":
        base = 0.37 if zone in ("corner_l", "corner_r") else 0.36
        return round(_clamp(base - 0.025 * max(0.0, distance_m - THREE_RADIUS), 0.22, 0.40), 3)
    return round(_clamp(0.58 - 0.035 * max(0.0, distance_m - 1.5), 0.30, 0.60), 3)


def _court_uv(x: float, z: float) -> tuple[float, float]:
    return (round((x + COURT_HALF_WIDTH) / (2 * COURT_HALF_WIDTH), 4), round(z / COURT_LENGTH, 4))


# ── Ball detection ──────────────────────────────────────────────────────────
def _orange_mask(frame: np.ndarray) -> np.ndarray:
    hsv = cv2.cvtColor(frame, cv2.COLOR_BGR2HSV)
    mask = cv2.inRange(hsv, _ORANGE_LO, _ORANGE_HI)
    return cv2.morphologyEx(mask, cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))


def _candidates_from_mask(mask: np.ndarray, shape) -> list[tuple[float, float, float, float]]:
    """Round blobs in an orange mask: (cx, cy, area, roundness)."""
    contours, _ = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    h, w = shape[:2]
    out = []
    for cnt in contours:
        area = cv2.contourArea(cnt)
        if area < 10 or area > 0.02 * w * h:
            continue
        (cx, cy), r = cv2.minEnclosingCircle(cnt)
        if r <= 0:
            continue
        roundness = area / (math.pi * r * r)
        if roundness < 0.28:
            continue
        out.append((float(cx), float(cy), float(area), float(roundness)))
    return out


class _HsvTracker:
    """Picks the moving orange blob that continues the current track.

    A running background model of orange pixels removes fixed orange objects
    (the rim, a poster, a cone) while keeping the ball even when it is slow
    at the apex of its arc or overlaps the rim.
    """

    def __init__(self, width: int):
        self.width = width
        self.last: tuple[int, float, float] | None = None
        self.vx = 0.0
        self.vy = 0.0
        self.bg: np.ndarray | None = None

    def __call__(self, frame: np.ndarray, frame_idx: int, fps: float):
        mask = _orange_mask(frame)
        cur = mask.astype(np.float32) / 255.0
        if self.bg is None or self.bg.shape != cur.shape:
            self.bg = cur.copy()
        else:
            self.bg = self.bg * 0.96 + cur * 0.04
        static = (self.bg > 0.5).astype(np.uint8) * 255
        moving = cv2.bitwise_and(mask, cv2.bitwise_not(static))
        cands = _candidates_from_mask(moving, frame.shape)
        if not cands:
            return None
        if self.last is not None:
            gap = (frame_idx - self.last[0]) / fps
            if gap <= 0.8:
                px = self.last[1] + self.vx * gap
                py = self.last[2] + self.vy * gap
                gate = max(0.06 * self.width, 24.0) + math.hypot(self.vx, self.vy) * gap * 0.6
                best = None
                best_d = gate
                for cx, cy, area, roundness in cands:
                    d = math.hypot(cx - px, cy - py)
                    if d < best_d:
                        best_d = d
                        best = (cx, cy)
                if best is not None:
                    self._update(frame_idx, best[0], best[1], fps)
                    return best
        cx, cy, area, roundness = max(cands, key=lambda c: c[2] * c[3])
        self._update(frame_idx, cx, cy, fps)
        return (cx, cy)

    def _update(self, frame_idx: int, x: float, y: float, fps: float):
        if self.last is not None:
            dt = (frame_idx - self.last[0]) / fps
            if 0 < dt <= 0.8:
                self.vx = (x - self.last[1]) / dt
                self.vy = (y - self.last[2]) / dt
        self.last = (frame_idx, x, y)


class _DfineAdapter:
    def __init__(self, detector):
        self.detector = detector

    def __call__(self, frame, _idx, _fps):
        return self.detector.detect(frame)


class _HybridAdapter:
    """Camera-specific ball model for the ball, D-FINE for people and rims."""

    def __init__(self, ball_detector, scene_detector=None):
        self.ball_detector = ball_detector
        self.scene_detector = scene_detector
        self._pool = None

    def __call__(self, frame, _idx, _fps):
        if self.scene_detector is None:
            return {"balls": self.ball_detector.detect(frame)["balls"], "rims": [], "persons": []}
        if self._pool is None:
            from concurrent.futures import ThreadPoolExecutor

            self._pool = ThreadPoolExecutor(max_workers=2)
        scene_f = self._pool.submit(self.scene_detector.detect, frame)
        ball_f = self._pool.submit(self.ball_detector.detect, frame)
        out = scene_f.result()
        out["balls"] = ball_f.result()["balls"]
        return out


class _RefTracker:
    """Follows the ball in reference-frame pixels across sampled frames.

    The camera tracker maps every ball candidate to reference-frame
    coordinates first, so the ball moves smoothly even while the camera pans
    or zooms. Candidates are gated around the predicted position; when the
    track is lost the most confident candidate re-acquires it.
    """

    def __init__(self, width: int):
        self.width = width
        self.last: tuple[int, float, float] | None = None
        self.vx = 0.0
        self.vy = 0.0

    def update(self, frame_idx: int, cands: list[tuple[float, float, float]], fps: float):
        if not cands:
            return None
        if self.last is not None:
            gap = (frame_idx - self.last[0]) / fps
            if 0 < gap <= 0.7:
                px = self.last[1] + self.vx * gap
                py = self.last[2] + self.vy * gap
                gate = max(0.055 * self.width, 26.0) + math.hypot(self.vx, self.vy) * gap * 0.75
                best = None
                best_score = -1e9
                for x, y, conf in cands:
                    d = math.hypot(x - px, y - py)
                    if d > gate:
                        continue
                    score = conf - 0.45 * d / gate
                    if score > best_score:
                        best_score = score
                        best = (x, y)
                if best is not None:
                    self._update(frame_idx, best[0], best[1], fps)
                    return best
        x, y, conf = max(cands, key=lambda c: c[2])
        if conf < 0.35:
            return None
        self._update(frame_idx, x, y, fps)
        return (x, y)

    def _update(self, frame_idx: int, x: float, y: float, fps: float):
        if self.last is not None:
            dt = (frame_idx - self.last[0]) / fps
            if 0 < dt <= 0.7:
                nvx = (x - self.last[1]) / dt
                nvy = (y - self.last[2]) / dt
                self.vx = 0.55 * self.vx + 0.45 * nvx
                self.vy = 0.55 * self.vy + 0.45 * nvy
            else:
                self.vx = 0.0
                self.vy = 0.0
        self.last = (frame_idx, x, y)


def _torso_hue(frame: np.ndarray, x1: float, y1: float, x2: float, y2: float):
    """Dominant saturated hue of the torso region of a person box."""
    h, w = frame.shape[:2]
    bw, bh = x2 - x1, y2 - y1
    if bw < 4 or bh < 8:
        return None
    tx1 = int(max(0, x1 + 0.2 * bw))
    tx2 = int(min(w, x2 - 0.2 * bw))
    ty1 = int(max(0, y1 + 0.15 * bh))
    ty2 = int(min(h, y1 + 0.55 * bh))
    if tx2 - tx1 < 3 or ty2 - ty1 < 3:
        return None
    crop = frame[ty1:ty2, tx1:tx2]
    hsv = cv2.cvtColor(crop, cv2.COLOR_BGR2HSV)
    sat = hsv[:, :, 1]
    val = hsv[:, :, 2]
    mask = (sat >= 70) & (val >= 50)
    if int(mask.sum()) < 12:
        return None
    hues = hsv[:, :, 0][mask]
    hist = np.bincount(hues, minlength=180)
    return float(int(np.argmax(hist)))


def _make_detector(config: dict, width: int, prefer_dfine: bool = False):
    """Return (callable(frame, frame_idx, fps) -> (x, y) | dict | None, name)."""
    choice = str(config.get("detector", "auto")).lower()
    if choice in ("ballnet", "ptz"):
        model_path = Path(config.get("ballnetModelPath") or "data/models/ballnet-ptz.onnx")
        if not model_path.exists():
            raise FileNotFoundError(model_path)
        from shotcoach.ballnet import BallNetDetector

        ball_det = BallNetDetector(model_path, conf=float(config.get("ballnetConf", 0.25)), imgsz=int(config.get("ballnetImgsz", 960)))
        scene_det = None
        dfine_path = Path(config.get("dfineModelPath") or "data/models/dfine-s-ball-fp16.onnx")
        if dfine_path.exists():
            try:
                from shotcoach.dfine import DfineDetector

                scene_det = DfineDetector(dfine_path, conf=float(config.get("dfineConf", 0.25)))
            except Exception:
                scene_det = None
        return _HybridAdapter(ball_det, scene_det), "ballnet"
    if choice == "dfine" or (choice == "auto" and prefer_dfine):
        model_path = Path(config.get("dfineModelPath") or "data/models/dfine-s-ball-fp16.onnx")
        if model_path.exists():
            try:
                from shotcoach.dfine import DfineDetector

                det = DfineDetector(model_path, conf=float(config.get("dfineConf", 0.25)))
                return _DfineAdapter(det), "dfine"
            except Exception:
                if choice == "dfine":
                    raise
        elif choice == "dfine":
            raise FileNotFoundError(model_path)
    if choice in ("auto", "yolo"):
        model_path = Path(config.get("modelPath") or "data/models/yolov8n.onnx")
        if model_path.exists():
            try:
                yolo = YoloBallDetector(model_path)
                return (lambda frame, _idx, _fps: yolo(frame)), "yolo"
            except Exception:
                if choice == "yolo":
                    raise
    tracker = _HsvTracker(width)
    return tracker, "hsv"


def _scan_chunks(
    input_path: Path,
    stride: int,
    scan_width: int,
    detector,
    fps: float,
    chunk_frames: float,
    num_chunks: int,
    total_frames: int = 0,
    progress=None,
    frame_map: dict | None = None,
    tracker=None,
    details_sink: list | None = None,
    cam=None,
    work_h: int = 0,
):
    """Scan the video chunk by chunk, yielding (chunk_index, points, last_frame, eof).

    Frames that are not sampled only call ``cap.grab()``; ``cap.retrieve()``
    (colour conversion) runs only on sampled frames.

    With ``frame_map`` (frame index -> homography frame->reference) the
    detector may return a dict with ``balls`` / ``persons``; ball candidates
    are mapped to reference-frame pixels and followed by ``tracker``, and
    person detections are mapped to court coordinates into ``details_sink``.
    """
    cap = cv2.VideoCapture(str(input_path))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {input_path}")
    orig_w = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
    orig_h = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
    idx = 0
    eof = False
    tracking = frame_map is not None
    try:
        for k in range(num_chunks):
            end_frame = int(round((k + 1) * chunk_frames)) if k < num_chunks - 1 else None
            chunk_start = idx
            if end_frame is not None:
                chunk_len = max(1, end_frame - chunk_start)
            elif total_frames > chunk_start:
                chunk_len = total_frames - chunk_start
            else:
                chunk_len = max(1, int(round(chunk_frames)))
            chunk_points: list[tuple[int, float, float]] = []
            while not eof:
                if end_frame is not None and idx >= end_frame:
                    break
                if not cap.grab():
                    eof = True
                    break
                if idx % stride == 0:
                    ok, frame = cap.retrieve()
                    if not ok:
                        eof = True
                        break
                    if orig_w > scan_width:
                        small = cv2.resize(frame, (scan_width, int(orig_h * scan_width / orig_w)))
                    else:
                        small = frame
                    hit = detector(small, idx, fps)
                    if tracking:
                        Hinv = frame_map.get(idx)
                        if Hinv is not None and hit is not None:
                            scale = orig_w / small.shape[1]
                            if isinstance(hit, dict):
                                cands = []
                                for bx, by, bc, _bw, _bh in hit.get("balls", []):
                                    rx, ry = _apply(Hinv, bx * scale, by * scale)
                                    if math.isfinite(rx) and math.isfinite(ry):
                                        cands.append((rx, ry, bc))
                                if tracker is not None:
                                    best = tracker.update(idx, cands, fps)
                                    if best is not None:
                                        chunk_points.append((idx, best[0], best[1]))
                                if details_sink is not None and cam is not None:
                                    persons = []
                                    for x1, y1, x2, y2, pc in hit.get("persons", []):
                                        if pc < 0.4:
                                            continue
                                        bh = (y2 - y1) * scale
                                        if bh < 0.05 * (work_h or orig_h):
                                            continue
                                        fx = (x1 + x2) * 0.5 * scale
                                        fy = y2 * scale
                                        rx, ry = _apply(Hinv, fx, fy)
                                        if not (math.isfinite(rx) and math.isfinite(ry)):
                                            continue
                                        cx_, cz_ = cam.court_at(rx, ry, 0.0)
                                        if not (math.isfinite(cx_) and math.isfinite(cz_)):
                                            continue
                                        if abs(cx_) > 10.5 or cz_ < -3.0 or cz_ > 17.0:
                                            continue
                                        persons.append({
                                            "x": cx_,
                                            "z": cz_,
                                            "hue": _torso_hue(small, x1, y1, x2, y2),
                                            "conf": pc,
                                        })
                                    if persons:
                                        details_sink.append((idx, persons))
                            else:
                                rx, ry = _apply(Hinv, hit[0] * scale, hit[1] * scale)
                                if math.isfinite(rx) and math.isfinite(ry):
                                    chunk_points.append((idx, rx, ry))
                    elif hit is not None:
                        scale = orig_w / small.shape[1]
                        if isinstance(hit, dict):
                            balls = hit.get("balls") or []
                            if balls:
                                bx, by, _bc, _bw, _bh = max(balls, key=lambda b: b[2])
                                chunk_points.append((idx, bx * scale, by * scale))
                            if details_sink is not None and cam is not None:
                                persons = []
                                for x1, y1, x2, y2, pc in hit.get("persons", []):
                                    if pc < 0.4:
                                        continue
                                    bh = (y2 - y1) * scale
                                    if bh < 0.05 * (work_h or orig_h):
                                        continue
                                    fx = (x1 + x2) * 0.5 * scale
                                    fy = y2 * scale
                                    cx_, cz_ = cam.court_at(fx, fy, 0.0)
                                    if not (math.isfinite(cx_) and math.isfinite(cz_)):
                                        continue
                                    if abs(cx_) > 10.5 or cz_ < -3.0 or cz_ > 17.0:
                                        continue
                                    persons.append({
                                        "x": cx_,
                                        "z": cz_,
                                        "hue": _torso_hue(small, x1, y1, x2, y2),
                                        "conf": pc,
                                    })
                                if persons:
                                    details_sink.append((idx, persons))
                        else:
                            chunk_points.append((idx, hit[0] * scale, hit[1] * scale))
                idx += 1
                if progress and (idx - chunk_start) % (stride * 20) == 0:
                    progress(k, min(1.0, (idx - chunk_start) / chunk_len))
            yield k, chunk_points, idx - 1, eof
            if eof:
                break
    finally:
        cap.release()


def _runs(points, max_gap: int):
    runs, cur = [], []
    for p in points:
        if cur and p[0] - cur[-1][0] > max_gap:
            runs.append(cur)
            cur = []
        cur.append(p)
    if cur:
        runs.append(cur)
    return runs


def _flight_windows(run, fps: float, width: int, height: int):
    """Split a tracked run into flight windows (release -> first bounce/stop).

    Starts from each apex candidate and grows the window while a parabola
    still fits the samples, so a slow apex or a held ball does not cut the
    flight and a bounce or catch does.
    """
    n = len(run)
    if n < 5:
        return []
    ys = np.array([p[2] for p in run], dtype=float)
    apexes = [i for i in range(1, n - 1) if ys[i] <= ys[i - 1] and ys[i] <= ys[i + 1]]
    apexes.append(int(np.argmin(ys)))
    apexes = sorted(set(apexes), key=lambda i: ys[i])
    rms_limit = max(4.0, 0.018 * height)
    windows = []
    used = np.zeros(n, dtype=bool)
    for apex in apexes:
        if used[apex]:
            continue
        a = max(0, apex - 2)
        b = min(n - 1, apex + 2)
        fit = _fit_window(run, a, b, fps)
        if fit is None or fit["rms"] > rms_limit:
            continue
        while True:
            grew = False
            if a > 0 and (b - a) < 45:
                f2 = _fit_window(run, a - 1, b, fps)
                if f2 is not None and f2["rms"] <= rms_limit:
                    a -= 1
                    fit = f2
                    grew = True
            if b < n - 1 and (b - a) < 45:
                f2 = _fit_window(run, a, b + 1, fps)
                if f2 is not None and f2["rms"] <= rms_limit:
                    b += 1
                    fit = f2
                    grew = True
            if not grew:
                break
        if b - a + 1 < 5:
            continue
        rise = fit["y0"] - fit["y_apex"]
        if rise < max(5.0, 0.02 * height):
            continue
        windows.append((a, b))
        used[a: b + 1] = True
    return windows


def _fit_window(run, a: int, b: int, fps: float):
    frames = np.array([p[0] for p in run[a: b + 1]], dtype=float)
    xs = np.array([p[1] for p in run[a: b + 1]], dtype=float)
    ys = np.array([p[2] for p in run[a: b + 1]], dtype=float)
    t = (frames - frames[0]) / fps
    if t[-1] <= 0.05 or len(t) < 4:
        return None
    vx, x0 = np.polyfit(t, xs, 1)
    ay, vy, y0 = np.polyfit(t, ys, 2)
    if ay <= 1e-3:
        return None
    t_apex = -vy / (2.0 * ay)
    if not (0.02 < t_apex < t[-1] - 0.02):
        return None
    resid = ys - (y0 + vy * t + ay * t * t)
    rms = float(np.sqrt(np.mean(resid * resid)))
    return {
        "frame0": float(frames[0]),
        "t_end": float(t[-1]),
        "x0": float(x0),
        "vx": float(vx),
        "y0": float(y0),
        "vy": float(vy),
        "ay": float(ay),
        "t_apex": float(t_apex),
        "y_apex": float(y0 + vy * t_apex + ay * t_apex * t_apex),
        "x_apex": float(x0 + vx * t_apex),
        "rms": rms,
        "n": int(len(t)),
    }


_G = 9.81
_HUBER_PX = 3.0


def _project_residuals(sol, t, xs, ys, P):
    xr, yr, zr, vx, vy, vz, dt_rel = sol
    tau = t + dt_rel
    X = np.empty((len(t), 4))
    X[:, 0] = xr + vx * tau
    X[:, 1] = yr + vy * tau - 0.5 * _G * tau * tau
    X[:, 2] = zr + vz * tau
    X[:, 3] = 1.0
    Q = X @ P.T
    out = np.empty(2 * len(t))
    out[0::2] = Q[:, 0] / Q[:, 2] - xs
    out[1::2] = Q[:, 1] / Q[:, 2] - ys
    return out


def _prior_residuals(sol, dt_mid: float, dt_max: float):
    xr, yr, zr, vx, vy, vz, dt_rel = sol
    apex = yr + vy * vy / (2 * _G)
    return np.array([
        10.0 * (yr - 2.1),
        6.0 * max(0.0, 2.7 - apex),
        6.0 * max(0.0, apex - 7.5),
        4.0 * max(0.0, -8.5 - xr) + 4.0 * max(0.0, xr - 8.5),
        4.0 * max(0.0, -1.5 - zr) + 4.0 * max(0.0, zr - 15.0),
        25.0 * (dt_rel - dt_mid),
        40.0 * max(0.0, -dt_rel) + 40.0 * max(0.0, dt_rel - dt_max),
    ])


def _huber_cost(sol, t, xs, ys, P, dt_mid: float, dt_max: float) -> float:
    r = _project_residuals(sol, t, xs, ys, P)
    a = np.abs(r)
    hub = np.where(a <= _HUBER_PX, 0.5 * r * r, _HUBER_PX * (a - 0.5 * _HUBER_PX))
    p = _prior_residuals(sol, dt_mid, dt_max)
    return float(np.sum(hub) + 0.5 * np.sum(p * p))


def _lm_fit(t, xs, ys, init, P, dt_mid: float, dt_max: float, iters: int = 80):
    sol = np.array(init, dtype=float)
    lam = 1e-2
    r = _project_residuals(sol, t, xs, ys, P)
    cost = _huber_cost(sol, t, xs, ys, P, dt_mid, dt_max)
    for _ in range(iters):
        prev_cost = cost
        a = np.abs(r)
        wgt = np.where(a <= _HUBER_PX, 1.0, _HUBER_PX / np.maximum(a, 1e-9))
        sw = np.sqrt(wgt)
        J = np.zeros((len(r), 7))
        for k in range(7):
            d = np.zeros(7)
            d[k] = 1e-3
            J[:, k] = (_project_residuals(sol + d, t, xs, ys, P) - r) / 1e-3
        Jw = J * sw[:, None]
        rw = r * sw
        p = _prior_residuals(sol, dt_mid, dt_max)
        Jp = np.zeros((len(p), 7))
        for k in range(7):
            d = np.zeros(7)
            d[k] = 1e-3
            Jp[:, k] = (_prior_residuals(sol + d, dt_mid, dt_max) - p) / 1e-3
        A = Jw.T @ Jw + Jp.T @ Jp + lam * np.eye(7)
        bvec = -(Jw.T @ rw + Jp.T @ p)
        try:
            step = np.linalg.solve(A, bvec)
        except np.linalg.LinAlgError:
            break
        new = sol + step
        c2 = _huber_cost(new, t, xs, ys, P, dt_mid, dt_max)
        if c2 < cost:
            sol = new
            r = _project_residuals(sol, t, xs, ys, P)
            cost = c2
            lam = max(1e-8, lam * 0.4)
            if prev_cost - cost < 1e-5:
                break
        else:
            lam = min(1e8, lam * 5)
    return sol, cost


def _reconstruct_flight(run, a: int, b: int, fps: float, cam: _Camera, dt_mid: float, dt_max: float):
    """Fit a physical 3D parabola (release, velocity, release-time offset).

    The camera recovered from the paint corners turns the tracked image
    points into 3D positions; gravity fixes the depth/height ambiguity that a
    plain 2D parabola fit suffers from. Returns (solution, t, xs, ys).
    """
    frames = np.array([p[0] for p in run[a: b + 1]], dtype=float)
    xs = np.array([p[1] for p in run[a: b + 1]], dtype=float)
    ys = np.array([p[2] for p in run[a: b + 1]], dtype=float)
    t = (frames - frames[0]) / fps
    if len(t) < 5 or t[-1] <= 0.05:
        return None
    P = cam.P3
    rx, rz = cam.court_at(xs[0], ys[0], 2.1)
    dist = math.hypot(rx - HOOP_X, rz - HOOP_Z)
    if dist < 0.3:
        return None
    ux, uz = (HOOP_X - rx) / dist, (HOOP_Z - rz) / dist
    best = None
    for factor in (0.7, 1.0, 1.4):
        vh = dist / max(0.6, t[-1] * 0.8) * factor
        for vy0 in (5.5, 6.5, 7.5):
            init = [rx, 2.1, rz, ux * vh, vy0, uz * vh, dt_mid]
            sol, cost = _lm_fit(t, xs, ys, init, P, dt_mid, dt_max)
            if best is None or cost < best[1]:
                best = (sol, cost)
    sol = best[0]
    # Drop post-rim samples (net, floor bounce) and refit.
    for _ in range(3):
        x0, y0, z0, vx, vy, vz, dt_rel = sol
        disc = vy * vy - 2 * _G * (RIM_HEIGHT - y0)
        if disc < 0:
            break
        t_rim = (vy + math.sqrt(disc)) / _G
        t_cut = t_rim - dt_rel + 0.06
        keep = t <= t_cut
        if int(keep.sum()) < 6 or bool(keep.all()):
            break
        sol, _cost = _lm_fit(t[keep], xs[keep], ys[keep], sol, P, dt_mid, dt_max)
    return sol, t, xs, ys


def _miss_type_3d(tx: float, tz: float, rx: float, rz: float) -> str:
    ox, oz = tx - HOOP_X, tz - HOOP_Z
    ux, uz = HOOP_X - rx, HOOP_Z - rz
    L = math.hypot(ux, uz) or 1.0
    ux /= L
    uz /= L
    along = ox * ux + oz * uz
    perp = ox * (-uz) + oz * ux
    if abs(along) >= abs(perp):
        return "long" if along > 0 else "short"
    return "right" if perp > 0 else "left"


def _evaluate_window(run, a: int, b: int, fps: float, cam: _Camera, dt_mid: float, dt_max: float):
    """Return a shot candidate dict or None for a flight window."""
    rec = _reconstruct_flight(run, a, b, fps, cam, dt_mid, dt_max)
    if rec is None:
        return None
    sol, t, xs, ys = rec
    x0, y0, z0, vx, vy, vz, dt_rel = (float(v) for v in sol)
    if not (1.2 <= y0 <= 3.2):
        return None
    apex = y0 + vy * vy / (2 * _G)
    if not (2.6 <= apex <= 8.5):
        return None
    if abs(x0) > 8.5 or z0 < -1.5 or z0 > 15.0:
        return None
    dist = math.hypot(x0 - HOOP_X, z0 - HOOP_Z)
    if not (0.4 <= dist <= 11.5):
        return None
    disc = vy * vy - 2 * _G * (RIM_HEIGHT - y0)
    if disc < 0:
        return None
    t_rim = (vy + math.sqrt(disc)) / _G
    if not (0.25 <= t_rim <= 4.0):
        return None
    tx = x0 + vx * t_rim
    tz = z0 + vz * t_rim
    d_rim = math.hypot(tx - HOOP_X, tz - HOOP_Z)
    r = _project_residuals(sol, t, xs, ys, cam.P3)
    rms = float(np.sqrt(np.mean(r * r)))
    if rms > max(4.5, 0.024 * cam.height):
        return None
    t_floor = (vy + math.sqrt(vy * vy + 2 * _G * max(0.0, y0 - 0.12))) / _G
    fx = x0 + vx * t_floor
    fz = z0 + vz * t_floor
    d_floor = math.hypot(fx - HOOP_X, fz - HOOP_Z)
    make_r = RIM_RADIUS_M
    miss_r = 3.2 * RIM_RADIUS_M
    if d_rim <= make_r:
        outcome, miss_type = "made", None
        tgt = (HOOP_X, HOOP_Z)
    elif d_rim <= miss_r:
        outcome = "miss"
        miss_type = _miss_type_3d(tx, tz, x0, z0)
        tgt = (tx, tz)
    elif d_rim <= 2.6 and apex >= 3.5 and d_floor <= 3.0:
        outcome, miss_type = "miss", "airball"
        tgt = (tx, tz)
    else:
        return None
    vh = math.hypot(vx, vz)
    vy_rim = vy - _G * t_rim
    entry = math.degrees(math.atan2(max(0.05, -vy_rim), max(0.05, vh)))
    release_angle = math.degrees(math.atan2(vy, max(0.05, vh)))
    t_apex = vy / _G
    apex_dist = vh * t_apex
    return {
        "outcome": outcome,
        "missType": miss_type,
        "release": (x0, y0, z0),
        "velocity": (vx, vy, vz),
        "dtRel": dt_rel,
        "apexHeight": apex,
        "apexDistance": apex_dist,
        "tRim": t_rim,
        "entryAngle": entry,
        "releaseAngle": release_angle,
        "target": tgt,
        "distance": dist,
        "rms": rms,
        "startFrame": int(round(float(run[a][0]) - dt_rel * fps)),
        "endFrame": int(round(float(run[a][0]) + (t_rim - dt_rel) * fps)),
    }


# ── Teams / roster ──────────────────────────────────────────────────────────
def _build_teams(config: dict):
    teams = {}
    for side in ("home", "away"):
        t = (config.get("teams") or {}).get(side) or {}
        roster_cfg = (config.get("players") or {}).get(side) or []
        roster = []
        for i, p in enumerate(roster_cfg):
            name = str(p.get("name", "")).strip()
            if not name:
                continue
            try:
                number = int(p.get("number", 0) or 0)
            except (TypeError, ValueError):
                number = 0
            roster.append({
                "id": f"{side}-p{i + 1}",
                "number": number,
                "name": name,
                "position": str(p.get("position", "") or ""),
                "starter": True,
                "heightM": 1.9,
            })
        roster.append({
            "id": f"{side}-unassigned",
            "number": 0,
            "name": "Sin asignar",
            "position": "",
            "starter": True,
            "heightM": 1.9,
        })
        teams[side] = {
            "id": side,
            "name": str(t.get("name") or ("Local" if side == "home" else "Visitante")),
            "short": str(t.get("short") or ("LOC" if side == "home" else "VIS")),
            "color": str(t.get("color") or ("#0054a6" if side == "home" else "#3f4a56")),
            "coach": str(t.get("coach", "") or ""),
            "roster": roster,
        }
    return teams


def _quarter_clock(t: float, quarter_seconds: float, quarters: int):
    q = min(quarters, int(t // quarter_seconds) + 1)
    clock = quarter_seconds - (t - (q - 1) * quarter_seconds)
    return q, max(0.0, clock)


# ── Main entry point ────────────────────────────────────────────────────────
MATCH_STAGE_RANGES = {
    "scan": (0.0, 60.0),
    "flights": (60.0, 90.0),
    "shots": (90.0, 94.0),
    "metrics": (94.0, 97.0),
    "write": (97.0, 100.0),
}


def _global_progress(stage: str, fraction: float) -> float:
    lo, hi = MATCH_STAGE_RANGES.get(stage, (0.0, 100.0))
    return round(lo + (hi - lo) * _clamp(fraction, 0.0, 1.0), 1)


def _atomic_write_json(path: Path, payload: dict):
    text = json.dumps(payload, ensure_ascii=False, indent=2)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    for _ in range(25):
        try:
            tmp.replace(path)
            return
        except PermissionError:
            time.sleep(0.02)
    path.write_text(text, encoding="utf-8")
    tmp.unlink(missing_ok=True)


def _downscale_video(
    src: Path, dst: Path, max_width: int, fps: float, orig_w: int, orig_h: int, progress=None
) -> tuple[int, int]:
    """Write a reduced working copy (mp4v) no wider than ``max_width``."""
    new_w = max(2, int(max_width) - (int(max_width) % 2))
    new_h = max(2, int(round(orig_h * new_w / orig_w)))
    if new_h % 2:
        new_h += 1
    cap = cv2.VideoCapture(str(src))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {src}")
    writer = cv2.VideoWriter(str(dst), cv2.VideoWriter_fourcc(*"mp4v"), fps, (new_w, new_h))
    if not writer.isOpened():
        cap.release()
        raise ValueError(f"Cannot create working copy: {dst}")
    total = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
    idx = 0
    try:
        while True:
            ok, frame = cap.read()
            if not ok:
                break
            writer.write(cv2.resize(frame, (new_w, new_h), interpolation=cv2.INTER_AREA))
            idx += 1
            if progress and total > 0 and idx % 25 == 0:
                progress(min(1.0, idx / total))
    finally:
        writer.release()
        cap.release()
    return new_w, new_h


def _dedupe_candidates(candidates: list[dict], fps: float) -> list[dict]:
    """Sort by start frame (stable, original window order) and drop overlaps."""
    ordered = sorted(candidates, key=lambda c: (c["startFrame"], c.get("_order", 0)))
    kept = []
    for cand in ordered:
        if kept and cand["startFrame"] - kept[-1]["startFrame"] < int(0.6 * fps):
            prev = kept[-1]
            if (cand["endFrame"] - cand["startFrame"]) > (prev["endFrame"] - prev["startFrame"]):
                kept[-1] = cand
            continue
        kept.append(cand)
    return kept


def _build_events(kept, *, fps, q_seconds, quarters, attacking, switch_half, duration, height):
    events = []
    for cand in kept:
        rx, y0, rz = cand["release"]
        dist = cand["distance"]
        zone = zone_for(rx, rz)
        shot_type = shot_type_for(zone)
        points_val = points_for(shot_type)

        t = round(max(0.0, cand["startFrame"] / fps), 2)
        t_end = round(max(t, cand["endFrame"] / fps), 2)
        q, clock = _quarter_clock(t, q_seconds, quarters)
        team = attacking
        if switch_half and t >= duration / 2:
            team = "away" if attacking == "home" else "home"
        player = f"{team}-unassigned"

        tgt = cand["target"]
        apex_h = cand["apexHeight"]
        parabola = {
            "releaseHeightM": round(y0, 2),
            "apexHeightM": round(apex_h, 2),
            "apexDistanceM": round(cand["apexDistance"], 2),
            "entryAngleDeg": round(_clamp(cand["entryAngle"], 18.0, 82.0), 1),
            "releaseAngleDeg": round(_clamp(cand["releaseAngle"], 18.0, 85.0), 1),
            "flightTimeS": round(cand["tRim"], 2),
            "arcType": "high" if apex_h >= 4.75 else "normal" if apex_h >= 4.15 else "flat",
            "targetDistanceM": round(math.hypot(tgt[0] - rx, tgt[1] - rz), 2),
            "xfg": xfg_for(shot_type, zone, dist),
        }
        tu, tv = _court_uv(*tgt)
        u, v = _court_uv(rx, rz)

        ev = {
            "id": f"s-{len(events) + 1:03d}",
            "type": "shot",
            "t": t,
            "tEnd": t_end,
            "q": q,
            "clock": round(clock, 1),
            "team": team,
            "player": player,
            "outcome": cand["outcome"],
            "points": points_val,
            "shotType": shot_type,
            "zone": zone,
            "u": u,
            "v": v,
            "courtX": round(rx, 2),
            "courtZ": round(rz, 2),
            "distanceM": round(dist, 2),
            "playType": "Sin clasificar",
            "parabola": parabola,
            "flags": {"fastBreak": False, "secondChance": False, "offTurnover": False, "clutch": False},
            "shotClock": 0,
            "scoreAfter": {"home": 0, "away": 0},
            "targetU": tu,
            "targetV": tv,
            "targetCourtX": round(tgt[0], 2),
            "targetCourtZ": round(tgt[1], 2),
            "releaseFrame": cand["startFrame"],
            "endFrame": cand["endFrame"],
            "confidence": round(max(0.0, 1.0 - cand["rms"] / max(4.5, 0.024 * height)), 2),
        }
        if cand["outcome"] == "miss" and cand["missType"]:
            ev["missType"] = cand["missType"]
        events.append(ev)
    return events


def _score_events(events: list[dict], *, q_seconds: float, quarters: int):
    events.sort(key=lambda e: (e["t"], e["id"]))
    score = {"home": 0, "away": 0}
    quarter_scores = [{"q": q, "home": 0, "away": 0} for q in range(1, quarters + 1)]
    shot_n = 0
    action_n = 0
    for ev in events:
        if ev.get("type") == "shot":
            shot_n += 1
            ev["id"] = f"s-{shot_n:03d}"
            before = dict(score)
            if ev["outcome"] == "made":
                score[ev["team"]] += ev["points"]
                qs = quarter_scores[ev["q"] - 1]
                qs[ev["team"]] += ev["points"]
            ev["scoreAfter"] = dict(score)
            ev["flags"]["clutch"] = bool(
                q_seconds >= 300
                and ev["q"] == quarters
                and ev["clock"] <= 300
                and abs(before["home"] - before["away"]) <= 5
            )
        else:
            action_n += 1
            ev["id"] = f"a-{action_n:03d}"
            ev["scoreAfter"] = dict(score)
    return events, score, quarter_scores


def _build_dataset(
    *,
    config: dict,
    match_date: str,
    competition: str,
    venue: str,
    q_seconds: float,
    quarters: int,
    teams: dict,
    attacking: str,
    switch_half: bool,
    events: list[dict],
    score: dict,
    quarter_scores: list[dict],
    fps: float,
    orig_w: int,
    orig_h: int,
    orig_frames: int,
    duration: float,
    work_w: int,
    work_h: int,
    downscaled: bool,
    detector_name: str,
    rim_cfg: dict,
    rim_r: float,
    paint: list,
    partial: bool,
    progress: float,
    camera_meta: dict | None = None,
    actions: list | None = None,
) -> dict:
    match = {
        "id": str(config.get("matchId") or f"match-{match_date}"),
        "date": match_date,
        "competition": competition,
        "venue": venue,
        "quarterSeconds": int(round(q_seconds)),
        "quarters": quarters,
        "status": "live" if partial else "final",
        "teams": teams,
        "starters": {
            "home": [p["id"] for p in teams["home"]["roster"]],
            "away": [p["id"] for p in teams["away"]["roster"]],
        },
        "finalScore": dict(score),
        "quarterScores": quarter_scores,
    }
    shot_events = [e for e in events if e.get("type") == "shot"]
    made = sum(1 for e in shot_events if e["outcome"] == "made")
    action_events = actions if actions is not None else [e for e in events if e.get("type") == "action"]
    by_kind: dict[str, int] = {}
    for a in action_events:
        k = str(a.get("kind", ""))
        by_kind[k] = by_kind.get(k, 0) + 1
    cam_meta = dict(camera_meta or {"mode": "fixed"})
    cam_meta.setdefault("mode", "fixed")
    return {
        "schema": "shotcoach.match.v1",
        "generatedAt": date.today().isoformat(),
        "match": match,
        "events": events,
        "meta": {
            "video": {
                "fps": round(float(fps), 2),
                "width": orig_w,
                "height": orig_h,
                "frames": int(orig_frames),
                "durationS": round(duration, 2),
            },
            "workSize": {"width": work_w, "height": work_h},
            "downscaled": bool(downscaled),
            "detector": detector_name,
            "camera": cam_meta,
            "calibration": {
                "rim": {"u": float(rim_cfg["u"]), "v": float(rim_cfg["v"]), "radiusU": round(rim_r / work_w, 5)},
                "paint": [[float(p[0]), float(p[1])] for p in paint],
            },
            "shots": len(shot_events),
            "made": made,
            "miss": len(shot_events) - made,
            "actions": {"count": len(action_events), "byKind": by_kind},
            "rejectedFlights": 0,
            "attackingTeam": attacking,
            "switchAtHalf": switch_half,
            "partial": bool(partial),
            "progress": round(float(progress), 1),
            "stages": [{"id": s[0], "title": s[1], "desc": s[2]} for s in STAGES],
            "notes": [
                "Solo se infieren tiros a partir del vuelo del balón y su geometría respecto al aro calibrado.",
                "Equipo, jugador, tipo de jugada y tiros libres se asignan en la revisión; no se inventan rebotes, faltas ni pérdidas.",
                "Con cámara móvil (PTZ) el encuadre se sigue por homografía sobre el parqué y las trayectorias se llevan al fotograma de referencia.",
                "Las acciones (ataques, bloqueos, saques, pases, rebotes, pérdidas) son heurísticas a partir del balón y de las posiciones de los jugadores; revísalas antes de darlas por buenas.",
            ],
        },
    }


def process_match(
    input_path,
    out_dir,
    config: dict | None = None,
    progress: Callable[[str, float, str], None] | None = None,
    on_partial: Callable[[dict], None] | None = None,
) -> dict:
    """Analyse a fixed-camera match video and write ``match.json``.

    ``config`` carries calibration (rim + paint corners), teams, rosters and
    match metadata. The video is scanned and evaluated incrementally in time
    chunks (``config["chunkSeconds"]``, default 45 s): after every chunk the
    flight windows that are already complete are evaluated and a partial
    ``match.json`` (``meta.partial = true``) is written atomically and passed
    to ``on_partial``. The final dataset is rebuilt from the full run exactly
    like a single-pass analysis. Returns the final dataset written to disk.
    """
    input_path, out_dir = Path(input_path), Path(out_dir)
    if not input_path.exists():
        raise FileNotFoundError(input_path)
    config = config or {}
    out_dir.mkdir(parents=True, exist_ok=True)

    def report(stage: str, fraction: float, detail: str = ""):
        if progress:
            progress(stage, _clamp(fraction, 0.0, 1.0), detail)

    rim_cfg = config.get("rim") or {}
    paint = config.get("paint") or []
    if not rim_cfg or len(paint) != 4:
        raise ValueError("Falta la calibración: marca el aro y las 4 esquinas de la pintura")

    cap = cv2.VideoCapture(str(input_path))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {input_path}")
    fps = cap.get(cv2.CAP_PROP_FPS) or 25.0
    orig_w = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
    orig_h = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
    orig_frames = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
    cap.release()
    duration = orig_frames / fps if orig_frames else 0.0

    try:
        max_scan_width = int(config.get("maxScanWidth", 1280) or 1280)
    except (TypeError, ValueError):
        max_scan_width = 1280
    if max_scan_width < 2:
        max_scan_width = 2

    work_path = input_path
    work_w, work_h = orig_w, orig_h
    downscaled = False
    work_file = out_dir / "work.mp4"
    if orig_w > max_scan_width:
        report("scan", 0.0, "Reduciendo resolución del vídeo")
        try:
            work_w, work_h = _downscale_video(
                input_path,
                work_file,
                max_scan_width,
                fps,
                orig_w,
                orig_h,
                progress=lambda f: report("scan", 0.1 * f, "Reduciendo resolución del vídeo"),
            )
        except BaseException:
            work_file.unlink(missing_ok=True)
            raise
        work_path = work_file
        downscaled = True

    try:
        stride = max(1, int(config.get("stride", 3)))
        scan_width = int(config.get("scanWidth", 960))
        rim_px = (float(rim_cfg["u"]) * work_w, float(rim_cfg["v"]) * work_h)
        if rim_cfg.get("radiusU") is not None:
            rim_r = float(rim_cfg["radiusU"]) * work_w
        elif rim_cfg.get("radiusPx") is not None:
            rim_r = float(rim_cfg["radiusPx"]) * (work_w / orig_w if orig_w else 1.0)
        else:
            rim_r = float(config.get("rimRadiusFrac", 0.045)) * work_w
        rim_r = max(3.0, rim_r)

        cam = _Camera(paint, work_w, work_h, rim=rim_cfg)
        dt_mid = 0.5 * stride / fps
        dt_max = stride / fps

        camera_mode = str(config.get("cameraMode", "fixed") or "fixed").lower()
        tracking = camera_mode == "tracking"
        detector, detector_name = _make_detector(config, work_w, prefer_dfine=tracking)

        teams = _build_teams(config)
        attacking = str(config.get("attackingTeam", "home")).lower()
        if attacking not in ("home", "away"):
            attacking = "home"
        switch_half = bool(config.get("switchAtHalf", False))
        quarters = int(config.get("quarters", 4) or 4)
        q_seconds_cfg = float(config.get("quarterSeconds", 0) or 0)
        q_seconds = q_seconds_cfg
        if q_seconds <= 0:
            q_seconds = max(1.0, math.ceil((duration or 1.0) / quarters))
        match_date = str(config.get("date") or date.today().isoformat())
        competition = str(config.get("competition") or "Partido")
        venue = str(config.get("venue") or "")

        try:
            chunk_seconds = float(config.get("chunkSeconds", 45) or 45)
        except (TypeError, ValueError):
            chunk_seconds = 45.0
        if chunk_seconds <= 0:
            chunk_seconds = 45.0
        total_duration = duration if duration > 0 else 1.0 / fps
        chunk_seconds = max(chunk_seconds, total_duration / 2000.0)
        num_chunks = max(1, int(math.ceil(total_duration / chunk_seconds)))
        chunk_frames = max(1.0, chunk_seconds * fps)

        def snapshot(candidates: list[dict], partial: bool, prog: float) -> dict:
            kept = _dedupe_candidates(candidates, fps)
            events = _build_events(
                kept,
                fps=fps,
                q_seconds=q_seconds,
                quarters=quarters,
                attacking=attacking,
                switch_half=switch_half,
                duration=duration,
                height=work_h,
            )
            events, score, quarter_scores = _score_events(events, q_seconds=q_seconds, quarters=quarters)
            return _build_dataset(
                config=config,
                match_date=match_date,
                competition=competition,
                venue=venue,
                q_seconds=q_seconds,
                quarters=quarters,
                teams=teams,
                attacking=attacking,
                switch_half=switch_half,
                events=events,
                score=score,
                quarter_scores=quarter_scores,
                fps=fps,
                orig_w=orig_w,
                orig_h=orig_h,
                orig_frames=orig_frames,
                duration=duration,
                work_w=work_w,
                work_h=work_h,
                downscaled=downscaled,
                detector_name=detector_name,
                rim_cfg=rim_cfg,
                rim_r=rim_r,
                paint=paint,
                partial=partial,
                progress=prog,
                camera_meta=camera_meta,
            )

        scan_base = 0.1 if downscaled else 0.0
        scan_span = 1.0 - scan_base
        report("scan", scan_base, "Detectando el balón")

        frame_map: dict[int, np.ndarray] | None = None
        ref_tracker = None
        details_sink: list = []
        camera_meta: dict = {"mode": "fixed"}
        if tracking:
            from shotcoach.camera_track import invert_h, map_points, track_camera

            ref_frame_cfg = config.get("refFrame")
            if ref_frame_cfg is not None:
                ref_frame = int(ref_frame_cfg)
            else:
                try:
                    ref_time = float(config.get("refTime", 0) or 0)
                except (TypeError, ValueError):
                    ref_time = 0.0
                ref_frame = int(round(ref_time * fps))
            ref_frame = max(0, min(max(0, orig_frames - 1), ref_frame))
            report("scan", scan_base, "Siguiendo la cámara")
            try:
                H_court_img = np.linalg.inv(cam.H)
                court_poly = map_points(
                    H_court_img,
                    np.array([[-COURT_HALF_WIDTH, 0.0], [COURT_HALF_WIDTH, 0.0], [COURT_HALF_WIDTH, COURT_LENGTH], [-COURT_HALF_WIDTH, COURT_LENGTH]]),
                )
            except np.linalg.LinAlgError:
                court_poly = None
            track = track_camera(
                work_path,
                ref_frame,
                stride,
                work_w,
                work_h,
                track_width=640,
                court_polygon=court_poly,
                progress=lambda f: report("scan", scan_base + 0.22 * scan_span * f, "Siguiendo la cámara"),
            )
            frame_map = {}
            for fi, Hm in track.homographies.items():
                inv = invert_h(Hm)
                if inv is not None:
                    frame_map[fi] = inv
            ref_tracker = _RefTracker(work_w)
            camera_meta = {
                "mode": "tracking",
                "refFrame": ref_frame,
                "refTime": round(ref_frame / fps, 2),
                "coverage": track.coverage,
                "tracked": track.tracked,
                "lost": track.lost,
                "focal": round(float(cam.focal), 1),
            }
            report("scan", scan_base + 0.22 * scan_span, f"Cámara seguida en el {round(track.coverage * 100)}% de los fotogramas")

        max_gap = stride * 9
        runs: list[list[tuple[int, float, float]]] = []
        windows_by_run: list[list[tuple[int, int]] | None] = []
        windows_len_by_run: list[int] = []
        cache: dict[tuple[int, int], dict | None] = {}
        cached_candidates: list[dict] = []
        window_order = 0
        points_count = 0
        last_scanned = -1
        eof = False

        def scan_progress(k: int, frac: float):
            report(
                "scan",
                scan_base + scan_span * (k + min(1.0, max(0.0, frac))) / num_chunks,
                f"Tramo {k + 1}/{num_chunks}",
            )

        for k, chunk_points, last_frame, chunk_eof in _scan_chunks(
            work_path,
            stride,
            scan_width,
            detector,
            fps,
            chunk_frames,
            num_chunks,
            total_frames=orig_frames,
            progress=scan_progress,
            frame_map=frame_map,
            tracker=ref_tracker,
            details_sink=details_sink,
            cam=cam if tracking else None,
            work_h=work_h,
        ):
            last_scanned = last_frame
            eof = chunk_eof
            points_count += len(chunk_points)
            for p in chunk_points:
                if runs and p[0] - runs[-1][-1][0] <= max_gap:
                    runs[-1].append(p)
                else:
                    runs.append([p])
                    windows_by_run.append(None)
                    windows_len_by_run.append(0)

            for ri, run in enumerate(runs):
                is_last = ri == len(runs) - 1
                run_ended = (not is_last) or eof or (last_scanned - run[-1][0] > max_gap)
                wins = windows_by_run[ri]
                if wins is None or windows_len_by_run[ri] != len(run):
                    wins = _flight_windows(run, fps, work_w, work_h)
                    windows_by_run[ri] = wins
                    windows_len_by_run[ri] = len(run)
                for a, b in wins:
                    if not (run_ended or b < len(run) - 1 or (b - a) >= 45):
                        continue
                    key = (run[a][0], run[b][0])
                    if key in cache:
                        continue
                    cand = _evaluate_window(run, a, b, fps, cam, dt_mid, dt_max)
                    cache[key] = cand
                    if cand is not None:
                        cand["_order"] = window_order
                        cached_candidates.append(cand)
                    window_order += 1

            chunk_frac = 1.0 if eof else (k + 1) / num_chunks
            scan_frac = scan_base + scan_span * chunk_frac
            partial = snapshot(cached_candidates, True, _global_progress("scan", scan_frac))
            _atomic_write_json(out_dir / "match.json", partial)
            if on_partial:
                on_partial(partial)
            report("scan", scan_frac, f"Tramo {k + 1}/{num_chunks} · {partial['meta']['shots']} tiros")

        if not orig_frames:
            orig_frames = max(0, last_scanned + 1)
            duration = orig_frames / fps if fps else 0.0
            if q_seconds_cfg <= 0:
                q_seconds = max(1.0, math.ceil((duration or 1.0) / quarters))
        report("scan", 1.0, f"{points_count} detecciones de balón")

        report("flights", 0.0, "Segmentando vuelos")
        final_windows = []
        order = 0
        for run in runs:
            for a, b in _flight_windows(run, fps, work_w, work_h):
                final_windows.append((order, run, a, b))
                order += 1
        final_candidates: list[dict] = []
        for i, (order_i, run, a, b) in enumerate(final_windows):
            key = (run[a][0], run[b][0])
            if key in cache:
                cand = cache[key]
            else:
                cand = _evaluate_window(run, a, b, fps, cam, dt_mid, dt_max)
                cache[key] = cand
                if final_windows:
                    report("flights", (i + 1) / len(final_windows), "Evaluando vuelos")
            if cand is not None:
                cand["_order"] = order_i
                final_candidates.append(cand)
        report("flights", 1.0, f"{len(final_candidates)} vuelos hacia el aro")

        report("shots", 0.0, "Clasificando tiros")
        kept = _dedupe_candidates(final_candidates, fps)
        events = _build_events(
            kept,
            fps=fps,
            q_seconds=q_seconds,
            quarters=quarters,
            attacking=attacking,
            switch_half=switch_half,
            duration=duration,
            height=work_h,
        )
        report("shots", 1.0, f"{len(events)} tiros detectados")

        actions: list[dict] = []
        if tracking or details_sink:
            report("metrics", 0.0, "Detectando acciones")
            from shotcoach.actions import detect_actions

            all_points = [p for run in runs for p in run]
            actions = detect_actions(
                ball_track=all_points,
                person_obs=details_sink,
                cam=cam,
                shots=events,
                fps=fps,
                stride=stride,
                q_seconds=q_seconds,
                quarters=quarters,
                attacking=attacking,
                switch_half=switch_half,
                duration=duration,
            )
            events = events + actions
            report("metrics", 0.5, f"{len(actions)} acciones detectadas")

        report("metrics", 0.0, "Calculando marcador y cuartos")
        events, score, quarter_scores = _score_events(events, q_seconds=q_seconds, quarters=quarters)
        report("metrics", 1.0, "Métricas listas")

        report("write", 0.0, "Escribiendo match.json")
        final = _build_dataset(
            config=config,
            match_date=match_date,
            competition=competition,
            venue=venue,
            q_seconds=q_seconds,
            quarters=quarters,
            teams=teams,
            attacking=attacking,
            switch_half=switch_half,
            events=events,
            score=score,
            quarter_scores=quarter_scores,
            fps=fps,
            orig_w=orig_w,
            orig_h=orig_h,
            orig_frames=orig_frames,
            duration=duration,
            work_w=work_w,
            work_h=work_h,
            downscaled=downscaled,
            detector_name=detector_name,
            rim_cfg=rim_cfg,
            rim_r=rim_r,
            paint=paint,
            partial=False,
            progress=100.0,
            camera_meta=camera_meta,
            actions=actions,
        )
        _atomic_write_json(out_dir / "match.json", final)
        report("write", 1.0, "match.json listo")
        return final
    finally:
        if downscaled:
            work_file.unlink(missing_ok=True)
