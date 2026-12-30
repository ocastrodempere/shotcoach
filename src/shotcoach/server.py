"""Demo server (session mode): upload a whole shooting-session recording,
the computer scans it, cuts one annotated clip per shot and classifies
makes/misses against the configured rim position(s).

Run locally and expose ONLY over a private network (Tailscale Serve on the
coach's own tailnet, or the home LAN). Never port-forward this demo to the
public internet: it has no authentication.

Rim calibration: set SHOTCOACH_RIM to "x,y" frame fractions (one hoop) or
"x1,y1;x2,y2" (both hoops), e.g. SHOTCOACH_RIM="0.56,0.38;0.17,0.50".
Without it, shots are listed as unclassified.
"""

from __future__ import annotations

import csv
import html
import io
import json
import math
import os
import re
import tempfile
import threading
import time
import uuid
import zipfile
from pathlib import Path

import cv2
from fastapi import BackgroundTasks, FastAPI, File, Form, HTTPException, Request, UploadFile
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse, RedirectResponse, Response
from starlette.background import BackgroundTask
from starlette.concurrency import run_in_threadpool

from shotcoach.match import MATCH_STAGE_RANGES, process_match
from shotcoach.pipeline import YoloBallDetector, process_session

MODEL_URL = "https://huggingface.co/salim4n/yolov8n-detect-onnx/resolve/main/yolov8n-onnx-web/yolov8n.onnx"
_detector = None


def _get_detector():
    """Use the YOLO ONNX detector only if its file is present; else HSV.

    Place the model at SHOTCOACH_MODEL or data/models/yolov8n.onnx to enable
    it (see README). No download is attempted implicitly.
    """
    global _detector
    if _detector is not None:
        return _detector
    try:
        model_path = Path(os.environ.get("SHOTCOACH_MODEL", DATA_DIR / "models" / "yolov8n.onnx"))
        _detector = YoloBallDetector(model_path) if model_path.exists() else False
    except Exception:
        _detector = False  # process_session falls back to the HSV detector
    return _detector or None

DATA_DIR = Path(os.environ.get("SHOTCOACH_DATA", "data"))
SHOT_FILE = re.compile(r"shot-\d+\.mp4")
JOB_ID = re.compile(r"[0-9a-f]{12}")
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
_SESSION_STATUS_LOCK = threading.Lock()

app = FastAPI(title="ShotCoach demo")


def _parse_rim():
    """Parse SHOTCOACH_RIM ("x,y" or "x1,y1;x2,y2") and fail loudly if malformed."""
    raw = os.environ.get("SHOTCOACH_RIM", "").strip()
    if not raw:
        return None
    points = []
    for part in raw.split(";"):
        bits = part.split(",")
        if len(bits) != 2:
            raise ValueError(f"SHOTCOACH_RIM debe ser 'x,y' o 'x1,y1;x2,y2' (recibido {raw!r})")
        try:
            x, y = (float(b) for b in bits)
        except ValueError as exc:
            raise ValueError(f"SHOTCOACH_RIM tiene una coordenada no numérica: {part!r}") from exc
        if not (math.isfinite(x) and math.isfinite(y)):
            raise ValueError(f"SHOTCOACH_RIM tiene una coordenada no finita: {part!r}")
        points.append((x, y))
    return points[0] if len(points) == 1 else points


@app.on_event("startup")
def _validate_startup_config():
    """Fail at startup, not mid-job, when SHOTCOACH_RIM is malformed (#19)."""
    _parse_rim()


def _job_paths(job_id: str):
    # Derived from DATA_DIR on each call so runtime overrides are honoured.
    uploads = DATA_DIR / "uploads"
    results = DATA_DIR / "results"
    return (
        uploads / f"{job_id}.mp4",
        results / job_id,
        results / f"{job_id}.status.json",
    )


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


def _require_job_id(job_id: str) -> None:
    # Job ids are 12 lowercase hex chars; rejecting anything else blocks path
    # traversal (e.g. backslashes on Windows) and reflected HTML injection.
    if not JOB_ID.fullmatch(job_id):
        raise HTTPException(status_code=404, detail="unknown job")


