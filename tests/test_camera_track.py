"""Camera tracking (PTZ) tests on synthetic footage with a known homography."""

from __future__ import annotations

import math
from pathlib import Path

import cv2
import numpy as np
import pytest

from shotcoach.camera_track import (
    _corner_distance,
    _sane_motion,
    apply_h,
    invert_h,
    map_points,
    track_camera,
)

W, H = 640, 360


def _floor_texture(seed: int = 7) -> np.ndarray:
    """Wood-coloured floor with blue paint and white lines (SIFT-friendly)."""
    rng = np.random.default_rng(seed)
    img = np.full((H, W, 3), (120, 160, 200), np.uint8)
    # blue paint block
    cv2.rectangle(img, (180, 90), (460, 280), (190, 110, 30), -1)
    cv2.rectangle(img, (180, 90), (460, 280), (245, 245, 245), 4)
    # white court lines
    cv2.line(img, (0, 300), (W, 300), (245, 245, 245), 4)
    cv2.line(img, (320, 0), (320, H), (245, 245, 245), 4)
    cv2.circle(img, (320, 180), 70, (245, 245, 245), 4)
    cv2.circle(img, (320, 180), 12, (245, 245, 245), -1)
    # wood grain and random marks
    for _ in range(220):
        x, y = int(rng.integers(0, W)), int(rng.integers(0, H))
        c = int(rng.integers(90, 150))
        cv2.circle(img, (x, y), int(rng.integers(1, 4)), (c, c + 30, c + 70), -1)
    for _ in range(40):
        x, y = int(rng.integers(0, W)), int(rng.integers(0, H))
        cv2.line(img, (x, y), (x + int(rng.integers(-40, 40)), y + int(rng.integers(-12, 12))), (110, 140, 170), 1)
    return img


def _write_video(path: Path, frames: list[np.ndarray], fps: float = 25.0):
    writer = cv2.VideoWriter(str(path), cv2.VideoWriter_fourcc(*"mp4v"), fps, (W, H))
    assert writer.isOpened()
    for f in frames:
        writer.write(f)
    writer.release()


def _pan_sequence(ref: np.ndarray, n: int = 24):
    """Known homographies: pan right 5 px/frame with a slight zoom."""
    frames, Hs = [], []
    for i in range(n):
        s = 1.0 + 0.002 * i
        tx = 5.0 * i
        ty = 1.5 * i
        Hm = np.array([[s, 0.0, tx], [0.0, s, ty], [0.0, 0.0, 1.0]])
        frame = cv2.warpPerspective(ref, Hm, (W, H), borderMode=cv2.BORDER_REPLICATE)
        frames.append(frame)
        Hs.append(Hm)
    return frames, Hs


def test_track_camera_recovers_known_pan(tmp_path):
    ref = _floor_texture()
    frames, Hs = _pan_sequence(ref, 24)
    video = tmp_path / "pan.mp4"
    _write_video(video, frames)

    res = track_camera(video, 0, 1, W, H, track_width=W)
    assert res.coverage >= 0.9
    assert res.ref_features >= 30
    for i in range(1, len(frames)):
        Hm = res.homographies.get(i)
        assert Hm is not None, f"frame {i} lost"
        # reference centre mapped through the recovered homography
        got = apply_h(Hm, W / 2, H / 2)
        want = apply_h(Hs[i], W / 2, H / 2)
        assert math.hypot(got[0] - want[0], got[1] - want[1]) < 6.0, f"frame {i}: {got} vs {want}"


def test_track_camera_reference_in_the_middle(tmp_path):
    ref = _floor_texture()
    frames, Hs = _pan_sequence(ref, 21)
    video = tmp_path / "pan-mid.mp4"
    _write_video(video, frames)

    res = track_camera(video, 10, 1, W, H, track_width=W)
    assert res.coverage >= 0.85
    # H maps reference frame (10) pixels to frame i pixels: H_i @ inv(H_10)
    for i in (0, 5, 15, 20):
        Hm = res.homographies.get(i)
        assert Hm is not None, f"frame {i} lost"
        want = Hs[i] @ np.linalg.inv(Hs[10])
        got = apply_h(Hm, W / 2, H / 2)
        exp = apply_h(want, W / 2, H / 2)
        assert math.hypot(got[0] - exp[0], got[1] - exp[1]) < 8.0


def test_sane_motion_rejects_jumps_and_flips():
    ok = np.array([[1.0, 0.0, 8.0], [0.0, 1.0, 3.0], [0.0, 0.0, 1.0]])
    assert _sane_motion(ok, W, H)
    jump = np.array([[1.0, 0.0, 400.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    assert not _sane_motion(jump, W, H)
    flip = np.array([[-1.0, 0.0, W], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    assert not _sane_motion(flip, W, H)
    zoom = np.array([[3.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 1.0]])
    assert not _sane_motion(zoom, W, H)


def test_corner_distance_and_invert():
    a = np.eye(3)
    b = np.array([[1.0, 0.0, 10.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    assert abs(_corner_distance(a, b, W, H) - 10.0) < 1e-6
    inv = invert_h(b)
    assert inv is not None
    x, y = apply_h(b, 12.0, 34.0)
    x2, y2 = apply_h(inv, x, y)
    assert abs(x2 - 12.0) < 1e-6 and abs(y2 - 34.0) < 1e-6
    pts = map_points(b, np.array([[0.0, 0.0], [10.0, 10.0]]))
    assert np.allclose(pts, [[10.0, 0.0], [20.0, 10.0]])


def test_track_camera_rejects_mirrored_duplicate(tmp_path):
    """A mirrored copy of the court (like the opposite paint) must not steal the track."""
    ref = _floor_texture()
    # mirrored copy placed to the right of the original
    mirror = cv2.flip(ref, 1)
    canvas = np.full((H, W * 2, 3), (120, 160, 200), np.uint8)
    canvas[:, :W] = ref
    canvas[:, W:] = mirror
    frames, Hs = [], []
    for i in range(20):
        tx = 8.0 * i  # pan from the original towards the mirrored copy
        Hm = np.array([[1.0, 0.0, tx], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
        frame = cv2.warpPerspective(canvas, np.array([[1.0, 0.0, -tx], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]), (W, H))
        # frame shows canvas shifted by tx: frame(x) = canvas(x + tx)
        frames.append(frame)
        Hs.append(Hm)
    video = tmp_path / "mirror.mp4"
    _write_video(video, frames)
    res = track_camera(video, 0, 1, W, H, track_width=W)
    assert res.coverage >= 0.8
    for i in (5, 10, 15, 19):
        Hm = res.homographies.get(i)
        assert Hm is not None
        got = apply_h(Hm, W / 2, H / 2)
        # the reference centre moves left in the frame as the view pans right
        want_x = W / 2 - 8.0 * i
        assert abs(got[0] - want_x) < 12.0, f"frame {i}: {got} vs x={want_x}"
