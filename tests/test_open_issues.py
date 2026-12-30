"""Regression tests for the 2026-12 issue sweep (backend side).

Covers #9, #10, #11, #18, #19, #20, #22, #26, #29, #30, #32, #34.
"""

from __future__ import annotations

import io
import json
import threading
import zipfile

import pytest
from fastapi.testclient import TestClient

from shotcoach import server
from shotcoach.pipeline import analyse_flight, classify_shot
from tests.test_session_pipeline import make_two_shot_clip


@pytest.fixture()
def client(tmp_path, monkeypatch):
    monkeypatch.setattr(server, "DATA_DIR", tmp_path / "data")
    monkeypatch.delenv("SHOTCOACH_RIM", raising=False)
    return TestClient(server.app)


# ── #9 traversal in dist static endpoints ────────────────────────────────────
def test_safe_dist_file_rejects_escapes(tmp_path):
    assets = tmp_path / "assets"
    assets.mkdir()
    (assets / "ok.js").write_text("ok")
    secret = tmp_path / "secret.txt"
    secret.write_text("nope")
    assert server._safe_dist_file(assets, "ok.js") is not None
    for bad in ("../secret.txt", "..\\secret.txt", "sub/../../secret.txt"):
        assert server._safe_dist_file(assets, bad) is None


# ── #10 match endpoints validate job_id ──────────────────────────────────────
def test_match_endpoints_reject_bad_job_ids(client):
    for bad in ("nope", "..%2F..%2Fetc", "a" * 40, "ABCDEF123456"):
        assert client.get(f"/api/match/jobs/{bad}").status_code == 404
        assert client.get(f"/api/match/jobs/{bad}/match.json").status_code == 404
        assert client.get(f"/api/match/jobs/{bad}/video").status_code == 404
        assert client.get(f"/api/match/jobs/{bad}/export.zip").status_code == 404
        assert client.post(f"/api/match/jobs/{bad}/clips", json={"ids": []}).status_code in {404, 405}


# ── #11 public/ static files are served from the build root ──────────────────
def test_dist_root_serves_public_files(client, tmp_path, monkeypatch):
    dist = tmp_path / "dist"
    dist.mkdir()
    (dist / "favicon.svg").write_text("<svg/>")
    (dist / "sw.js").write_text("self.addEventListener('fetch', () => {});")
    (dist / "manifest.webmanifest").write_text("{}")
    monkeypatch.setattr(server, "DIST_DIR", dist)
    for name in ("favicon.svg", "sw.js", "manifest.webmanifest"):
        resp = client.get(f"/{name}")
        assert resp.status_code == 200, name
    assert client.get("/missing.txt").status_code == 404


# ── #18 malformed calibration is rejected up front ────────────────────────────
def test_match_upload_rejects_malformed_calibration(client):
    fh = io.BytesIO(b"not really a video")
    resp = client.post(
        "/api/match/upload",
        files={"file": ("clip.mp4", fh, "video/mp4")},
        data={"config": json.dumps({"rim": {"u": "x", "v": 0.5, "radiusU": 0.05}, "paint": [[0, 0]] * 4})},
    )
    assert resp.status_code == 400
    assert "calibración inválida" in resp.json()["error"].lower()

    fh = io.BytesIO(b"not really a video")
    resp = client.post(
        "/api/match/upload",
        files={"file": ("clip.mp4", fh, "video/mp4")},
        data={"config": json.dumps({"rim": {"u": 0.5, "v": 0.5, "radiusU": 0.05}, "paint": [[0, 0]] * 3})},
    )
    assert resp.status_code == 400


# ── #19 SHOTCOACH_RIM is validated, not allowed to explode mid-job ───────────
def test_malformed_rim_env_raises(monkeypatch):
    monkeypatch.setenv("SHOTCOACH_RIM", "0.5")
    with pytest.raises(ValueError):
        server._parse_rim()
    monkeypatch.setenv("SHOTCOACH_RIM", "0.5,abc")
    with pytest.raises(ValueError):
        server._parse_rim()
    monkeypatch.setenv("SHOTCOACH_RIM", "0.5,0.5;0.2,0.4")
    assert server._parse_rim() == [(0.5, 0.5), (0.2, 0.4)]


def test_upload_reports_malformed_rim_as_html(client, monkeypatch):
    monkeypatch.setenv("SHOTCOACH_RIM", "0.5")
    fh = io.BytesIO(b"video")
    resp = client.post("/upload", files={"file": ("clip.mp4", fh, "video/mp4")})
    assert resp.status_code == 400
    assert "text/html" in resp.headers["content-type"]
    assert "SHOTCOACH_RIM" in resp.text


# ── #20 session demo accepts the same containers match mode does ─────────────
def test_session_upload_accepts_webm(client, tmp_path):
    clip = tmp_path / "session.mp4"
    make_two_shot_clip(clip)
    for name in ("session.webm", "session.mkv"):
        with open(clip, "rb") as fh:
            resp = client.post("/upload", files={"file": (name, fh, "video/webm")})
        assert resp.status_code == 200, resp.text
        assert client.get(f"/api/jobs/{resp.json()['id']}").status_code == 200


def test_session_upload_returns_html_error_for_non_video(client):
    resp = client.post("/upload", files={"file": ("notes.txt", b"hello", "text/plain")})
    assert resp.status_code == 400
    assert "text/html" in resp.headers["content-type"]
    assert ".webm" in resp.text


