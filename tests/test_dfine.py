"""D-FINE basketball detector wrapper (skipped when the model is not installed)."""

from __future__ import annotations

from pathlib import Path

import numpy as np
import pytest

MODEL = Path("data/models/dfine-s-ball-fp16.onnx")


@pytest.mark.skipif(not MODEL.exists(), reason="D-FINE model not installed in data/models")
def test_dfine_detect_returns_structured_detections():
    from shotcoach.dfine import DfineDetector

    det = DfineDetector(MODEL, conf=0.3)
    frame = np.full((360, 640, 3), (120, 160, 200), np.uint8)
    out = det.detect(frame)
    assert set(out.keys()) == {"balls", "rims", "persons"}
    for key in ("balls", "rims"):
        for item in out[key]:
            assert len(item) == 5
            assert all(isinstance(v, float) for v in item)
            assert 0.0 <= item[2] <= 1.0
    for item in out["persons"]:
        assert len(item) == 5
        x1, y1, x2, y2, score = item
        assert x2 >= x1 and y2 >= y1
        assert 0.0 <= score <= 1.0


@pytest.mark.skipif(not MODEL.exists(), reason="D-FINE model not installed in data/models")
def test_dfine_detects_ball_on_real_frame():
    import cv2

    from shotcoach.dfine import DfineDetector

    clip = Path("C:/Users/iClon Xtr/.capy/work/clips/camara-movil-ejemplo.mp4")
    if not clip.exists():
        pytest.skip("PTZ sample clip not available")
    cap = cv2.VideoCapture(str(clip))
    cap.set(cv2.CAP_PROP_POS_FRAMES, 125)
    ok, frame = cap.read()
    cap.release()
    assert ok
    det = DfineDetector(MODEL, conf=0.3)
    out = det.detect(frame)
    assert out["balls"], "the held ball at t=5 s should be detected"
    best = max(out["balls"], key=lambda b: b[2])
    assert best[2] >= 0.5
    # ball near the player at the left of the frame
    assert 200 <= best[0] <= 360 and 200 <= best[1] <= 340
    assert out["persons"], "players should be detected"
