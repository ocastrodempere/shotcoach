# Changelog

All notable changes to ShotCoach are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

The version is declared once in the workspace `Cargo.toml`
(`[workspace.package] version`) and inherited by every crate, including the
`shotcoach-version` crate that embeds the version, short git SHA and UTC build
date into the server (`GET /api/version`) and both web apps.

## [Unreleased]

### Added

- Bundled ONNX models (`models/ballnet-ptz.onnx`, `models/dfine-s-ball-fp16.onnx`,
  `models/yolov8n.onnx`) and ONNX Runtime (`runtime/onnxruntime.dll`), loaded
  automatically without environment setup.
- Automatic detector now prefers the bundled BallNet PTZ model, with D-FINE,
  YOLO and HSV fallbacks; real-video HSV tracking with ROI, rim exclusion and
  occlusion tolerance, plus 2D shot fallback and ball-only actions.

- 3D court view in the match app (Partido, shot detail and shot map) with orbit,
  zoom, camera presets by focus and 3D parabola, replacing the 2D SVG placeholder.
- PDF exports in the match app: full match report (cover, scoreboard, quarter
  splits, team comparison, shot map with zones and profile, box score, shot
  list and notes) and filtered actions play-by-play, ported from the previous
  TypeScript implementation with embedded Barlow fonts, in-app preview and
  download.

## [0.1.0] - 2026-12-25

### Added

- Rust workspace with five crates: `shotcoach-version` (version and schema
  identifiers), `shotcoach-core` (video decoding, ball detection, flight
  tracking, 3D reconstruction, match pipeline, session pipeline), 
  `shotcoach-server` (Axum HTTP server for session and match analysis) and two
  Leptos/WebAssembly frontends (`shotcoach-web-session`, `shotcoach-web-match`).
- Match analysis pipeline: fixed and PTZ tracking cameras, shot classification,
  zones, parabola metrics, xFG, streaks, momentum, actions and clips.
- Match web app (Spanish UI): upload and calibration, live processing progress
  with partial results, replay with 2D court, shot map, percentages, streaks,
  plays, review editor, JSON/CSV exports and clip ZIP export.
- Session web app (Catalan UI): device camera recording, live shot detection,
  session modes, records, audio alerts, shot map and PNG/JSON export.
- Versioning system: `shotcoach-version` crate, `GET /api/version`, version
  shown in both web apps, `app` metadata in exports, `scripts/version.sh` and
  `scripts/bump-version.sh`.
- `CHANGELOG.md`.

### Changed

- Migrated the Python backend and the React/TypeScript frontends to Rust.
- Match pipeline runs directly on the original video in fixed-camera mode
  (no intermediate `work.mp4` transcode).

### Removed

- Python package (`src/shotcoach`), pytest suite and `pyproject.toml`.
- React/Vite/TypeScript frontends, `package.json`, `vite.config.ts` and
  `tsconfig.json`.

[Unreleased]: https://github.com/ocastrodempere/shotcoach/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/ocastrodempere/shotcoach/releases/tag/v0.1.0
