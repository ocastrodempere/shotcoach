# ShotCoach

Basketball shot analysis for coaches and players: shot mechanics, trajectory arc,
per-shot review and full-match analytics from a single camera. The whole stack —
video pipeline, HTTP server and both web apps — is written in Rust.

## Architecture

Cargo workspace with five crates:

| Crate | What it does |
| --- | --- |
| `crates/shotcoach-version` | Single source of truth for the app version, git SHA, build date and dataset schema ids (`shotcoach.match.v1`, `shotcoach.session.v1`). |
| `crates/shotcoach-core` | Video decoding (FFmpeg CLI), ball detection (BallNet PTZ / D-FINE / YOLOv8n ONNX or HSV colour), flight tracking, 3D reconstruction, match pipeline (shots, zones, parabola metrics, xFG, streaks, actions, clips) and session pipeline (makes/misses, annotated clips). |
| `crates/shotcoach-server` | Axum HTTP server: match analysis (`/`, `/match`, `/api/match/*`), session demo (`/session`, `/upload`, `/results/{id}`), static frontend hosting and `/api/version`. |
| `crates/shotcoach-web-session` | Leptos/WebAssembly session app (Catalan UI): device camera recording, live shot detection, session modes, records, audio alerts, shot map and PNG/JSON export. |
| `crates/shotcoach-web-match` | Leptos/WebAssembly match app (Spanish UI): upload + calibration, live progress with partial results, replay with 3D court, 2D shot map, percentages, streaks, plays, review editor, JSON/CSV/PDF exports (full match report and filtered actions) and clip ZIP. |

Static assets (CSS, fonts, icons, brand, sample match) live in `public/` and
`web/`; `scripts/build-web.sh` compiles both WebAssembly frontends with
`wasm-bindgen` and assembles `dist/`.

## Requirements

- Rust (stable, 2021 edition) and the `wasm32-unknown-unknown` target
- `wasm-bindgen-cli` matching the `wasm-bindgen` crate version
- `ffmpeg` and `ffprobe` in `tools/` (gitignored) or on `PATH`
- Bundled ONNX models in `models/` (nothing to download):
  - `ballnet-ptz.onnx` — camera-specific PTZ ball model (`ballnet`/`ptz`; default `auto`)
  - `dfine-s-ball-fp16.onnx` — D-FINE basketball: ball, hoop and person
  - `yolov8n.onnx` — YOLOv8n ball detector
- Bundled ONNX Runtime in `runtime/` (`onnxruntime.dll` on Windows). It is
  loaded automatically; `ORT_DYLIB_PATH` can still override it. Models can also
  be overridden with `ballnetModelPath`, `dfineModelPath` or `modelPath`, and
  `models/` or `data/models/` are searched automatically.

## Build and run

```sh
# Server + web frontends into dist/
bash scripts/build.sh

# Run the server (defaults: HOST=0.0.0.0 PORT=8000 SHOTCOACH_DATA=data SHOTCOACH_DIST=dist)
./target/release/shotcoach
```

Open:

- `http://localhost:8000/` — redirects to the match analysis app
- `http://localhost:8000/match` — match analysis app (upload a full match video)
- `http://localhost:8000/session` — session app (record or upload a shooting session)
- `http://localhost:8000/api/version` — version and build info

Environment variables:

- `SHOTCOACH_DATA` — data directory (default `data`)
- `SHOTCOACH_DIST` — frontend bundle directory (default `dist`)
- `SHOTCOACH_RIM` — rim calibration for the session demo (`x,y` fractions, several separated by `;`)
- `SHOTCOACH_MODEL` — path to the YOLO ONNX model
- `HOST` / `PORT` — listen address (default `0.0.0.0:8000`)

For access from a phone on mobile data, put the server behind Tailscale Serve
(`tailscale serve --bg 8000`) instead of exposing it publicly: the demo has no
authentication.

## Match analysis app

1. Upload a match video (fixed camera or PTZ tracking camera).
2. Mark the hoop (centre and edge) and the four paint corners on a frame.
3. Fill in match metadata, teams, rosters and analysis quality.
4. Follow processing progress; partial results open automatically as soon as the
   first shots are detected.