# ── #22 right-to-left flights behave like their mirror ───────────────────────
def _right_to_left_flight():
    # y = ((x - 400) / 100)^2 * 30 + 100, travelled from x=600 down to x=200.
    run = []
    for i in range(21):
        x = 600 - i * 20
        y = ((x - 400) / 100) ** 2 * 30 + 100
        run.append((i, float(x), float(y)))
    return run


def test_entry_angle_is_direction_agnostic():
    run = _right_to_left_flight()
    metrics, curve = analyse_flight(run)
    assert metrics["entry_angle_deg"] > 0
    mirrored = [(f, 800 - x, y) for f, x, y in run]
    mirrored_metrics, _ = analyse_flight(list(reversed(mirrored)))
    assert mirrored_metrics["entry_angle_deg"] == pytest.approx(metrics["entry_angle_deg"], abs=1.0)


def test_right_to_left_make_counts_as_make():
    run = _right_to_left_flight()
    metrics, curve = analyse_flight(run)
    shot = {**metrics, "curve": curve}
    video = {"width": 1000, "height": 1000}
    # Rim sits on the descending branch: x=300 -> y=130.
    assert classify_shot(shot, video, (0.3, 0.13)) == "make"
    assert classify_shot(shot, video, (0.8, 0.9)) == "miss"


# ── #26 CSV formula injection ────────────────────────────────────────────────
def test_csv_sanitises_formula_cells():
    events = [
        {
            "id": "s-001",
            "t": 1.0,
            "q": 1,
            "clock": 30.0,
            "team": "home",
            "player": "=HYPERLINK(\"http://evil\")",
            "outcome": "made",
            "points": 3,
            "shotType": "3P",
            "zone": "three_c",
            "playType": "+cmd|' /C calc'!A0",
        }
    ]
    dataset = {"match": {"teams": {"home": {"name": "@SUM(1+1)", "roster": [{"id": "p1", "name": "-2+3"}]}}}}
    text = server._acciones_csv(dataset, [{**events[0], "player": "p1"}])
    assert "'@SUM(1+1)" in text
    assert "'-2+3" in text
    assert "'+cmd" in text
    # An ID that starts with "s-" must stay untouched (no false positives).
    assert "s-001" in text and "'s-001" not in text


# ── #29 upload error names every accepted container ──────────────────────────
def test_match_upload_error_lists_all_video_extensions(client):
    resp = client.post(
        "/api/match/upload",
        files={"file": ("notes.txt", b"hello", "text/plain")},
        data={"config": "{}"},
    )
    assert resp.status_code == 400
    for ext in server.VIDEO_EXTS:
        assert ext in resp.json()["error"]


# ── #30 session status reads never see a half-written file ───────────────────
def test_session_status_is_atomic_under_concurrency(tmp_path, monkeypatch):
    monkeypatch.setattr(server, "DATA_DIR", tmp_path / "data")
    job_id = "abcdef123456"
    server._set_status(job_id, "queued")
    errors: list[BaseException] = []

    def writer():
        try:
            for i in range(40):
                server._set_status(job_id, "processing", f"step {i}")
        except BaseException as exc:  # pragma: no cover - failure path
            errors.append(exc)

    def reader():
        try:
            for _ in range(40):
                payload = server._read_json(server._job_paths(job_id)[2])
                assert payload is not None and payload["status"] in {"queued", "processing"}
        except BaseException as exc:  # pragma: no cover - failure path
            errors.append(exc)

    threads = [threading.Thread(target=writer) for _ in range(4)]
    threads += [threading.Thread(target=reader) for _ in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert errors == []


# ── #32 long filename suffixes never reach the decoder ───────────────────────
def test_match_frame_long_extension_does_not_500(client):
    resp = client.post(
        "/api/match/frame",
        files={"file": ("movie." + "x" * 250, b"not a video", "application/octet-stream")},
    )
    assert resp.status_code == 400
    assert resp.json()["error"]


# ── #34 export.zip honours the corrected dataset sent by the review screen ───
def test_export_zip_uses_posted_corrections(client, tmp_path):
    job_id = "abcdef123456"
    root = server._match_root()
    (root / "jobs").mkdir(parents=True, exist_ok=True)
    (root / "results" / job_id).mkdir(parents=True, exist_ok=True)
    original = {
        "schema": "shotcoach.match.v1",
        "match": {"teams": {"home": {"name": "Local"}, "away": {"name": "Visitante"}}},
        "meta": {"shots": 1},
        "events": [{"id": "s-001", "outcome": "miss", "points": 0}],
    }
    (root / "results" / job_id / "match.json").write_text(json.dumps(original), encoding="utf-8")
    server._set_match_status(job_id, "done", stage="write", progress=100.0)

    corrected = {**original, "events": [{"id": "s-001", "outcome": "made", "points": 3}]}
    resp = client.post(
        f"/api/match/jobs/{job_id}/export.zip",
        json={"dataset": corrected, "ids": []},
    )
    assert resp.status_code == 200, resp.text
    with zipfile.ZipFile(io.BytesIO(resp.content)) as zf:
        partido = json.loads(zf.read("partido.json").decode("utf-8"))
        acciones = json.loads(zf.read("acciones.json").decode("utf-8"))
    assert partido["events"][0]["outcome"] == "made"
    # ids=[] explicitly exports no clips; the corrected dataset is what ships.
    assert acciones["events"] == []
