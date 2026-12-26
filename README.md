# ShotCoach

Basketball match analysis for coaches: shot detection, 3D trajectory reconstruction, zones, actions and an interactive dashboard from a single camera.

## Match analysis: Rust engine

The match server and pipeline are written in Rust in `rust/` (crate `shotcoach`), with no Python or OpenCV:

- **Video input**: `ffprobe`/`ffmpeg` (metadata, sampling by `stride`, scaling, frame extraction and WebM VP8 clips).
- **Detection**: ball by ONNX model (own BallNet PTZ, D-FINE, YOLOv8n) through ONNX Runtime (`ort`, dynamic loading) or pure-Rust HSV colour; persons and hoops with D-FINE on fixed **and** moving cameras. The automatic detector picks the first available model.
- **Moving camera (PTZ)**: frame tracking by homography with FAST + rotated BRIEF features, Hamming matching and RANSAC (replaces OpenCV SIFT).
- **Shots**: flight segmentation, 3D reconstruction by Levenberg–Marquardt, made/missed, miss type, zone, parabola and xFG.
- **Actions**: attacks (one possession per team, grouping passes), on-ball defence (attributed to the defending team), direct and indirect screens, throw-ins and baseline inbound, cuts, passes, rebounds and turnovers. They work with fixed or moving cameras when a person detector is available, and still produce possessions, inbound, rebounds and turnovers with ball only. Teams are separated by jersey colour and, when indistinguishable (white/black), by shot anchors and proximity.
- **Server**: streaming multipart upload, job status with partial progress, `match.json`, video with `Range`, calibration frame, clips and ZIP export; serves the built interface in `dist/`.

```sh
npm install                                                # frontend dependencies
npm run build                                              # interface -> dist/
npm run server:rust                                        # http://localhost:8000/match (HOST, PORT, SHOTCOACH_DATA, SHOTCOACH_DIST)
cargo test --manifest-path rust/Cargo.toml                 # unit tests + synthetic e2e + server
cargo run --release --manifest-path rust/Cargo.toml -- analyze partido.mp4 salida config.json
```

For the ONNX models, `ort` loads `libonnxruntime` at runtime: set `ORT_DYLIB_PATH` (or `SHOTCOACH_ORT_LIB`) if it is not on the usual paths; without models, the HSV detector still works. Models are read from the same paths as before (`data/models/ballnet-ptz.onnx`, `data/models/dfine-s-ball-fp16.onnx`, `data/models/yolov8n.onnx`).

## Match analysis app

1. Open `http://localhost:8000/match` (or `npm run dev` and open `/match.html`).
2. Upload a match video (fixed camera or PTZ tracking camera).
3. Mark the hoop (centre and edge) and the four paint corners on a frame.
4. Fill in match metadata, teams, rosters and analysis quality.
5. Follow processing progress; partial results open automatically as soon as the first shots are detected.
6. Explore the tabs: **Partido** (replay with scoreboard, 3D court with camera presets and orbit/zoom, timeline, shot detail and 3D parabola), **Mapa de tiro** (zones, heat map, shot dots, zone table, shot profile, 3D shot view), **Porcentajes** (team comparison, quarters, box score, play types), **Rachas** (momentum chart, runs, player streaks, droughts), **Jugadas** (filterable play-by-play, clip preview, PDF/CSV/JSON export, clips ZIP) and **Datos** (full match report PDF, full JSON export, shots CSV, play-by-play CSV, box score CSV).
7. **Revisar jugadas** lets you assign team, player, shot type, outcome and play type; saving recomputes score, quarters, percentages, xFG and exports. The PDF report includes cover, scoreboard, quarter splits, team comparison, shot map with zones and profile, box score, full shot list and notes; filtered actions PDF exports the play-by-play grouped by quarter.

Checks: `npm test`, `npm run typecheck`, `npm run build`, `npm run test:rust`.

## Legacy Python reference

`src/shotcoach/` keeps the previous Python match engine as a reference implementation (the Rust engine is the one used by the server). It has its own tests under `tests/`:

```sh
uv venv --python 3.12 .venv
uv pip install -p .venv -e ".[dev]"
.venv/bin/pytest
```

## Status

The match analysis engine and server are written in Rust (`rust/`, see `odd/tasks/rust-migration.md`); the legacy Python engine stays as reference only. This is a clean-room implementation built from published research and permissively licensed components only; no code is copied from unlicensed repositories (the GitHub `shot-tracker` project informed the architecture and metric set, but has no licence, so its code is not reused). The shot map reuses the CB Prat Lab half-court template, zone geometry and colour scale from the club's own repository.
