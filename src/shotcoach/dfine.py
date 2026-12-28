"""D-FINE basketball detector (ball / rim / person) on ONNX Runtime.

Model: ``dfine-s-ball-fp16.onnx`` (Apache-2.0, subi2288/basketball-dfine-s-640-onnx),
fine-tuned on indoor basketball footage. Input 640x640 RGB in [0, 1] (NCHW),
outputs ``logits`` (1, 300, 3) and ``pred_boxes`` (1, 300, 4) with normalised
``cx, cy, w, h``. Classes: 0 ball, 1 rim, 2 person.
"""

from __future__ import annotations

from pathlib import Path

import cv2
import numpy as np

CLASSES = ("ball", "rim", "person")
_INPUT = 640


class DfineDetector:
    def __init__(self, model_path, conf: float = 0.25):
        import onnxruntime as ort

        self.path = Path(model_path)
        if not self.path.exists():
            raise FileNotFoundError(self.path)
        so = ort.SessionOptions()
        so.intra_op_num_threads = 4
        so.inter_op_num_threads = 1
        self.session = ort.InferenceSession(str(self.path), sess_options=so, providers=["CPUExecutionProvider"])
        self.input_name = self.session.get_inputs()[0].name
        self.conf = float(conf)

    def detect(self, frame: np.ndarray, conf: float | None = None) -> dict:
        """Return detections in frame pixels: balls, rims, persons."""
        th = self.conf if conf is None else float(conf)
        h, w = frame.shape[:2]
        rgb = cv2.resize(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB), (_INPUT, _INPUT))
        x = np.ascontiguousarray((rgb.astype(np.float32) / 255.0).transpose(2, 0, 1)[None])
        logits, boxes = self.session.run(None, {self.input_name: x})
        probs = 1.0 / (1.0 + np.exp(-np.clip(logits[0], -60.0, 60.0)))
        out: dict[str, list] = {"balls": [], "rims": [], "persons": []}
        for cls, key in ((0, "balls"), (1, "rims"), (2, "persons")):
            idx = np.where(probs[:, cls] >= th)[0]
            for i in idx:
                cx, cy, bw, bh = boxes[0, i]
                x1 = float((cx - bw * 0.5) * w)
                y1 = float((cy - bh * 0.5) * h)
                x2 = float((cx + bw * 0.5) * w)
                y2 = float((cy + bh * 0.5) * h)
                score = float(probs[i, cls])
                if key == "persons":
                    out[key].append((x1, y1, x2, y2, score))
                else:
                    out[key].append(((x1 + x2) * 0.5, (y1 + y2) * 0.5, score, x2 - x1, y2 - y1))
        return out
