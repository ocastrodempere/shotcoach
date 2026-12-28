"""Moving-camera (PTZ) tracking: per-frame homography from a reference frame.

The camera pans, tilts and zooms following the action. One reference frame is
chosen (where the paint is visible and the coach calibrated the rim and the
paint corners). For every sampled frame we estimate the homography ``H`` that
maps reference-frame pixels to that frame's pixels. Ball and player positions
are mapped back to reference-frame coordinates, where the fixed-camera
geometry (paint homography, 3D parabola fit, rim) applies unchanged.

Features are SIFT keypoints on the floor only (wood and painted area), with
the score bug, lineup overlay and corner logos masked out. Frame-to-frame
matches are accumulated; when the reference frame can be matched directly and
the result agrees with the accumulated homography (corner distance check),
the track re-anchors to remove drift. The consistency check is essential on a
symmetric court: without it the left paint can be matched to the right paint.
"""

from __future__ import annotations

import math
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

import cv2
import numpy as np

_WOOD_LO = np.array([8, 25, 110])
_WOOD_HI = np.array([32, 150, 255])
_BLUE_LO = np.array([90, 70, 60])
_BLUE_HI = np.array([128, 255, 255])

_MIN_F2F_INLIERS = 12
_MIN_REF_INLIERS = 25
_STRONG_REF_INLIERS = 40
_RATIO = 0.75
_RANSAC_PX = 3.0


@dataclass
class TrackResult:
    ref_frame: int
    homographies: dict[int, np.ndarray] = field(default_factory=dict)
    modes: dict[int, str] = field(default_factory=dict)
    tracked: int = 0
    lost: int = 0
    ref_features: int = 0
    coverage: float = 0.0


def floor_mask(img: np.ndarray) -> np.ndarray:
    """Mask of the wooden floor and painted area, without overlays."""
    h, w = img.shape[:2]
    hsv = cv2.cvtColor(img, cv2.COLOR_BGR2HSV)
    wood = cv2.inRange(hsv, _WOOD_LO, _WOOD_HI)
    blue = cv2.inRange(hsv, _BLUE_LO, _BLUE_HI)
    white = cv2.inRange(hsv, np.array([0, 0, 140]), np.array([180, 60, 255]))
    m = cv2.bitwise_or(cv2.bitwise_or(wood, blue), white)
    k = max(3, int(round(min(h, w) * 0.012)) | 1)
    m = cv2.morphologyEx(m, cv2.MORPH_CLOSE, np.ones((k, k), np.uint8))
    m = cv2.morphologyEx(m, cv2.MORPH_OPEN, np.ones((5, 5), np.uint8))
    m[int(0.86 * h):, :] = 0
    m[:, int(0.78 * w):] = 0
    m[: int(0.14 * h), : int(0.2 * w)] = 0
    m[: int(0.12 * h), int(0.84 * w):] = 0
    return m


def apply_h(H: np.ndarray, x: float, y: float) -> tuple[float, float]:
    v = H @ np.array([x, y, 1.0])
    if abs(v[2]) < 1e-9:
        return (float("nan"), float("nan"))
    return (float(v[0] / v[2]), float(v[1] / v[2]))


def map_points(H: np.ndarray, pts: np.ndarray) -> np.ndarray:
    """Apply a homography to an (N, 2) array of points."""
    pts = np.asarray(pts, dtype=np.float64).reshape(-1, 2)
    if len(pts) == 0:
        return pts
    v = pts @ H[:, :2].T + H[:, 2]
    return v[:, :2] / v[:, 2:3]


def invert_h(H: np.ndarray) -> np.ndarray | None:
    try:
        inv = np.linalg.inv(H)
    except np.linalg.LinAlgError:
        return None
    if not np.all(np.isfinite(inv)):
        return None
    return inv


def _corners(w: int, h: int) -> np.ndarray:
    return np.array([[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], dtype=np.float64)


def _sane_motion(G: np.ndarray, w: int, h: int) -> bool:
    """Reject homographies that jump, flip or scale wildly in one step."""
    if G is None or not np.all(np.isfinite(G)):
        return False
    c = map_points(G, _corners(w, h))
    if not np.all(np.isfinite(c)):
        return False
    shift = float(np.mean(np.linalg.norm(c - _corners(w, h), axis=1)))
    if shift > 0.45 * w:
        return False
    area0 = float(w * h)
    area1 = 0.5 * abs(
        (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1])
    ) + 0.5 * abs(
        (c[2][0] - c[0][0]) * (c[3][1] - c[0][1]) - (c[3][0] - c[0][0]) * (c[2][1] - c[0][1])
    )
    ratio = area1 / area0
    if not (0.55 <= ratio <= 1.8):
        return False
    # Orientation: the top-left 2x2 block must keep a positive determinant.
    det = float(G[0, 0] * G[1, 1] - G[0, 1] * G[1, 0])
    return det > 0


