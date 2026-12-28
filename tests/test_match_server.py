import json

import pytest
from fastapi.testclient import TestClient

from shotcoach import server
from tests.synthetic_match import make_match_clip


@pytest.fixture(scope="module")
def clip_and_config(tmp_path_factory):
    tmp = tmp_path_factory.mktemp("match-server")
    clip = tmp / "synthetic-match.mp4"
    truth = make_match_clip(clip)
    config = {
        "rim": truth["rim"],
        "paint": truth["paint"],
        "detector": "hsv",
        "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
    }
    return clip, config


@pytest.fixture()
def client(tmp_path, monkeypatch):
    monkeypatch.setattr(server, "DATA_DIR", tmp_path / "data")
    return TestClient(server.app)


def test_match_upload_analyses_and_serves_dataset(client, clip_and_config):
    clip, config = clip_and_config
    with open(clip, "rb") as fh:
        resp = client.post(
            "/api/match/upload",
            files={"file": ("synthetic-match.mp4", fh, "video/mp4")},
            data={"config": json.dumps(config)},
        )
    assert resp.status_code == 200, resp.text
    payload = resp.json()
    job_id = payload["id"]

    status = client.get(f"/api/match/jobs/{job_id}")
    assert status.status_code == 200
    body = status.json()
    assert body["status"] == "done", body
    assert body["progress"] == 100.0
    assert body["stage"] == "write"

    result = client.get(f"/api/match/jobs/{job_id}/match.json")
    assert result.status_code == 200
    dataset = result.json()
    assert dataset["schema"] == "shotcoach.match.v1"
    assert len(dataset["events"]) == 8
    assert dataset["meta"]["made"] == 4 and dataset["meta"]["miss"] == 4
    assert dataset["match"]["finalScore"] == {"home": 10, "away": 0}
    assert dataset["match"]["teams"]["home"]["name"] == "CB Prat"

    video = client.get(f"/api/match/jobs/{job_id}/video")
    assert video.status_code == 200
    assert len(video.content) > 1000


def test_match_upload_requires_calibration(client, clip_and_config):
    clip, _config = clip_and_config
    with open(clip, "rb") as fh:
        resp = client.post(
            "/api/match/upload",
            files={"file": ("clip.mp4", fh, "video/mp4")},
            data={"config": json.dumps({"detector": "hsv"})},
        )
    assert resp.status_code == 400
    assert "calibración" in resp.json()["error"].lower()


def test_match_upload_rejects_non_video(client, clip_and_config):
    _clip, config = clip_and_config
    resp = client.post(
        "/api/match/upload",
        files={"file": ("notes.txt", b"hello", "text/plain")},
        data={"config": json.dumps(config)},
    )
    assert resp.status_code == 400


def test_match_unknown_job_and_page(client):
    assert client.get("/api/match/jobs/nope").status_code == 404
    assert client.get("/api/match/jobs/nope/match.json").status_code == 404
    page = client.get("/match")
    assert page.status_code == 200
    assert "ShotCoach" in page.text


def test_match_frame_extracts_jpeg(client, clip_and_config):
    clip, _config = clip_and_config
    with open(clip, "rb") as fh:
        resp = client.post("/api/match/frame", files={"file": ("clip.mp4", fh, "video/mp4")})
    assert resp.status_code == 200, resp.text
    assert resp.headers["content-type"] == "image/jpeg"
    assert resp.content[:2] == b"\xff\xd8"
    assert len(resp.content) > 2000

    bad = client.post("/api/match/frame", files={"file": ("notes.txt", b"hello", "text/plain")})
    assert bad.status_code == 400
