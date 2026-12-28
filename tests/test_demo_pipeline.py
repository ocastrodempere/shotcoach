import json

import cv2
import numpy as np
import pytest

from shotcoach.pipeline import process_video


def make_synthetic_clip(path):
    """Orange ball following a known parabola, side view, dark background."""
    width, height, frames, fps = 320, 240, 60, 25
    writer = cv2.VideoWriter(str(path), cv2.VideoWriter_fourcc(*"mp4v"), fps, (width, height))
    assert writer.isOpened()
    for i in range(frames):
        img = np.full((height, width, 3), (40, 40, 40), dtype=np.uint8)
        t = i / (frames - 1)  # 0..1 across the flight
        x = int(30 + t * 260)
        # y in image coords: starts low, peaks mid-flight, ends low
        y = int(190 - 120 * np.sin(np.pi * t))
        cv2.circle(img, (x, y), 10, (0, 127, 255), -1)  # orange ball (BGR)
        writer.write(img)
    writer.release()


def test_parabola_pipeline_recovers_arc_and_entry_angle(tmp_path):
    clip = tmp_path / "synthetic.mp4"
    out = tmp_path / "annotated.mp4"
    metrics_path = tmp_path / "metrics.json"
    make_synthetic_clip(clip)

    metrics = process_video(clip, out, metrics_path)

    assert out.exists() and out.stat().st_size > 0
    cap = cv2.VideoCapture(str(out))
    assert cap.get(cv2.CAP_PROP_FRAME_COUNT) >= 50
    cap.release()

    saved = json.loads(metrics_path.read_text())
    assert saved == metrics
    assert len(metrics["shots"]) == 1
    shot = metrics["shots"][0]
    # Arc peak sits well above release height, and the descent into the rim
    # is steep (parabola ends going down).
    assert shot["arc_peak_y"] < shot["release_y"] - 60
    assert shot["entry_angle_deg"] > 25
    assert shot["flight_frames"] >= 40


def test_missing_file_raises(tmp_path):
    with pytest.raises(FileNotFoundError):
        process_video(tmp_path / "nope.mp4", tmp_path / "o.mp4", tmp_path / "m.json")