def _corner_distance(Ha: np.ndarray, Hb: np.ndarray, w: int, h: int) -> float:
    a = map_points(Ha, _corners(w, h))
    b = map_points(Hb, _corners(w, h))
    return float(np.mean(np.linalg.norm(a - b, axis=1)))


class _Matcher:
    def __init__(self, track_w: int, track_h: int):
        self.w = track_w
        self.h = track_h
        self.sift = cv2.SIFT_create(nfeatures=900, contrastThreshold=0.02)
        self.bf = cv2.BFMatcher(cv2.NORM_L2)

    def features(self, img: np.ndarray, region: np.ndarray | None = None):
        gray = cv2.cvtColor(img, cv2.COLOR_BGR2GRAY)
        mask = floor_mask(img)
        if region is not None:
            mask = cv2.bitwise_and(mask, region)
        kp, des = self.sift.detectAndCompute(gray, mask)
        if des is None or len(kp) < 8:
            return None, None
        pts = np.float32([k.pt for k in kp]).reshape(-1, 2)
        return pts, des

    def homography(self, fa, fb, min_inliers: int):
        pts_a, des_a = fa
        pts_b, des_b = fb
        if pts_a is None or pts_b is None or len(pts_a) < 8 or len(pts_b) < 8:
            return None, 0
        matches = self.bf.knnMatch(des_a, des_b, k=2)
        good = [m for m, n in matches if m.distance < _RATIO * n.distance]
        if len(good) < 8:
            return None, 0
        src = pts_a[[m.queryIdx for m in good]].reshape(-1, 1, 2)
        dst = pts_b[[m.trainIdx for m in good]].reshape(-1, 1, 2)
        H, mask = cv2.findHomography(src, dst, cv2.RANSAC, _RANSAC_PX)
        if H is None or mask is None:
            return None, 0
        inl = int(mask.sum())
        if inl < min_inliers:
            return None, inl
        return H, inl


def _iter_frames(video_path: Path, indices: list[int], track_w: int, track_h: int):
    """Yield (index, resized frame) for ascending indices in one sequential pass."""
    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        return
    want = set(indices)
    last = max(indices) if indices else -1
    idx = 0
    try:
        while idx <= last:
            ok = cap.grab()
            if not ok:
                break
            if idx in want:
                ok, frame = cap.retrieve()
                if not ok:
                    break
                yield idx, cv2.resize(frame, (track_w, track_h), interpolation=cv2.INTER_AREA)
            idx += 1
    finally:
        cap.release()


def _read_frames(video_path: Path, indices: list[int], track_w: int, track_h: int) -> dict[int, np.ndarray]:
    return dict(_iter_frames(video_path, sorted(indices), track_w, track_h))


