"""Demo pipeline: track the orange ball, fit the shot parabola, annotate.

Demo-grade detector on purpose (HSV blob tracking, no ML runtime yet):
the point is to prove record -> upload -> process -> review end to end.
The detector is isolated in ``detect_ball`` so a trained ball/rim model
can replace it without touching tracking, fitting, or the server.
"""

from __future__ import annotations

import json
import math
from pathlib import Path

import cv2
import numpy as np

# Orange ball in OpenCV HSV (H 0-179): warm orange against most backgrounds.
_ORANGE_LO = np.array([7, 80, 80])
_ORANGE_HI = np.array([20, 255, 255])
_MIN_AREA_PX = 25


def detect_ball(frame: np.ndarray) -> tuple[float, float] | None:
    """Return the ball centroid (x, y) or None if not visible this frame."""
    hsv = cv2.cvtColor(frame, cv2.COLOR_BGR2HSV)
    mask = cv2.inRange(hsv, _ORANGE_LO, _ORANGE_HI)
    mask = cv2.morphologyEx(mask, cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
    contours, _ = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)
    best = None
    for cnt in contours:
        area = cv2.contourArea(cnt)
        if area >= _MIN_AREA_PX and (best is None or area > cv2.contourArea(best)):
            best = cnt
    if best is None:
        return None
    m = cv2.moments(best)
    if m["m00"] == 0:
        return None
    return (m["m10"] / m["m00"], m["m01"] / m["m00"])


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


def _flights(points: list[tuple[int, float, float]], min_len: int = 10):
    """Yield longest contiguous runs of tracked (frame, x, y) points."""
    runs, current = [], []
    for p in points:
        if current and p[0] != current[-1][0] + 1:
            runs.append(current)
            current = []
        current.append(p)
    if current:
        runs.append(current)
    return [r for r in runs if len(r) >= min_len]


def _flight_subruns(run, fps: float, min_len: int = 8):
    """Trim a tracked run to actual ball flight(s).

    A run often includes the ball held or dribbled before release. Flight
    starts when horizontal speed rises sustainedly (ball leaves the hands
    towards the hoop) and ends when the ball slows (catch/bounce).
    """
    if len(run) < min_len or fps <= 0:
        return [run]
    frames = np.array([p[0] for p in run], dtype=float)
    xs = np.array([p[1] for p in run], dtype=float)
    vx = np.gradient(xs, frames) * fps
    moving = np.abs(vx) > 60
    subs, i = [], 0
    while i < len(run):
        if not moving[i]:
            i += 1
            continue
        j = i
        gap = 0
        while j + 1 < len(run) and gap <= 2:
            j += 1
            gap = 0 if moving[j] else gap + 1
        end = j - gap
        if end - i + 1 >= min_len:
            subs.append(run[max(0, i - 1): end + 1])
        i = j + 1
    return subs or [run]


def analyse_flight(run):
    """Fit y(x) parabola to one flight; return metrics + sampled curve."""
    xs = np.array([p[1] for p in run], dtype=float)
    ys = np.array([p[2] for p in run], dtype=float)
    coef = np.polyfit(xs, ys, 2)  # y = a x^2 + b x + c (image coords, y down)
    a, b, _ = coef
    # Entry angle: direction of travel at the last point, degrees below
    # horizontal, positive while descending (image-space measurement).
    # Measured along the direction of travel so a right-to-left flight reports
    # the same angle as its mirror instead of the negated one (#22).
    direction = 1.0 if xs[-1] >= xs[0] else -1.0
    slope_end = 2 * a * xs[-1] + b
    entry_angle = math.degrees(math.atan2(slope_end * direction, 1.0))
    if a > 0:  # opens upward in image coords -> vertex is the arc peak
        peak_x = -b / (2 * a)
        lo, hi = (xs[0], xs[-1]) if xs[0] <= xs[-1] else (xs[-1], xs[0])
        peak_y = float(np.polyval(coef, peak_x)) if lo <= peak_x <= hi else float(ys.min())
    else:
        peak_x, peak_y = float(xs[ys.argmin()]), float(ys.min())
    curve = [
        (float(x), float(np.polyval(coef, x)))
        for x in np.linspace(xs[0], xs[-1], max(10, len(run)))
    ]
    metrics = {
        "release_frame": int(run[0][0]),
        "release_x": round(float(xs[0]), 1),
        "release_y": round(float(ys[0]), 1),
        "arc_peak_x": round(float(peak_x), 1),
        "arc_peak_y": round(float(peak_y), 1),
        "entry_angle_deg": round(entry_angle, 1),
        "flight_frames": int(len(run)),
        "curve": [[round(x, 1), round(y, 1)] for x, y in curve],
    }
    return metrics, curve


