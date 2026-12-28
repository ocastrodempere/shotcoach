import cv2
import numpy as np

from shotcoach.pipeline import process_session

RIM = (250 / 320, 120 / 240)  # rim centre as frame fractions (synthetic clip)


def make_two_shot_clip(path):
    """Shot 1 ends at the rim (make); shot 2 ends 55px below it (miss)."""
    width, height, fps = 320, 240, 25
    writer = cv2.VideoWriter(str(path), cv2.VideoWriter_fourcc(*"mp4v"), fps, (width, height))
    assert writer.isOpened()

    def frame(ball=None):
        img = np.full((height, width, 3), (40, 40, 40), dtype=np.uint8)
        if ball:
            cv2.circle(img, ball, 10, (0, 127, 255), -1)
        writer.write(img)

    def flight(end_y, drop):
        for i in range(40):
            t = i / 39
            x = int(30 + 220 * t)
            y = int(190 - drop * t + (drop - (190 - end_y)) * t * t)
            frame((x, y))

    for _ in range(10):
        frame()
    flight(end_y=120, drop=320)  # ends exactly at the rim -> make
    for _ in range(15):
        frame()
    flight(end_y=175, drop=300)  # ends 55px below the rim -> miss
    for _ in range(10):
        frame()
    writer.release()


def test_session_splits_makes_and_misses(tmp_path):
    clip = tmp_path / "session.mp4"
    make_two_shot_clip(clip)

    manifest = process_session(clip, tmp_path / "out", rim=RIM, stride=3)

    assert manifest["counts"] == {"make": 1, "miss": 1, "unknown": 0}
    assert [s["result"] for s in manifest["shots"]] == ["make", "miss"]
    for shot in manifest["shots"]:
        annotated = tmp_path / "out" / "shots" / shot["clip"]
        assert annotated.exists() and annotated.stat().st_size > 0
        assert shot["metrics"]["entry_angle_deg"] > 0
