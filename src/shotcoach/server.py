"""Legacy Python match server (reference).

The production match server is the Rust binary in ``rust/`` (``shotcoach
serve``). This FastAPI app is kept as a reference implementation of the
match upload, analysis, clip and export endpoints.
"""

from __future__ import annotations

import csv
import io
import json
import os
import re
import tempfile
import threading
import time
import uuid
import zipfile
from pathlib import Path

import cv2
from fastapi import BackgroundTasks, FastAPI, File, Form, Request, UploadFile
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, RedirectResponse, Response
from starlette.background import BackgroundTask
from starlette.concurrency import run_in_threadpool

from shotcoach.match import MATCH_STAGE_RANGES, process_match

DATA_DIR = Path(os.environ.get("SHOTCOACH_DATA", "data"))
DIST_DIR = Path(os.environ.get("SHOTCOACH_DIST", Path(__file__).resolve().parents[2] / "dist"))
VIDEO_EXTS = (".mp4", ".mov", ".m4v", ".webm", ".avi", ".mkv")
VIDEO_MEDIA_TYPES = {
    ".mp4": "video/mp4",
    ".m4v": "video/mp4",
    ".mov": "video/quicktime",
    ".webm": "video/webm",
    ".avi": "video/x-msvideo",
    ".mkv": "video/x-matroska",
}
UPLOAD_CHUNK = 1024 * 1024
FRAME_MAX_WIDTH = 1280
CLIP_MAX_WIDTH = 960
CLIP_PRE_SECONDS = 2.5
CLIP_POST_SECONDS = 1.5
MAX_CLIP_IDS = 60
CLIP_NAME_RE = re.compile(r"^[a-z0-9-]+\.webm$")
_CLIP_LOCK = threading.Lock()

app = FastAPI(title="ShotCoach match (legacy Python)")