def process_video(input_path, output_path, metrics_path, detector=None) -> dict:
    """Track the ball, draw trajectory + fitted parabola, save metrics JSON."""
    input_path, output_path, metrics_path = map(Path, (input_path, output_path, metrics_path))
    if not input_path.exists():
        raise FileNotFoundError(input_path)
    cap = cv2.VideoCapture(str(input_path))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {input_path}")
    fps = cap.get(cv2.CAP_PROP_FPS) or 25.0
    width = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
    height = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))

    # Pass 1: track the ball frame by frame. Frames are streamed and never
    # kept in RAM (a 15 s 640x360 clip used to retain ~312 MB, #25).
    points: list[tuple[int, float, float]] = []
    idx = 0
    while True:
        ok, frame = cap.read()
        if not ok:
            break
        centroid = (detector or detect_ball)(frame)
        if centroid is not None:
            points.append((idx, centroid[0], centroid[1]))
        idx += 1
    cap.release()
    frame_count = idx

    # Light smoothing (3-tap mean) to kill centroid jitter before fitting.
    if len(points) >= 3:
        ys = [p[2] for p in points]
        smooth = [sum(ys[max(0, i - 1): i + 2]) / len(ys[max(0, i - 1): i + 2]) for i in range(len(ys))]
        points = [(f, x, y) for (f, x, _), y in zip(points, smooth)]

    shots, curves = [], []
    for run in _flights(points):
        for sub in _flight_subruns(run, fps):
            m, curve = analyse_flight(sub)
            shots.append(m)
            curves.append(curve)

    output_path.parent.mkdir(parents=True, exist_ok=True)
    writer = cv2.VideoWriter(
        str(output_path), cv2.VideoWriter_fourcc(*"mp4v"), fps, (width, height)
    )
    point_at = {f: (x, y) for f, x, y in points}
    # Pass 2: re-open the clip and annotate while streaming, one frame at a time.
    cap = cv2.VideoCapture(str(input_path))
    if not cap.isOpened():
        writer.release()
        raise ValueError(f"Cannot open video: {input_path}")
    i = 0
    while True:
        ok, frame = cap.read()
        if not ok:
            break
        for curve in curves:
            pts = np.array(curve, dtype=np.int32).reshape(-1, 1, 2)
            cv2.polylines(frame, [pts], False, (0, 255, 255), 2)  # fitted parabola
        n = i
        trail = [(int(point_at[f][0]), int(point_at[f][1])) for f in range(max(0, n - 40), n + 1) if f in point_at]
        for j in range(1, len(trail)):
            cv2.line(frame, trail[j - 1], trail[j], (0, 200, 0), 2)
        for shot in shots:
            if i >= shot["release_frame"]:
                cv2.circle(frame, (int(shot["arc_peak_x"]), int(shot["arc_peak_y"])), 5, (0, 0, 255), -1)
                cv2.putText(frame, f"arc {shot['entry_angle_deg']}deg", (10, 30),
                            cv2.FONT_HERSHEY_SIMPLEX, 0.7, (255, 255, 255), 2)
        writer.write(frame)
        i += 1
    cap.release()
    writer.release()

    metrics = {
        "video": {"fps": round(float(fps), 2), "width": width, "height": height, "frames": frame_count},
        "shots": shots,
        "tracked_frames": len(points),
    }
    metrics_path.parent.mkdir(parents=True, exist_ok=True)
    metrics_path.write_text(json.dumps(metrics, indent=2))
    return metrics


def classify_shot(shot: dict, video: dict, rim, rim_radius_frac: float = 0.045) -> str:
    """'make' if the fitted parabola passes through the rim while descending.

    ``rim`` is an (x, y) fraction of frame size, or a list of such points
    (one per hoop). Without a rim position the result is 'unknown'.
    """
    if not rim:
        return "unknown"
    rims = [rim] if isinstance(rim, tuple) else list(rim)
    w, h = video["width"], video["height"]
    radius = rim_radius_frac * w
    curve = shot["curve"]
    if not curve:
        return "unknown"
    peak_x = shot["arc_peak_x"]
    # Descending branch follows the direction the ball travels, so a
    # right-to-left shot that passes through the rim counts as a make (#22).
    direction = 1.0 if curve[-1][0] >= curve[0][0] else -1.0
    descending = [(x, y) for x, y in curve if (x - peak_x) * direction >= 0] or curve
    for rx, ry in rims:
        cx, cy = rx * w, ry * h
        if min(math.hypot(x - cx, y - cy) for x, y in descending) <= radius:
            return "make"
    return "miss"


