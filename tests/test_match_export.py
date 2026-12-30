import csv
import io
import json
import zipfile

import cv2
import numpy as np
import pytest
from fastapi.testclient import TestClient

from shotcoach import server
from tests.synthetic_match import make_match_clip

CSV_HEADER = [
    "id",
    "t",
    "cuarto",
    "reloj",
    "equipo",
    "jugador",
    "resultado",
    "puntos",
    "tipo",
    "zona",
    "distancia_m",
    "xfg",
    "apex_m",
    "angulo_entrada",
    "tiempo_vuelo",
    "tipo_jugada",
]


@pytest.fixture(scope="module")
def job(tmp_path_factory):
    tmp = tmp_path_factory.mktemp("match-export")
    mp = pytest.MonkeyPatch()
    mp.setattr(server, "DATA_DIR", tmp / "data")
    client = TestClient(server.app)
    clip = tmp / "synthetic-match.mp4"
    truth = make_match_clip(clip)
    config = {
        "rim": truth["rim"],
        "paint": truth["paint"],
        "detector": "hsv",
        "teams": {"home": {"name": "CB Prat", "short": "PRA"}, "away": {"name": "CB L'Hospitalet", "short": "HOS"}},
        "players": {"home": [{"number": 7, "name": "Jugador Prueba"}]},
    }
    with open(clip, "rb") as fh:
        resp = client.post(
            "/api/match/upload",
            files={"file": ("synthetic-match.mp4", fh, "video/mp4")},
            data={"config": json.dumps(config)},
        )
    assert resp.status_code == 200, resp.text
    job_id = resp.json()["id"]
    yield {"client": client, "job_id": job_id, "tmp": tmp, "config": config, "clip": clip}
    mp.undo()


def test_upload_streams_chunks_and_preserves_extension(job, monkeypatch, tmp_path):
    client = job["client"]
    monkeypatch.setattr(server, "UPLOAD_CHUNK", 7)
    tiny = tmp_path / "tiny.mp4"
    writer = cv2.VideoWriter(str(tiny), cv2.VideoWriter_fourcc(*"mp4v"), 25, (64, 64))
    assert writer.isOpened()
    for i in range(3):
        frame = np.zeros((64, 64, 3), dtype=np.uint8)
        frame[:] = (50, 60 + i, 70)
        writer.write(frame)
    writer.release()
    payload = tiny.read_bytes()
    for filename, media in (("clip.webm", "video/webm"), ("clip.mov", "video/quicktime"), ("clip.m4v", "video/mp4")):
        resp = client.post(
            "/api/match/upload",
            files={"file": (filename, payload, media)},
            data={"config": json.dumps(job["config"])},
        )
        assert resp.status_code == 200, resp.text
        job_id = resp.json()["id"]
        ext = filename.rsplit(".", 1)[1]
        stored = job["tmp"] / "data" / "match" / "uploads" / f"{job_id}.{ext}"
        assert stored.exists()
        assert stored.read_bytes() == payload
        video = client.get(f"/api/match/jobs/{job_id}/video")
        assert video.status_code == 200
        assert video.headers["content-type"] == media
        assert video.content == payload
        status = client.get(f"/api/match/jobs/{job_id}").json()
        assert status["status"] == "done", status
        assert status["shots"] == 0 and status["partial"] is False


def test_clips_and_export_zip(job):
    client = job["client"]
    job_id = job["job_id"]
    resp = client.post(f"/api/match/jobs/{job_id}/clips", json={"ids": ["s-001", "s-002"]})
    assert resp.status_code == 200, resp.text
    clips = resp.json()["clips"]
    assert [c["id"] for c in clips] == ["s-001", "s-002"]
    for c in clips:
        assert c["url"] == f"/api/match/jobs/{job_id}/clips/{c['id']}.webm"
        assert 0.0 <= c["start"] < c["end"] <= 27.0
        assert c["durationS"] == pytest.approx(c["end"] - c["start"], abs=0.01)
    assert clips[0]["start"] == 0.0
    assert clips[0]["end"] == pytest.approx(3.58, abs=0.01)

    clip_resp = client.get(clips[0]["url"])
    assert clip_resp.status_code == 200
    assert clip_resp.headers["content-type"] == "video/webm"
    assert len(clip_resp.content) > 1000
    assert clip_resp.content[:4] == b"\x1a\x45\xdf\xa3"  # EBML/WebM magic

    clip_path = job["tmp"] / "data" / "match" / "results" / job_id / "clips" / "s-001.webm"
    cap = cv2.VideoCapture(str(clip_path))
    assert cap.isOpened()
    frames = int(cap.get(cv2.CAP_PROP_FRAME_COUNT))
    fps = cap.get(cv2.CAP_PROP_FPS)
    width = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
    height = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
    decoded = 0
    while True:
        ok, _frame = cap.read()
        if not ok:
            break
        decoded += 1
    cap.release()
    assert frames > 0 and decoded == frames
    assert fps == pytest.approx(25.0)
    assert width <= 960 and height <= 540
    assert frames / fps == pytest.approx(clips[0]["durationS"], abs=0.2)

    # existing clips are reused
    again = client.post(f"/api/match/jobs/{job_id}/clips", json={"ids": ["s-001"]})
    assert again.status_code == 200
    assert again.json()["clips"][0]["url"] == clips[0]["url"]

    export = client.get(f"/api/match/jobs/{job_id}/export.zip", params={"ids": "s-001,s-002"})
    assert export.status_code == 200, export.text
    assert export.headers["content-type"] == "application/zip"
    assert export.headers["content-disposition"] == f'attachment; filename="partido-{job_id}-acciones.zip"'
    with zipfile.ZipFile(io.BytesIO(export.content)) as zf:
        names = set(zf.namelist())
        assert {"acciones.csv", "acciones.json", "partido.json", "clips/s-001.webm", "clips/s-002.webm"} <= names
        assert "clips/s-003.webm" not in names
        rows = list(csv.reader(io.StringIO(zf.read("acciones.csv").decode("utf-8"))))
        assert rows[0] == CSV_HEADER
        assert [r[0] for r in rows[1:]] == ["s-001", "s-002"]
        assert rows[1][6] == "anotado" and rows[1][7] == "3"
        assert rows[2][6] == "fallado"
        acciones = json.loads(zf.read("acciones.json").decode("utf-8"))
        assert set(acciones) == {"match", "meta", "events"}
        assert [e["id"] for e in acciones["events"]] == ["s-001", "s-002"]
        assert acciones["match"]["finalScore"] == {"home": 10, "away": 0}
        partido = json.loads(zf.read("partido.json").decode("utf-8"))
        assert len(partido["events"]) == 8
        assert partido["meta"]["partial"] is False
        assert zf.read("clips/s-001.webm") == clip_resp.content


