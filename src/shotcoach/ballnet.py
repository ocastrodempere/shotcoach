"""Camera-specific ball detector (YOLO11n fine-tuned on PTZ footage from this pavilion).

Model: ``ballnet-ptz.onnx`` (single class: ball), input 960x960 RGB letterboxed,
output ``(1, 5, N)`` with ``cx, cy, w, h, score`` in input pixels. Trained on
frames of the same camera (CB Prat pavilion, 960x540 working resolution) with
hard negatives from the same footage (players, coach, logos, stands).
"""

from __future__ import annotations

from pathlib import Path

import cv2
import numpy as np


class BallNetDetector:
    def __init__(self, model_path, conf: float = 0.25, imgsz: int = 960):
        import onnxruntime as ort

        self.path = Path(model_path)
        if not self.path.exists():
            raise FileNotFoundError(self.path)
        so = ort.SessionOptions()
        so.intra_op_num_threads = 8
        so.inter_op_num_threads = 1
        self.session = ort.InferenceSession(str(self.path), sess_options=so, providers=["CPUExecutionProvider"])
        self.input_name = self.session.get_inputs()[0].name
        self.conf = float(conf)
        self.imgsz = int(imgsz)

    def detect(self, frame: np.ndarray, conf: float | None = None) -> dict:
        """Return ball detections in frame pixels: ``{"balls": [(cx, cy, conf, w, h)]}``."""
        th = self.conf if conf is None else float(conf)
        h, w = frame.shape[:2]
        size = self.imgsz
        scale = min(size / w, size / h)
        nw, nh = int(round(w * scale)), int(round(h * scale))
        canvas = np.full((size, size, 3), 114, dtype=np.uint8)
        resized = cv2.resize(frame, (nw, nh))
        px, py = (size - nw) // 2, (size - nh) // 2
        canvas[py:py + nh, px:px + nw] = resized
        blob = cv2.cvtColor(canvas, cv2.COLOR_BGR2RGB).astype(np.float32) / 255.0
        blob = np.transpose(blob, (2, 0, 1))[None]
        out = self.session.run(None, {self.input_name: blob})[0][0].T
        scores = out[:, 4]
        idx = np.where(scores >= th)[0]
        balls = []
        for i in idx:
            cx, cy, bw, bh = out[i, :4]
            balls.append((
                float((cx - px) / scale),
                float((cy - py) / scale),
                float(scores[i]),
                float(bw / scale),
                float(bh / scale),
            ))
        balls.sort(key=lambda b: -b[2])
        return {"balls": balls, "rims": [], "persons": []}