5. Explore the tabs: **Partido** (replay with scoreboard, 3D court with camera
   presets and orbit/zoom, timeline, shot detail and 3D parabola), **Mapa de
   tiro** (zones, heat map, shot dots, zone table, shot profile, 3D shot view),
   **Porcentajes** (team comparison, quarters, box score, play types), **Rachas**
   (momentum chart, runs, player streaks, droughts), **Jugadas** (filterable
   play-by-play, clip preview, PDF/CSV/JSON export, clips ZIP) and **Datos**
   (full match report PDF, full JSON export, shots CSV, play-by-play CSV, box
   score CSV).
6. **Revisar jugadas** lets you assign team, player, shot type, outcome and play
   type; saving recomputes score, quarters, percentages, xFG and exports. The
   PDF report includes cover, scoreboard, quarter splits, team comparison, shot
   map with zones and profile, box score, full shot list and notes; filtered
   actions PDFs paginate play-by-play by quarter.

## Session app

Record a shooting session from the device camera (or upload a recording to the
demo page). The app guides camera placement, detects the hoop and the ball
trail, counts makes and misses automatically, supports session modes (free,
fixed attempts, target makes, streak, timed, buzzer, points target, zone
circuit, duel), keeps personal records in local storage, plays synthesised
audio alerts and spoken tallies, and shows a shot map with PNG and JSON export.

## Versioning

- The version lives once in the workspace `Cargo.toml` (`[workspace.package]
  version`) and is inherited by every crate.
- `shotcoach-version` embeds the version, short git SHA and UTC build date at
  compile time (`build.rs`) and exposes `info()`, `version_string()`, `short()`
  and `info_json()`.
- The server exposes `GET /api/version`:
  `{"name":"ShotCoach","version":"0.1.0","schema":"shotcoach.match.v1","gitSha":"…","buildDate":"…"}`.
- Both web apps show the version in their UI; the match JSON export includes
  `schema` and `app: {name, version}`; the session JSON export includes
  `schema` and `app`.
- `scripts/version.sh` prints the current version with git info.
- `scripts/bump-version.sh <x.y.z>` bumps the workspace version, opens a new
  `CHANGELOG.md` section and updates the compare links.
- Changes are documented in [CHANGELOG.md](CHANGELOG.md) (Keep a Changelog,
  Semantic Versioning).

## Tests

```sh
cargo test --workspace --release
```

- `shotcoach-core`: image ops, actions, camera tracking, match pipeline,
  session pipeline (synthetic clips generated on the fly).
- `shotcoach-server`: session upload/results, match upload/dataset, frame
  extraction, clips and ZIP export, validation and version endpoint.
- `shotcoach-web-match`: match analytics, court geometry (2D and 3D), export
  builders (JSON/CSV/PDF), PDF layout and asset tests.
- `shotcoach-web-session`: session logic, modes, records, guidance, ball
  detection, trail, shot map, overlay, audio and analysis helpers.
- `shotcoach-version`: version metadata consistency.

## Performance

The Rust pipeline replaces the previous Python implementation. Measured on the
same machine (32 cores, RTX 3070 Ti, release builds):

| Workload | Python | Rust | Speed-up |
| --- | --- | --- | --- |
| Match analysis, 60 s 1080p clip | 36.6 s | 3.0 s | ~12× |
| Session analysis, 30 s 960×540 clip | 2.6 s | 1.6 s | ~1.6× |
| Full 528 s 1080p match (estimated from 60 s clip) | ~322 s | ~26.5 s | ~12× |

Decoding is the floor: reading the 60 s clip costs ~2.9 s of CPU (or ~2.6 s
with CUDA decode), so further gains depend on decode throughput rather than the
analysis code. The match pipeline in fixed-camera mode scans the original video
directly (no intermediate `work.mp4` transcode).

## Known limitations

- Shots are inferred from ball flight and geometry relative to the calibrated
  hoop; team, player, play type and free throws are assigned in the review
  editor. Rebounds, fouls and turnovers are not invented.
- Camera access requires a secure context (`localhost` or HTTPS).
- The session app's automatic hoop check is a colour/shape heuristic; manual
  rim calibration is available when it misses.