def _set_status(job_id: str, status: str, detail: str = ""):
    # Written via a temp file + atomic replace so concurrent /api/jobs reads
    # never observe a half-written JSON payload (#30).
    _, _, status_path = _job_paths(job_id)
    status_path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps({"id": job_id, "status": status, "detail": detail})
    tmp = status_path.with_name(f"{status_path.name}.{uuid.uuid4().hex[:8]}.tmp")
    with _SESSION_STATUS_LOCK:
        tmp.write_text(text, encoding="utf-8")
        for _ in range(25):
            try:
                tmp.replace(status_path)
                return
            except PermissionError:
                time.sleep(0.02)
        status_path.write_text(text, encoding="utf-8")
        tmp.unlink(missing_ok=True)


def _read_json(status_path: Path) -> dict | None:
    """Read a JSON state file under the status lock; None when missing/unreadable."""
    with _SESSION_STATUS_LOCK:
        try:
            return json.loads(status_path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return None


def _process(job_id: str):
    src, job_dir, _ = _job_paths(job_id)
    try:
        _set_status(job_id, "processing")
        process_session(src, job_dir, rim=_parse_rim(), detector=_get_detector())
        _set_status(job_id, "done")
    except Exception as exc:  # demo: surface the failure on the status endpoint
        _set_status(job_id, "error", str(exc))


@app.get("/health")
def health():
    return {"ok": True}


@app.get("/")
def index():
    return RedirectResponse("/match", status_code=302)


@app.get("/session", response_class=HTMLResponse)
def session_demo():
    return """<!doctype html><html lang="es"><head><meta name="viewport" content="width=device-width,initial-scale=1">
<title>ShotCoach demo</title><style>body{font-family:system-ui;margin:16px}input,button{font-size:18px;padding:12px}</style></head>
<body><h1>ShotCoach demo</h1>
<p>Sube la grabación completa de una sesión de tiro. El ordenador localiza los tiros,
dibuja la parábola de cada uno y los separa en aciertos y fallos. No es tiempo real.</p>
<form action="/upload" method="post" enctype="multipart/form-data">
<input type="file" name="file" accept="video/*" required><br><br>
<button type="submit">Subir sesión y analizar</button></form>
<p><a href="/match">Análisis de partido: subir un vídeo completo y extraer tiros, zonas, rachas y datos</a></p></body></html>"""


@app.post("/upload")
async def upload(background: BackgroundTasks, file: UploadFile = File(...)):
    try:
        _parse_rim()
    except ValueError as exc:
        return HTMLResponse(
            f"<h1>Configuración inválida</h1><p>{html.escape(str(exc))}</p><p><a href='/session'>Volver</a></p>",
            status_code=400,
        )
    ext = Path(file.filename or "").suffix.lower()
    if ext not in VIDEO_EXTS:
        return HTMLResponse(
            "<h1>Vídeo no válido</h1>"
            f"<p>Se esperaba un vídeo ({', '.join(VIDEO_EXTS)}).</p>"
            "<p><a href='/session'>Volver</a></p>",
            status_code=400,
        )
    job_id = uuid.uuid4().hex[:12]
    src, _, _ = _job_paths(job_id)
    await _stream_to_disk(file, src)
    _set_status(job_id, "queued")
    background.add_task(_process, job_id)
    return JSONResponse({"id": job_id, "status_url": f"/api/jobs/{job_id}", "result_url": f"/results/{job_id}"})


@app.get("/api/jobs/{job_id}")
def job_status(job_id: str):
    _require_job_id(job_id)
    _, _, status_path = _job_paths(job_id)
    payload = _read_json(status_path) if status_path.exists() else None
    if payload is None:
        return JSONResponse({"error": "unknown job"}, status_code=404)
    return JSONResponse(payload)


def _section(title: str, shots: list, color: str, job_id: str) -> str:
    cards = []
    for s in shots:
        m = s["metrics"]
        cards.append(
            f'<div class="card"><h3>Tiro {s["index"]} · t={s["start_sec"]}s</h3>'
            f'<video controls playsinline preload="metadata" src="/files/{job_id}/shots/{s["clip"]}"></video>'
            f'<p>Entrada: {m["entry_angle_deg"]}° · arco: y={m["arc_peak_y"]}px · '
            f'liberación: ({m["release_x"]}, {m["release_y"]})</p>'
            f'<p><a href="/files/{job_id}/shots/{s["clip"]}" download>Descargar clip</a></p></div>'
        )
    body = "".join(cards) or "<p>Sin tiros en esta categoría.</p>"
    return f'<section><h2 style="color:{color}">{title} ({len(shots)})</h2>{body}</section>'


@app.get("/results/{job_id}", response_class=HTMLResponse)
def result_page(job_id: str):
    _require_job_id(job_id)
    _, job_dir, status_path = _job_paths(job_id)
    manifest_path = job_dir / "manifest.json"
    if not status_path.exists():
        return JSONResponse({"error": "unknown job"}, status_code=404)
    status = _read_json(status_path)
    if status is None:
        return JSONResponse({"error": "unknown job"}, status_code=404)
    if status["status"] != "done" or not manifest_path.exists():
        detail = html.escape(str(status.get("detail", "")))
        refresh = "" if status["status"] == "error" else "<meta http-equiv='refresh' content='3'>"
        return (f"<!doctype html><html lang='es'><head>{refresh}"
                f"<meta name='viewport' content='width=device-width,initial-scale=1'><title>ShotCoach</title></head>"
                f"<body><h1>Sesión {job_id}</h1><p>Estado: {status['status']} {detail}</p>"
                f"<p>{'Ha fallado el procesado.' if status['status'] == 'error' else 'Esta página se actualiza sola.'}</p></body></html>")
    manifest = _read_json(manifest_path)
    if manifest is None:
        return JSONResponse({"error": "unknown job"}, status_code=404)
    shots = manifest["shots"]
    return f"""<!doctype html><html lang="es"><head><meta name="viewport" content="width=device-width,initial-scale=1">
<title>ShotCoach — aciertos y fallos</title>
<style>body{{font-family:system-ui;margin:16px;background:#111;color:#eee}}
.card{{background:#1e1e1e;border-radius:12px;padding:12px;margin:12px 0}}
video{{width:100%;border-radius:8px}}a{{color:#7dd3fc}}</style></head>
<body><h1>ShotCoach demo — resultado de la sesión</h1>
{_section("✅ Aciertos", [s for s in shots if s["result"] == "make"], "#4ade80", job_id)}
{_section("❌ Fallos", [s for s in shots if s["result"] == "miss"], "#f87171", job_id)}
{_section("Sin clasificar", [s for s in shots if s["result"] == "unknown"], "#fbbf24", job_id)}
<p><a href="/files/{job_id}/manifest.json">Descargar manifiesto JSON</a></p>
</body></html>"""


@app.get("/files/{job_id}/shots/{name}")
def shot_clip(job_id: str, name: str):
    _require_job_id(job_id)
    _, job_dir, _ = _job_paths(job_id)
    clip = job_dir / "shots" / name
    if not SHOT_FILE.fullmatch(name) or not clip.exists():
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(clip, media_type="video/mp4")


@app.get("/files/{job_id}/manifest.json")
def manifest_file(job_id: str):
    _require_job_id(job_id)
    _, job_dir, _ = _job_paths(job_id)
    path = job_dir / "manifest.json"
    return FileResponse(path, media_type="application/json") if path.exists() else JSONResponse({"error": "not ready"}, status_code=404)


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


def _finite_number(value) -> bool:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    return math.isfinite(float(value))


def _valid_rim(value) -> bool:
    if not isinstance(value, dict):
        return False
    if not all(_finite_number(value.get(key)) for key in ("u", "v", "radiusU")):
        return False
    return float(value["radiusU"]) > 0


def _valid_paint(value) -> bool:
    if not isinstance(value, (list, tuple)) or len(value) != 4:
        return False
    for point in value:
        if not isinstance(point, (list, tuple)) or len(point) != 2:
            return False
        if not all(_finite_number(n) for n in point):
            return False
    return True


@app.post("/api/match/upload")
async def match_upload(background: BackgroundTasks, file: UploadFile = File(...), config: str = Form("{}")):
    ext = Path(file.filename or "").suffix.lower()
    if ext not in VIDEO_EXTS:
        return JSONResponse(
            {"error": f"expected a video file ({'/'.join(VIDEO_EXTS)})"}, status_code=400
        )
    try:
        cfg = json.loads(config or "{}")
    except json.JSONDecodeError:
        return JSONResponse({"error": "config must be valid JSON"}, status_code=400)
    rim = cfg.get("rim") if isinstance(cfg, dict) else None
    paint = cfg.get("paint") if isinstance(cfg, dict) else None
    if not rim or not paint:
        return JSONResponse({"error": "Falta la calibración: marca el aro y las 4 esquinas de la pintura"}, status_code=400)
    if not _valid_rim(rim) or not _valid_paint(paint):
        return JSONResponse(
            {
                "error": (
                    "Calibración inválida: el aro necesita u, v y radiusU numéricos "
                    "y la pintura 4 puntos [u, v]"
                )
            },
            status_code=400,
        )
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
    _require_job_id(job_id)
    _, status_path, _ = _match_paths(job_id)
    with _STATUS_LOCK:
        if not status_path.exists():
            return JSONResponse({"error": "unknown job"}, status_code=404)
        return JSONResponse(json.loads(status_path.read_text(encoding="utf-8")))


@app.get("/api/match/jobs/{job_id}/match.json")
def match_result(job_id: str):
    _require_job_id(job_id)
    _, _, out_dir = _match_paths(job_id)
    path = out_dir / "match.json"
    if not path.exists():
        return JSONResponse({"error": "not ready"}, status_code=404)
    return FileResponse(path, media_type="application/json")


@app.get("/api/match/jobs/{job_id}/video")
def match_video(job_id: str):
    _require_job_id(job_id)
    src, _, _ = _match_paths(job_id)
    if not src.exists():
        return JSONResponse({"error": "not found"}, status_code=404)
    media_type = VIDEO_MEDIA_TYPES.get(src.suffix.lower(), "video/mp4")
    return FileResponse(src, media_type=media_type)


@app.post("/api/match/frame")
async def match_frame(file: UploadFile = File(...)):
    """Extract a calibration frame with OpenCV for codecs the browser cannot decode."""
    # Only known, short video extensions reach mkstemp: an arbitrarily long or
    # odd suffix breaks the temp file name/decoder (#32).
    suffix = Path(file.filename or "video.mp4").suffix.lower()
    if suffix not in VIDEO_EXTS:
        suffix = ".mp4"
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


CSV_FORMULA_PREFIXES = ("=", "+", "-", "@", "\t", "\r")


def _csv_safe(value):
    """Neutralise spreadsheet formula injection (=, +, -, @) (#26)."""
    if isinstance(value, str) and value.startswith(CSV_FORMULA_PREFIXES):
        return "'" + value
    return value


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
        row = [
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
        ]
        writer.writerow([_csv_safe(v) for v in row])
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
    _require_job_id(job_id)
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
    _require_job_id(job_id)
    _, _, out_dir = _match_paths(job_id)
    if not CLIP_NAME_RE.fullmatch(name):
        return JSONResponse({"error": "not found"}, status_code=404)
    clips_dir = (out_dir / "clips").resolve()
    target = (clips_dir / name).resolve()
    if target.parent != clips_dir or not target.is_file():
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(target, media_type="video/webm")


@app.api_route("/api/match/jobs/{job_id}/export.zip", methods=["GET", "POST"])
async def match_export(job_id: str, request: Request, ids: str | None = None):
    _require_job_id(job_id)
    dataset, out_dir, error = _load_done_match(job_id)
    if dataset is None:
        return error
    wanted: list[str] | None = None
    if ids is not None and ids.strip():
        wanted = [i.strip() for i in ids.split(",") if i.strip()]
    if request.method == "POST":
        # Review corrections live in the browser; POST sends the edited
        # dataset so the ZIP matches what the coach sees (#34).
        try:
            body = await request.json()
        except Exception:
            return JSONResponse({"error": "invalid JSON body"}, status_code=400)
        corrected = body.get("dataset") if isinstance(body, dict) else None
        if isinstance(corrected, dict) and isinstance(corrected.get("events"), list):
            dataset = corrected
        body_ids = body.get("ids") if isinstance(body, dict) else None
        if isinstance(body_ids, list) and all(isinstance(i, str) for i in body_ids):
            wanted = list(body_ids)
    all_events = [ev for ev in dataset.get("events", []) if isinstance(ev, dict) and ev.get("id")]
    if wanted is None:
        selected = all_events
    elif not wanted:
        selected = []
    else:
        by_id = {ev["id"]: ev for ev in all_events}
        unknown = [i for i in wanted if i not in by_id]
        if unknown:
            return JSONResponse({"error": f"unknown shot id: {unknown[0]}"}, status_code=404)
        wanted_set = set(wanted)
        selected = [ev for ev in all_events if ev["id"] in wanted_set]
    src, _, _ = _match_paths(job_id)
    if selected and not src.exists():
        return JSONResponse({"error": "video not found"}, status_code=404)
    try:
        clips = _ensure_clips(job_id, out_dir, src, dataset, selected) if selected else []
    except Exception as exc:
        return JSONResponse({"error": str(exc)}, status_code=500)
    acciones = {"match": dataset.get("match"), "meta": dataset.get("meta"), "events": selected}
    tmp_zip = out_dir / f"export-{uuid.uuid4().hex[:8]}.zip"
    try:
        with zipfile.ZipFile(tmp_zip, "w", zipfile.ZIP_DEFLATED) as zf:
            zf.writestr("acciones.csv", _acciones_csv(dataset, selected))
            zf.writestr("acciones.json", json.dumps(acciones, ensure_ascii=False, indent=2))
            zf.writestr("partido.json", json.dumps(dataset, ensure_ascii=False, indent=2))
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


def _safe_dist_file(base: Path, name: str) -> Path | None:
    """Resolve name under base, refusing anything that escapes it (#9)."""
    root = base.resolve()
    target = (root / name).resolve()
    if not target.is_relative_to(root) or not target.is_file():
        return None
    return target


def _dist_file(folder: str, name: str):
    target = _safe_dist_file(DIST_DIR / folder, name)
    if target is None:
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
    target = _safe_dist_file(DIST_DIR / "fonts", name)
    if target is None:
        return JSONResponse({"error": "not found"}, status_code=404)
    media = "font/woff2" if target.suffix.lower() == ".woff2" else None
    return FileResponse(target, media_type=media)


@app.get("/brand/{name:path}")
def dist_brand(name: str):
    return _dist_file("brand", name)


@app.get("/sample/{name:path}")
def dist_sample(name: str):
    return _dist_file("sample", name)


@app.get("/{name:path}")
def dist_public_file(name: str):
    """Serve files copied from public/ to the build root (favicon, sw.js, manifest, court image) (#11)."""
    target = _safe_dist_file(DIST_DIR, name)
    if target is None:
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(target)


def main():
    import uvicorn

    # Loopback by default: exposing the unauthenticated demo to the whole LAN
    # must be an explicit opt-in (HOST=0.0.0.0) or via `tailscale serve` (#16).
    uvicorn.run(app, host=os.environ.get("HOST", "127.0.0.1"), port=int(os.environ.get("PORT", "8000")))


if __name__ == "__main__":
    main()