def _scan_points(input_path: Path, stride: int = 3, scan_width: int = 640, detector=None):
    """First pass over a session: ball centroids on downscaled sampled frames."""
    cap = cv2.VideoCapture(str(input_path))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {input_path}")
    fps = cap.get(cv2.CAP_PROP_FPS) or 25.0
    orig_w = cap.get(cv2.CAP_PROP_FRAME_WIDTH)
    points, idx = [], 0
    while True:
        ok, frame = cap.read()
        if not ok:
            break
        if idx % stride == 0:
            small = cv2.resize(frame, (scan_width, int(frame.shape[0] * scan_width / frame.shape[1])))
            centroid = (detector or detect_ball)(small)
            if centroid is not None:
                scale = orig_w / scan_width
                points.append((idx, centroid[0] * scale, centroid[1] * scale))
        idx += 1
    cap.release()
    return points, fps, idx


def _is_flight(run) -> bool:
    ys = [p[2] for p in run]
    peak = min(ys)
    return peak < ys[0] - 15 and ys[-1] > peak + 15


def _extract_segment(input_path: Path, start: int, end: int, width: int, out: Path):
    cap = cv2.VideoCapture(str(input_path))
    fps = cap.get(cv2.CAP_PROP_FPS) or 25.0
    cap.set(cv2.CAP_PROP_POS_FRAMES, start)
    out.parent.mkdir(parents=True, exist_ok=True)
    writer = None
    for _ in range(start, end):
        ok, frame = cap.read()
        if not ok:
            break
        if frame.shape[1] > width:
            frame = cv2.resize(frame, (width, int(frame.shape[0] * width / frame.shape[1])))
        if writer is None:
            writer = cv2.VideoWriter(str(out), cv2.VideoWriter_fourcc(*"mp4v"), fps,
                                     (frame.shape[1], frame.shape[0]))
        writer.write(frame)
    cap.release()
    if writer is not None:
        writer.release()
    return out.exists()


def process_session(input_path, out_dir, rim=None, stride: int = 3, target_width: int = 1280, scan_width: int = 1280, rim_radius_frac: float = 0.045, detector=None) -> dict:
    """Session mode: scan a whole recording, cut one annotated clip per shot.

    Returns a manifest with per-shot result ('make'/'miss'/'unknown'),
    metrics, timing and clip filename, plus make/miss counts.
    """
    input_path, out_dir = Path(input_path), Path(out_dir)
    if not input_path.exists():
        raise FileNotFoundError(input_path)
    shots_dir = out_dir / "shots"
    shots_dir.mkdir(parents=True, exist_ok=True)

    points, fps, total_frames = _scan_points(input_path, stride=stride, scan_width=scan_width, detector=detector)
    flights = []
    run: list = []
    for p in points:
        if run and p[0] - run[-1][0] > stride * 3:
            if len(run) >= 8 and _is_flight(run):
                flights.append(run)
            run = []
        run.append(p)
    if len(run) >= 8 and _is_flight(run):
        flights.append(run)

    pad = int(fps)
    manifest_shots = []
    for i, flight in enumerate(flights, 1):
        start = max(0, flight[0][0] - pad)
        end = min(total_frames, flight[-1][0] + pad)
        clip_name = f"shot-{i:03d}.mp4"
        raw = shots_dir / f".raw-{i:03d}.mp4"
        if not _extract_segment(input_path, start, end, target_width, raw):
            continue
        metrics = process_video(raw, shots_dir / clip_name, shots_dir / f"shot-{i:03d}.json", detector=detector)
        raw.unlink(missing_ok=True)
        if not metrics["shots"]:
            continue
        shot = max(metrics["shots"], key=lambda s: s["flight_frames"])
        result = classify_shot(shot, metrics["video"], rim, rim_radius_frac)
        manifest_shots.append({
            "index": i,
            "result": result,
            "start_sec": round(start / fps, 2),
            "clip": clip_name,
            "metrics": {k: v for k, v in shot.items() if k != "curve"},
        })
    manifest = {
        "shots": manifest_shots,
        "counts": {
            "make": sum(1 for s in manifest_shots if s["result"] == "make"),
            "miss": sum(1 for s in manifest_shots if s["result"] == "miss"),
            "unknown": sum(1 for s in manifest_shots if s["result"] == "unknown"),
        },
    }
    (out_dir / "manifest.json").write_text(json.dumps(manifest, indent=2))
    return manifest
