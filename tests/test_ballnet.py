"""Camera-specific ball detector (skipped when the model is not installed)."""

from pathlib import Path

import cv2
import numpy as np
import pytest

MODEL = Path("data/models/ballnet-ptz.onnx")
CLIP = Path(r"C:/Users/iClon Xtr/.capy/work/clips/camara-movil-ejemplo.mp4")


def test_ballnet_detect_returns_structured_detections():
    if not MODEL.exists():
        pytest.skip("ballnet model not installed")
    from shotcoach.ballnet import BallNetDetector

    det = BallNetDetector(MODEL, conf=0.25)
    frame = np.zeros((540, 960, 3), dtype=np.uint8)
    out = det.detect(frame)
    assert set(out.keys()) >= {"balls", "rims", "persons"}
    assert isinstance(out["balls"], list)
    for b in out["balls"]:
        cx, cy, conf, w, h = b
        assert 0.25 <= conf <= 1.0
        assert w > 0 and h > 0


def test_ballnet_detects_ball_on_real_frame():
    if not MODEL.exists() or not CLIP.exists():
        pytest.skip("ballnet model or clip not available")
    from shotcoach.ballnet import BallNetDetector

    det = BallNetDetector(MODEL, conf=0.25)
    cap = cv2.VideoCapture(str(CLIP))
    cap.set(cv2.CAP_PROP_POS_FRAMES, 54)  # t=2.16 s, ball in the hands of the orange guard
    ok, frame = cap.read()
    cap.release()
    assert ok
    out = det.detect(frame)
    assert out["balls"], "expected at least one ball detection"
    cx, cy, conf, _w, _h = out["balls"][0]
    assert conf >= 0.4
    assert 300 <= cx <= 600 and 200 <= cy <= 420
