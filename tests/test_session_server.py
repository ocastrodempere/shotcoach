import cv2
import numpy as np
import pytest
from fastapi.testclient import TestClient

from shotcoach import server
from tests.test_session_pipeline import make_two_shot_clip


@pytest.fixture()
def client(tmp_path, monkeypatch):
    monkeypatch.setattr(server, "DATA_DIR", tmp_path / "data")
    monkeypatch.setenv("SHOTCOACH_RIM", "0.78125,0.5")
    return TestClient(server.app)


def test_upload_session_page_separates_makes_and_misses(client, tmp_path):
    clip = tmp_path / "session.mp4"
    make_two_shot_clip(clip)

    with open(clip, "rb") as fh:
        resp = client.post("/upload", files={"file": ("session.mp4", fh, "video/mp4")})
    assert resp.status_code == 200
    job_id = resp.json()["id"]

    page = client.get(f"/results/{job_id}")
    assert page.status_code == 200
    assert "Aciertos (1)" in page.text
    assert "Fallos (1)" in page.text
    assert "shot-001.mp4" in page.text and "shot-002.mp4" in page.text
    assert client.get(f"/files/{job_id}/shots/shot-001.mp4").status_code == 200