async def _stream_to_disk(file: UploadFile, dest: Path):
    """Copy an UploadFile to disk in chunks so large videos never sit in RAM."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    try:
        with dest.open("wb") as out:
            while True:
                chunk = await file.read(UPLOAD_CHUNK)
                if not chunk:
                    break
                out.write(chunk)
    except BaseException:
        dest.unlink(missing_ok=True)
        raise


@app.get("/health")
def health():
    return {"ok": True}


@app.get("/")
def index():
    return RedirectResponse("/match", status_code=302)


# ── Match mode: upload a full match video, analyse it, serve the match app ──
def _match_root() -> Path:
    return Path(DATA_DIR) / "match"


def _match_upload_path(job_id: str) -> Path:
    uploads = _match_root() / "uploads"
    for ext in VIDEO_EXTS:
        candidate = uploads / f"{job_id}{ext}"
        if candidate.exists():
            return candidate
    return uploads / f"{job_id}.mp4"


def _match_paths(job_id: str):
    root = _match_root()
    return (
        _match_upload_path(job_id),
        root / "jobs" / f"{job_id}.json",
        root / "results" / job_id,
    )


_STATUS_LOCK = threading.Lock()


def _set_match_status(
    job_id: str,
    status: str,
    stage: str = "",
    progress: float = 0.0,
    detail: str = "",
    error: str = "",
    shots: int | None = None,
    partial: bool | None = None,
):
    _, status_path, _ = _match_paths(job_id)
    status_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "id": job_id,
        "status": status,
        "stage": stage,
        "progress": round(float(progress), 1),
        "detail": detail,
        "shots": int(shots or 0),
        "partial": bool(status == "processing") if partial is None else bool(partial),
    }
    if error:
        payload["error"] = error
    text = json.dumps(payload, ensure_ascii=False)
    tmp = status_path.with_suffix(".tmp")
    with _STATUS_LOCK:
        tmp.write_text(text, encoding="utf-8")
        for _ in range(25):
            try:
                tmp.replace(status_path)
                return
            except PermissionError:
                time.sleep(0.02)
        status_path.write_text(text, encoding="utf-8")
        tmp.unlink(missing_ok=True)


def _process_match_job(job_id: str):
    src, _, out_dir = _match_paths(job_id)
    cfg_path = _match_root() / "jobs" / f"{job_id}.config.json"
    shots_seen = 0
    try:
        config = json.loads(cfg_path.read_text(encoding="utf-8"))
        _set_match_status(
            job_id, "processing", stage="scan", progress=0.0, detail="Iniciando análisis", shots=0, partial=True
        )

        def progress(stage: str, fraction: float, detail: str = ""):
            lo, hi = MATCH_STAGE_RANGES.get(stage, (0.0, 100.0))
            _set_match_status(
                job_id,
                "processing",
                stage=stage,
                progress=lo + (hi - lo) * fraction,
                detail=detail,
                shots=shots_seen,
                partial=True,
            )

        def on_partial(dataset: dict):
            nonlocal shots_seen
            meta = dataset.get("meta") or {}
            shots_seen = int(meta.get("shots", 0))
            _set_match_status(
                job_id,
                "processing",
                stage="scan",
                progress=float(meta.get("progress", 0.0)),
                detail=f"{shots_seen} tiros detectados",
                shots=shots_seen,
                partial=True,
            )

        dataset = process_match(src, out_dir, config, progress=progress, on_partial=on_partial)
        shots_seen = int((dataset.get("meta") or {}).get("shots", 0))
        _set_match_status(
            job_id, "done", stage="write", progress=100.0, detail="Análisis completado", shots=shots_seen, partial=False
        )
    except Exception as exc:  # surface the failure on the status endpoint
        _set_match_status(
            job_id, "error", stage="error", progress=0.0, detail=str(exc), error=str(exc), shots=shots_seen, partial=False
        )


@app.post("/api/match/upload")
async def match_upload(background: BackgroundTasks, file: UploadFile = File(...), config: str = Form("{}")):
    ext = Path(file.filename or "").suffix.lower()
    if ext not in VIDEO_EXTS:
        return JSONResponse({"error": "expected a video file (.mp4/.mov/.m4v)"}, status_code=400)
    try:
        cfg = json.loads(config or "{}")
    except json.JSONDecodeError:
        return JSONResponse({"error": "config must be valid JSON"}, status_code=400)
    if not isinstance(cfg, dict) or not cfg.get("rim") or len(cfg.get("paint") or []) != 4:
        return JSONResponse({"error": "Falta la calibración: marca el aro y las 4 esquinas de la pintura"}, status_code=400)
    job_id = uuid.uuid4().hex[:12]
    src = _match_root() / "uploads" / f"{job_id}{ext}"
    await _stream_to_disk(file, src)
    cfg_path = _match_root() / "jobs" / f"{job_id}.config.json"
    cfg_path.parent.mkdir(parents=True, exist_ok=True)
    cfg_path.write_text(json.dumps(cfg, ensure_ascii=False), encoding="utf-8")
    _set_match_status(job_id, "queued", stage="queued", progress=0.0, detail="En cola", shots=0, partial=False)
    background.add_task(_process_match_job, job_id)
    return JSONResponse({
        "id": job_id,
        "status_url": f"/api/match/jobs/{job_id}",
        "result_url": f"/api/match/jobs/{job_id}/match.json",
        "video_url": f"/api/match/jobs/{job_id}/video",
    })


@app.get("/api/match/jobs/{job_id}")
def match_job_status(job_id: str):
    _, status_path, _ = _match_paths(job_id)
    with _STATUS_LOCK:
        if not status_path.exists():
            return JSONResponse({"error": "unknown job"}, status_code=404)
        return JSONResponse(json.loads(status_path.read_text(encoding="utf-8")))


@app.get("/api/match/jobs/{job_id}/match.json")
def match_result(job_id: str):
    _, _, out_dir = _match_paths(job_id)
    path = out_dir / "match.json"
    if not path.exists():
        return JSONResponse({"error": "not ready"}, status_code=404)
    return FileResponse(path, media_type="application/json")


@app.get("/api/match/jobs/{job_id}/video")
def match_video(job_id: str):
    src, _, _ = _match_paths(job_id)
    if not src.exists():
        return JSONResponse({"error": "not found"}, status_code=404)
    media_type = VIDEO_MEDIA_TYPES.get(src.suffix.lower(), "video/mp4")
    return FileResponse(src, media_type=media_type)


@app.post("/api/match/frame")
async def match_frame(file: UploadFile = File(...)):
    """Extract a calibration frame with OpenCV for codecs the browser cannot decode."""
    suffix = Path(file.filename or "video.mp4").suffix or ".mp4"
    fd, name = tempfile.mkstemp(suffix=suffix)
    os.close(fd)
    tmp = Path(name)
    try:
        await _stream_to_disk(file, tmp)
        cap = cv2.VideoCapture(str(tmp))
        fps = cap.get(cv2.CAP_PROP_FPS) or 25.0
        total = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
        target = int(min(0.5 * fps, max(0, total - 1)))
        cap.set(cv2.CAP_PROP_POS_FRAMES, target)
        ok, frame = cap.read()
        if not ok:
            cap.set(cv2.CAP_PROP_POS_FRAMES, 0)
            ok, frame = cap.read()
        cap.release()
        if not ok:
            return JSONResponse({"error": "No se pudo leer un fotograma del vídeo"}, status_code=400)
        if frame.shape[1] > FRAME_MAX_WIDTH:
            new_h = max(1, int(round(frame.shape[0] * FRAME_MAX_WIDTH / frame.shape[1])))
            frame = cv2.resize(frame, (FRAME_MAX_WIDTH, new_h), interpolation=cv2.INTER_AREA)
        ok, buf = cv2.imencode(".jpg", frame, [int(cv2.IMWRITE_JPEG_QUALITY), 88])
        if not ok:
            return JSONResponse({"error": "No se pudo codificar el fotograma"}, status_code=500)
        return Response(content=buf.tobytes(), media_type="image/jpeg")
    finally:
        tmp.unlink(missing_ok=True)


# ── Match clips and ZIP export ──────────────────────────────────────────────
_ZONE_LABELS = {
    "paint_center": "Zona (pintura)",
    "wing_l_top": "T2 esquina izq.",
    "wing_r_top": "T2 esquina der.",
    "wing_l_mid": "T2 45° izq.",
    "wing_r_mid": "T2 45° der.",
    "mid_center": "T2 central",
    "corner_l": "Triple esquina izq.",
    "corner_r": "Triple esquina der.",
    "three_l": "Triple 45° izq.",
    "three_c": "Triple central",
    "three_r": "Triple 45° der.",
    "ft": "Tiro libre",
}
CSV_COLUMNS = [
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


def _format_clock(clock_sec: float) -> str:
    s = max(0, int(clock_sec))
    return f"{s // 60:02d}:{s % 60:02d}"


def _player_names(match: dict) -> dict[str, str]:
    names: dict[str, str] = {}
    for side in ("home", "away"):
        roster = ((match.get("teams") or {}).get(side) or {}).get("roster") or []
        for p in roster:
            if isinstance(p, dict) and p.get("id"):
                names[str(p["id"])] = str(p.get("name") or p["id"])
    return names


def _acciones_csv(dataset: dict, events: list[dict]) -> str:
    match = dataset.get("match") or {}
    teams = match.get("teams") or {}
    names = _player_names(match)
    out = io.StringIO()
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(CSV_COLUMNS)
    for ev in events:
        team_side = str(ev.get("team", "home"))
        team_name = ((teams.get(team_side) or {}).get("name")) or team_side
        player_name = names.get(str(ev.get("player", "")), str(ev.get("player", "")))
        parabola = ev.get("parabola") or {}
        writer.writerow([
            ev.get("id", ""),
            ev.get("t", ""),
            ev.get("q", ""),
            _format_clock(float(ev.get("clock", 0.0) or 0.0)),
            team_name,
            player_name,
            "anotado" if ev.get("outcome") == "made" else "fallado",
            ev.get("points", ""),
            ev.get("shotType", ""),
            _ZONE_LABELS.get(str(ev.get("zone", "")), ev.get("zone", "")),
            ev.get("distanceM", ""),
            parabola.get("xfg", ""),
            parabola.get("apexHeightM", ""),
            parabola.get("entryAngleDeg", ""),
            parabola.get("flightTimeS", ""),
            ev.get("playType", ""),
        ])
    return out.getvalue()


def _clip_bounds(ev: dict, duration: float) -> tuple[float, float]:
    t = float(ev.get("t", 0.0) or 0.0)
    t_end = ev.get("tEnd")
    t_end = float(t_end) if t_end is not None else t + 1.5
    start = max(0.0, t - CLIP_PRE_SECONDS)
    end = t_end + CLIP_POST_SECONDS
    if duration > 0:
        end = min(duration, end)
    if end <= start:
        end = min(duration, start + 0.1) if duration > 0 else start + 0.1
    return round(start, 2), round(end, 2)


def _cut_clip(cap: cv2.VideoCapture, dest: Path, start: float, end: float, fps: float, src_w: int, src_h: int):
    out_w, out_h = src_w, src_h
    if out_w > CLIP_MAX_WIDTH:
        out_w = CLIP_MAX_WIDTH
        out_h = int(round(src_h * out_w / src_w))
    out_w = max(2, out_w - (out_w % 2))
    out_h = max(2, out_h - (out_h % 2))
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_name(f"{dest.stem}.{uuid.uuid4().hex[:8]}.tmp.webm")
    writer = cv2.VideoWriter(str(tmp), cv2.VideoWriter_fourcc(*"VP80"), fps, (out_w, out_h))
    if not writer.isOpened():
        tmp.unlink(missing_ok=True)
        raise ValueError("No se pudo crear el clip WebM (VP8)")
    start_frame = max(0, int(round(start * fps)))
    end_frame = max(start_frame + 1, int(round(end * fps)))
    written = 0
    try:
        cap.set(cv2.CAP_PROP_POS_FRAMES, start_frame)
        for _ in range(start_frame, end_frame):
            ok, frame = cap.read()
            if not ok:
                break
            if frame.shape[1] != out_w or frame.shape[0] != out_h:
                frame = cv2.resize(frame, (out_w, out_h), interpolation=cv2.INTER_AREA)
            writer.write(frame)
            written += 1
    except BaseException:
        writer.release()
        tmp.unlink(missing_ok=True)
        raise
    writer.release()
    if written == 0:
        tmp.unlink(missing_ok=True)
        raise ValueError(f"No se pudo leer el vídeo para el clip {dest.name}")
    tmp.replace(dest)


def _ensure_clips(job_id: str, out_dir: Path, src: Path, dataset: dict, events: list[dict]) -> list[dict]:
    clips_dir = out_dir / "clips"
    clips_dir.mkdir(parents=True, exist_ok=True)
    meta_video = (dataset.get("meta") or {}).get("video") or {}
    duration = float(meta_video.get("durationS") or 0.0)
    result = []
    pending = []
    for ev in events:
        shot_id = str(ev["id"])
        start, end = _clip_bounds(ev, duration)
        clip_path = clips_dir / f"{shot_id}.webm"
        result.append({
            "id": shot_id,
            "url": f"/api/match/jobs/{job_id}/clips/{shot_id}.webm",
            "start": start,
            "end": end,
            "durationS": round(end - start, 2),
        })
        if not (clip_path.exists() and clip_path.stat().st_size > 0):
            pending.append((clip_path, start, end))
    if not pending:
        return result
    with _CLIP_LOCK:
        pending = [(p, s, e) for p, s, e in pending if not (p.exists() and p.stat().st_size > 0)]
        if not pending:
            return result
        cap = cv2.VideoCapture(str(src))
        if not cap.isOpened():
            raise ValueError(f"Cannot open video: {src}")
        try:
            fps = cap.get(cv2.CAP_PROP_FPS) or float(meta_video.get("fps") or 25.0)
            src_w = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
            src_h = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
            for clip_path, start, end in pending:
                _cut_clip(cap, clip_path, start, end, fps, src_w, src_h)
        finally:
            cap.release()
    return result


def _load_done_match(job_id: str):
    """Return (dataset, out_dir, None) for a finished job or (None, None, error_response)."""
    _, status_path, out_dir = _match_paths(job_id)
    if not status_path.exists():
        return None, None, JSONResponse({"error": "unknown job"}, status_code=404)
    status = json.loads(status_path.read_text(encoding="utf-8"))
    if status.get("status") != "done":
        return None, None, JSONResponse({"error": "job not finished"}, status_code=409)
    match_path = out_dir / "match.json"
    if not match_path.exists():
        return None, None, JSONResponse({"error": "not ready"}, status_code=404)
    return json.loads(match_path.read_text(encoding="utf-8")), out_dir, None


@app.post("/api/match/jobs/{job_id}/clips")
async def match_clips(job_id: str, request: Request):
    dataset, out_dir, error = _load_done_match(job_id)
    if dataset is None:
        return error
    try:
        body = await request.json()
    except Exception:
        return JSONResponse({"error": "invalid JSON body"}, status_code=400)
    ids = body.get("ids") if isinstance(body, dict) else None
    if not isinstance(ids, list) or not all(isinstance(i, str) for i in ids):
        return JSONResponse({"error": "ids must be a list of shot ids"}, status_code=400)
    if len(ids) > MAX_CLIP_IDS:
        return JSONResponse({"error": f"too many ids (max {MAX_CLIP_IDS})"}, status_code=400)
    unique_ids = list(dict.fromkeys(ids))
    events_by_id = {
        ev["id"]: ev for ev in dataset.get("events", []) if isinstance(ev, dict) and ev.get("id")
    }
    unknown = [i for i in unique_ids if i not in events_by_id]
    if unknown:
        return JSONResponse({"error": f"unknown shot id: {unknown[0]}"}, status_code=404)
    src, _, _ = _match_paths(job_id)
    if not src.exists():
        return JSONResponse({"error": "video not found"}, status_code=404)
    try:
        clips = await run_in_threadpool(
            _ensure_clips, job_id, out_dir, src, dataset, [events_by_id[i] for i in unique_ids]
        )
    except Exception as exc:
        return JSONResponse({"error": str(exc)}, status_code=500)
    return JSONResponse({"clips": clips})


@app.get("/api/match/jobs/{job_id}/clips/{name}")
def match_clip(job_id: str, name: str):
    _, _, out_dir = _match_paths(job_id)
    if not CLIP_NAME_RE.fullmatch(name):
        return JSONResponse({"error": "not found"}, status_code=404)
    clips_dir = (out_dir / "clips").resolve()
    target = (clips_dir / name).resolve()
    if target.parent != clips_dir or not target.is_file():
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(target, media_type="video/webm")


@app.get("/api/match/jobs/{job_id}/export.zip")
def match_export(job_id: str, ids: str | None = None):
    dataset, out_dir, error = _load_done_match(job_id)
    if dataset is None:
        return error
    all_events = [ev for ev in dataset.get("events", []) if isinstance(ev, dict) and ev.get("id")]
    if ids is not None and ids.strip():
        wanted = [i.strip() for i in ids.split(",") if i.strip()]
        by_id = {ev["id"]: ev for ev in all_events}
        unknown = [i for i in wanted if i not in by_id]
        if unknown:
            return JSONResponse({"error": f"unknown shot id: {unknown[0]}"}, status_code=404)
        wanted_set = set(wanted)
        selected = [ev for ev in all_events if ev["id"] in wanted_set]
    else:
        selected = all_events
    src, _, _ = _match_paths(job_id)
    if selected and not src.exists():
        return JSONResponse({"error": "video not found"}, status_code=404)
    try:
        clips = _ensure_clips(job_id, out_dir, src, dataset, selected) if selected else []
    except Exception as exc:
        return JSONResponse({"error": str(exc)}, status_code=500)
    acciones = {"match": dataset.get("match"), "meta": dataset.get("meta"), "events": selected}
    match_path = out_dir / "match.json"
    tmp_zip = out_dir / f"export-{uuid.uuid4().hex[:8]}.zip"
    try:
        with zipfile.ZipFile(tmp_zip, "w", zipfile.ZIP_DEFLATED) as zf:
            zf.writestr("acciones.csv", _acciones_csv(dataset, selected))
            zf.writestr("acciones.json", json.dumps(acciones, ensure_ascii=False, indent=2))
            zf.writestr("partido.json", match_path.read_text(encoding="utf-8"))
            for clip in clips:
                clip_path = out_dir / "clips" / f"{clip['id']}.webm"
                if clip_path.exists():
                    zf.write(clip_path, f"clips/{clip['id']}.webm")
    except Exception as exc:
        tmp_zip.unlink(missing_ok=True)
        return JSONResponse({"error": str(exc)}, status_code=500)
    filename = f"partido-{job_id}-acciones.zip"
    return FileResponse(
        tmp_zip,
        media_type="application/zip",
        headers={"Content-Disposition": f'attachment; filename="{filename}"'},
        background=BackgroundTask(tmp_zip.unlink, missing_ok=True),
    )


def _dist_file(folder: str, name: str):
    base = (DIST_DIR / folder).resolve()
    target = (base / name).resolve()
    if not str(target).startswith(str(base)) or not target.is_file():
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(target)


@app.get("/match", response_class=HTMLResponse)
@app.get("/match/", response_class=HTMLResponse)
def match_page():
    html = DIST_DIR / "match.html"
    if html.exists():
        return HTMLResponse(html.read_text(encoding="utf-8"))
    return HTMLResponse(
        "<!doctype html><html lang='es'><head><meta charset='utf-8'><meta name='viewport' content='width=device-width,initial-scale=1'>"
        "<title>ShotCoach</title></head><body style='font-family:system-ui;margin:24px'>"
        "<h1>ShotCoach: análisis de partido</h1><p>La interfaz de partido no está compilada. "
        "Ejecuta <code>npm run build</code> en la raíz del repositorio y recarga esta página.</p></body></html>"
    )


@app.get("/assets/{name:path}")
def dist_asset(name: str):
    return _dist_file("assets", name)


@app.get("/fonts/{name:path}")
def dist_font(name: str):
    base = (DIST_DIR / "fonts").resolve()
    target = (base / name).resolve()
    if not str(target).startswith(str(base)) or not target.is_file():
        return JSONResponse({"error": "not found"}, status_code=404)
    media = "font/woff2" if target.suffix.lower() == ".woff2" else None
    return FileResponse(target, media_type=media)


@app.get("/brand/{name:path}")
def dist_brand(name: str):
    return _dist_file("brand", name)


@app.get("/sample/{name:path}")
def dist_sample(name: str):
    return _dist_file("sample", name)


def main():
    import uvicorn

    uvicorn.run(app, host=os.environ.get("HOST", "0.0.0.0"), port=int(os.environ.get("PORT", "8000")))


if __name__ == "__main__":
    main()