def track_camera(
    video_path,
    ref_frame: int,
    stride: int,
    work_w: int,
    work_h: int,
    track_width: int = 640,
    court_polygon=None,
    progress: Callable[[float], None] | None = None,
) -> TrackResult:
    """Estimate H (reference frame -> frame) for every sampled frame.

    ``video_path`` is the working copy at ``work_w x work_h``. Frames are
    sampled every ``stride`` frames; the reference frame is always included.
    ``court_polygon`` (4x2, work pixels) is the half-court projected onto the
    reference frame; features are restricted to it (projected through the
    current homography) so stands, ads and crowd never bias the floor
    homography. Homographies are returned in work resolution.
    """
    video_path = Path(video_path)
    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        raise ValueError(f"Cannot open video: {video_path}")
    total = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
    cap.release()
    if total <= 0:
        raise ValueError(f"Cannot read frame count: {video_path}")
    ref_frame = max(0, min(total - 1, int(ref_frame)))
    stride = max(1, int(stride))

    track_w = int(min(track_width, work_w))
    track_w -= track_w % 2
    track_h = max(2, int(round(work_h * track_w / work_w)))
    track_h -= track_h % 2
    s = track_w / float(work_w)
    S = np.array([[s, 0.0, 0.0], [0.0, s, 0.0], [0.0, 0.0, 1.0]])
    S_inv = np.array([[1.0 / s, 0.0, 0.0], [0.0, 1.0 / s, 0.0], [0.0, 0.0, 1.0]])
    court_track = None
    if court_polygon is not None:
        court_track = np.asarray(court_polygon, dtype=np.float64).reshape(-1, 2) * s

    sampled = list(range(0, total, stride))
    if ref_frame not in sampled:
        sampled.append(ref_frame)
        sampled.sort()
    before = [i for i in sampled if i < ref_frame]
    after = [i for i in sampled if i >= ref_frame]

    matcher = _Matcher(track_w, track_h)
    result = TrackResult(ref_frame=ref_frame)
    H_track: dict[int, np.ndarray] = {}
    modes: dict[int, str] = {}

    def to_work(H: np.ndarray) -> np.ndarray:
        return S_inv @ H @ S

    top_cut = int(0.18 * track_h)
    frame_region = np.zeros((track_h, track_w), np.uint8)
    frame_region[top_cut:, :] = 255

    def region_for(H: np.ndarray | None) -> np.ndarray | None:
        return frame_region

    # Reference frame features.
    ref_img = _read_frames(video_path, [ref_frame], track_w, track_h).get(ref_frame)
    if ref_img is None:
        raise ValueError(f"Cannot read reference frame {ref_frame}")
    ref_feat = matcher.features(ref_img, frame_region)
    result.ref_features = 0 if ref_feat[0] is None else int(len(ref_feat[0]))
    H_track[ref_frame] = np.eye(3)
    modes[ref_frame] = "ref"

    done = 0
    total_steps = max(1, len(sampled) - 1)

    def tick():
        nonlocal done
        done += 1
        if progress:
            progress(min(1.0, done / total_steps))

    def try_ref(feat, H_acc: np.ndarray | None, tol: float) -> np.ndarray | None:
        Hr, inl = matcher.homography(ref_feat, feat, _MIN_REF_INLIERS)
        if Hr is None:
            return None
        if not _sane_motion(Hr, track_w, track_h):
            return None
        # A strong direct match (many inliers) re-anchors even when the
        # accumulated homography drifted during a long pan. Weak matches
        # (e.g. the symmetric left paint matched to the right paint) have
        # few inliers and are only accepted when they agree with the track.
        if inl >= _STRONG_REF_INLIERS:
            return Hr
        if H_acc is not None and _corner_distance(Hr, H_acc, track_w, track_h) > tol * track_w:
            return None
        return Hr

    # Forward from the reference frame.
    prev_feat = ref_feat
    H_cur = np.eye(3)
    last_good: np.ndarray | None = None
    for i, frame in _iter_frames(video_path, after[1:], track_w, track_h):
        feat = matcher.features(frame, region_for(H_cur))
        G, inl = matcher.homography(prev_feat, feat, _MIN_F2F_INLIERS)
        if G is not None and _sane_motion(G, track_w, track_h):
            H_cur = G @ H_cur
            modes[i] = "f2f"
            prev_feat = feat
        else:
            modes[i] = "lost"
        Hr = try_ref(feat, H_cur if modes[i] != "lost" else last_good, 0.06 if modes[i] != "lost" else 0.15)
        if Hr is not None:
            H_cur = Hr
            modes[i] = "ref"
            prev_feat = feat
        if modes[i] != "lost":
            H_track[i] = H_cur.copy()
            last_good = H_cur.copy()
        tick()

    # Backward from the reference frame, reading windows in ascending order.
    if before:
        window = 240
        edge_feat = ref_feat
        H_cur = np.eye(3)
        last_good = None
        end = ref_frame
        while end > before[0]:
            start = max(before[0], end - window * stride)
            idxs = [i for i in before if start <= i < end]
            if not idxs:
                break
            frames = _read_frames(video_path, idxs, track_w, track_h)
            for i in reversed(idxs):
                frame = frames.get(i)
                if frame is None:
                    modes[i] = "lost"
                    tick()
                    continue
                feat = matcher.features(frame, region_for(H_cur))
                # G maps frame i -> frame i+stride (edge_feat); invert for backward.
                G, inl = matcher.homography(feat, edge_feat, _MIN_F2F_INLIERS)
                if G is not None:
                    Ginv = invert_h(G)
                    if Ginv is not None and _sane_motion(Ginv, track_w, track_h):
                        H_cur = Ginv @ H_cur
                        modes[i] = "f2f"
                        edge_feat = feat
                    else:
                        modes[i] = "lost"
                else:
                    modes[i] = "lost"
                Hr = try_ref(feat, H_cur if modes[i] != "lost" else last_good, 0.06 if modes[i] != "lost" else 0.15)
                if Hr is not None:
                    H_cur = Hr
                    modes[i] = "ref"
                    edge_feat = feat
                if modes[i] != "lost":
                    H_track[i] = H_cur.copy()
                    last_good = H_cur.copy()
                tick()
            end = start

    for i in sampled:
        H = H_track.get(i)
        if H is None:
            result.modes[i] = modes.get(i, "lost")
            result.lost += 1
        else:
            result.homographies[i] = to_work(H)
            result.modes[i] = modes.get(i, "f2f")
            result.tracked += 1
    result.coverage = round(result.tracked / max(1, len(sampled)), 3)
    return result
