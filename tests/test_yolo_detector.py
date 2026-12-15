import numpy as np

from shotcoach.pipeline import YoloBallDetector


class _FakeInput:
    name = "images"


class _FakeSession:
    """Minimal ONNX-like session returning YOLOv8 [1, 84, 8400] output."""

    def __init__(self, bag):
        self.bag = bag

    def get_inputs(self):
        return [_FakeInput()]

    def run(self, _outputs, _feeds):
        return [self.bag]


def _detector(bag):
    det = object.__new__(YoloBallDetector)
    det.session = _FakeSession(bag)
    det.input_name = "images"
    det.conf = 0.25
    return det


def _pred_with_anchor(cols: dict) -> np.ndarray:
    pred = np.zeros((1, 84, 8400), dtype=np.float32)
    for anchor_idx, values in cols.items():
        for row, value in values.items():
            pred[0, row, anchor_idx] = value
    return pred


def test_sports_ball_score_reads_class_column_32():
    # One anchor at canvas centre (320, 320), box 100x100; columns 4..83 are
    # class scores, so COCO class 32 (sports ball) lives in column 36.
    bag = _pred_with_anchor({0: {0: 320, 1: 320, 2: 100, 3: 100, 36: 0.9}})
    frame = np.zeros((640, 640, 3), dtype=np.uint8)

    hit = _detector(bag)(frame)

    assert hit is not None
    assert abs(hit[0] - 320) < 1 and abs(hit[1] - 320) < 1


def test_other_class_column_32_is_not_reported_as_ball():
    # Column 32 is COCO class 28 (suitcase); only a real sports-ball score
    # should produce a detection.
    bag = _pred_with_anchor({0: {0: 320, 1: 320, 2: 100, 3: 100, 32: 0.9}})
    frame = np.zeros((640, 640, 3), dtype=np.uint8)

    assert _detector(bag)(frame) is None


def test_box_coordinates_map_back_through_letterbox():
    # 320x180 frame: scale 2 -> 640x360, padded 140px top/bottom. A box
    # centred at canvas (320, 320) is frame point (160, 90).
    bag = _pred_with_anchor({0: {0: 320, 1: 320, 2: 100, 3: 100, 36: 0.9}})
    frame = np.zeros((180, 320, 3), dtype=np.uint8)

    hit = _detector(bag)(frame)

    assert hit is not None
    assert abs(hit[0] - 160) < 1 and abs(hit[1] - 90) < 1