def test_export_zip_without_ids_includes_all_actions(job):
    client = job["client"]
    job_id = job["job_id"]
    export = client.get(f"/api/match/jobs/{job_id}/export.zip")
    assert export.status_code == 200, export.text
    with zipfile.ZipFile(io.BytesIO(export.content)) as zf:
        names = set(zf.namelist())
        acciones = json.loads(zf.read("acciones.json").decode("utf-8"))
        assert [e["id"] for e in acciones["events"]] == [f"s-{i:03d}" for i in range(1, 9)]
        for i in range(1, 9):
            assert f"clips/s-{i:03d}.webm" in names
        rows = list(csv.reader(io.StringIO(zf.read("acciones.csv").decode("utf-8"))))
        assert len(rows) == 9


def test_clips_and_export_validation(job):
    client = job["client"]
    job_id = job["job_id"]
    assert client.post(f"/api/match/jobs/{job_id}/clips", json={"ids": ["s-999"]}).status_code == 404
    too_many = [f"s-{i:03d}" for i in range(1, 62)]
    assert client.post(f"/api/match/jobs/{job_id}/clips", json={"ids": too_many}).status_code == 400
    assert client.post(f"/api/match/jobs/{job_id}/clips", json={"ids": "s-001"}).status_code == 400
    assert (
        client.post(
            f"/api/match/jobs/{job_id}/clips", content=b"not json", headers={"content-type": "application/json"}
        ).status_code
        == 400
    )
    assert client.post("/api/match/jobs/nope/clips", json={"ids": []}).status_code == 404
    assert client.get("/api/match/jobs/nope/export.zip").status_code == 404
    assert client.get(f"/api/match/jobs/{job_id}/export.zip", params={"ids": "s-999"}).status_code == 404

    # invalid clip names never escape the clips directory
    for bad in ("foo.txt", "S-001.webm", "..%2Fmatch.json", "s-001.webm.bak"):
        assert client.get(f"/api/match/jobs/{job_id}/clips/{bad}").status_code == 404
    assert client.get(f"/api/match/jobs/{job_id}/clips/s-001.webm").status_code == 200

    # job not finished -> 409, and status exposes shots/partial
    server._set_match_status("abcdef123456", "processing", stage="scan", progress=10.0, detail="x", shots=3, partial=True)
    assert client.post("/api/match/jobs/abcdef123456/clips", json={"ids": []}).status_code == 409
    assert client.get("/api/match/jobs/abcdef123456/export.zip").status_code == 409
    pending = client.get("/api/match/jobs/abcdef123456").json()
    assert pending["shots"] == 3 and pending["partial"] is True

    done = client.get(f"/api/match/jobs/{job_id}").json()
    assert done["status"] == "done"
    assert done["shots"] == 8
    assert done["partial"] is False


def test_frame_downscales_large_video(job, tmp_path):
    client = job["client"]
    big = tmp_path / "big.mp4"
    writer = cv2.VideoWriter(str(big), cv2.VideoWriter_fourcc(*"mp4v"), 25, (1920, 1080))
    assert writer.isOpened()
    for i in range(10):
        frame = np.zeros((1080, 1920, 3), dtype=np.uint8)
        frame[:] = (40, 80 + i, 120)
        writer.write(frame)
    writer.release()
    with open(big, "rb") as fh:
        resp = client.post("/api/match/frame", files={"file": ("big.mp4", fh, "video/mp4")})
    assert resp.status_code == 200, resp.text
    assert resp.headers["content-type"] == "image/jpeg"
    decoded = cv2.imdecode(np.frombuffer(resp.content, np.uint8), cv2.IMREAD_COLOR)
    assert decoded.shape[1] == 1280 and decoded.shape[0] == 720

    with open(job["clip"], "rb") as fh:
        small = client.post("/api/match/frame", files={"file": ("small.mp4", fh, "video/mp4")})
    assert small.status_code == 200
    decoded_small = cv2.imdecode(np.frombuffer(small.content, np.uint8), cv2.IMREAD_COLOR)
    assert decoded_small.shape[1] == 960 and decoded_small.shape[0] == 540
