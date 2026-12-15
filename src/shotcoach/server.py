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

import json
import os
import re
import uuid
from pathlib import Path

from fastapi import BackgroundTasks, FastAPI, File, UploadFile
from fastapi.responses import FileResponse, HTMLResponse, JSONResponse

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
UPLOADS = DATA_DIR / "uploads"
RESULTS = DATA_DIR / "results"
SHOT_FILE = re.compile(r"shot-\d+\.mp4")

app = FastAPI(title="ShotCoach demo")


def _parse_rim():
    raw = os.environ.get("SHOTCOACH_RIM", "").strip()
    if not raw:
        return None
    points = []
    for part in raw.split(";"):
        x, y = part.split(",")
        points.append((float(x), float(y)))
    return points[0] if len(points) == 1 else points


def _job_paths(job_id: str):
    return (
        UPLOADS / f"{job_id}.mp4",
        RESULTS / job_id,
        RESULTS / f"{job_id}.status.json",
    )


def _set_status(job_id: str, status: str, detail: str = ""):
    _, _, status_path = _job_paths(job_id)
    status_path.parent.mkdir(parents=True, exist_ok=True)
    status_path.write_text(json.dumps({"id": job_id, "status": status, "detail": detail}))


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


@app.get("/", response_class=HTMLResponse)
def index():
    return """<!doctype html><html lang="es"><head><meta name="viewport" content="width=device-width,initial-scale=1">
<title>ShotCoach demo</title><style>body{font-family:system-ui;margin:16px}input,button{font-size:18px;padding:12px}</style></head>
<body><h1>ShotCoach demo</h1>
<p>Sube la grabación completa de una sesión de tiro. El ordenador localiza los tiros,
dibuja la parábola de cada uno y los separa en aciertos y fallos. No es tiempo real.</p>
<form action="/upload" method="post" enctype="multipart/form-data">
<input type="file" name="file" accept="video/*" required><br><br>
<button type="submit">Subir sesión y analizar</button></form></body></html>"""


@app.post("/upload")
async def upload(background: BackgroundTasks, file: UploadFile = File(...)):
    if not (file.filename or "").lower().endswith((".mp4", ".mov", ".m4v")):
        return JSONResponse({"error": "expected an .mp4/.mov clip"}, status_code=400)
    job_id = uuid.uuid4().hex[:12]
    src, _, _ = _job_paths(job_id)
    src.parent.mkdir(parents=True, exist_ok=True)
    src.write_bytes(await file.read())
    _set_status(job_id, "queued")
    background.add_task(_process, job_id)
    return JSONResponse({"id": job_id, "status_url": f"/api/jobs/{job_id}", "result_url": f"/results/{job_id}"})


@app.get("/api/jobs/{job_id}")
def job_status(job_id: str):
    _, _, status_path = _job_paths(job_id)
    if not status_path.exists():
        return JSONResponse({"error": "unknown job"}, status_code=404)
    return JSONResponse(json.loads(status_path.read_text()))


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
    _, job_dir, status_path = _job_paths(job_id)
    manifest_path = job_dir / "manifest.json"
    if not status_path.exists():
        return JSONResponse({"error": "unknown job"}, status_code=404)
    status = json.loads(status_path.read_text())
    if status["status"] != "done" or not manifest_path.exists():
        return (f"<!doctype html><html lang='es'><head><meta http-equiv='refresh' content='3'>"
                f"<meta name='viewport' content='width=device-width,initial-scale=1'><title>ShotCoach</title></head>"
                f"<body><h1>Sesión {job_id}</h1><p>Estado: {status['status']} {status.get('detail', '')}</p>"
                f"<p>Esta página se actualiza sola.</p></body></html>")
    manifest = json.loads(manifest_path.read_text())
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
    _, job_dir, _ = _job_paths(job_id)
    clip = job_dir / "shots" / name
    if not SHOT_FILE.fullmatch(name) or not clip.exists():
        return JSONResponse({"error": "not found"}, status_code=404)
    return FileResponse(clip, media_type="video/mp4")


@app.get("/files/{job_id}/manifest.json")
def manifest_file(job_id: str):
    _, job_dir, _ = _job_paths(job_id)
    path = job_dir / "manifest.json"
    return FileResponse(path, media_type="application/json") if path.exists() else JSONResponse({"error": "not ready"}, status_code=404)


def main():
    import uvicorn

    uvicorn.run(app, host=os.environ.get("HOST", "0.0.0.0"), port=int(os.environ.get("PORT", "8000")))


if __name__ == "__main__":
    main()
