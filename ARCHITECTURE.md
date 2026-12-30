# ShotCoach desktop architecture

Status: target architecture, agreed 2026-12-28. Phases 0-3 are implemented
(2026-12-28): design tokens, the server module split with the profile store
behind `/api/profile`, and the Tauri 2 shell crate `shotcoach-desktop`
(verified by launch smoke tests on Windows). Phase 4 is partial: Windows
MSI/NSIS bundles build with the npm-distributed Tauri CLI; clean-machine
launches on macOS and Linux are still pending. Anything not listed in
"Current state" is a phase with an acceptance check, not a promise.
The shooting-session feature was removed from the app and the repo on
2026-12-28; only match analysis remains. Historical records below may
still mention it.

## Principles

1. One backend. The Axum server in `shotcoach-server` is the only backend,
   in the browser and in the desktop app. No Tauri commands duplicating HTTP
   routes, no second API to keep in sync.
2. One origin. Every screen is served from the same loopback origin, so
   relative URLs, cookies and WASM fetches behave identically everywhere.
3. Files are the storage of record. Videos and datasets are large binaries;
   they stay on disk. A database, if one ever appears, indexes jobs, it does
   not contain media.
4. Reuse the screens that work. The match Leptos/WASM app is the product
   UI. The desktop app is a shell around it, not a rewrite.
5. No speculative layers. A seam is added only where a second implementation
   is already a concrete, dated need (see the job store trigger below).

## Current state (verified in the repo)

- Workspace of five crates: `shotcoach-version` (version and schema ids),
  `shotcoach-core` (video pipeline), `shotcoach-server` (Axum HTTP),
  `shotcoach-web-match` (Leptos/WASM), and `shotcoach-desktop` (Tauri 2
  shell: loopback server plus one window).
- `/` serves `web/home.html` (built into `dist/` by `scripts/build-web.sh`),
  `/api/jobs` lists match jobs, `/match?job=<id>` reopens a match
  analysis. The onboarding profile is stored server-side in
  `<data>/profile.json` behind `GET`/`PUT /api/profile` (Phase 2).
- Jobs persist as status JSON files plus outputs under `data/`:
  matches in `data/match/{jobs,uploads,results}/`.
  Match datasets compress to `match.json.gz` at rest. Writes go through
  `atomic_write`.
- `serve_listener(state, listener)` already lets a caller bind the socket
  itself and serve on it. That is the seam the desktop shell needs.
- `crates/shotcoach-server/src/lib.rs` is a thin router over `state`, `pages`,
  `jobs`, `match_routes` and `media` modules (Phase 1).

## Target system

```
+-------------------------------------------------------------+
| Desktop app (Tauri 2, crate shotcoach-desktop)              |
|  main.rs: resolve dirs, bind 127.0.0.1:0, spawn server,     |
|  wait for /health, open window on http://127.0.0.1:<port>/  |
+------------------------------+------------------------------+
                               | same process, loopback HTTP
+------------------------------v------------------------------+
| shotcoach-server (Axum)                                     |
|  pages       /            home shell + onboarding           |
|              /match      Leptos/WASM match app              |
|              /session    Leptos/WASM session app            |
|              /results/id session result page                |
|  api         /api/jobs, /api/match/*, /api/jobs/*           |
|  files       /files/..., clips, video, static dist/         |
+------+-------------------------------+----------------------+
       |                               |
+------v-----------------+   +---------v------------------+
| shotcoach-core         |   | JobStore (filesystem impl) |
| pipeline, detection,   |   | status JSON in, job list   |
| clips, export data     |   | out; atomic writes         |
+------------------------+   +----------------------------+
       |
       v
 data dir: uploads, results, match/jobs, models, logs
```

In a plain browser the Tauri box disappears and the server is started by the
`shotcoach` binary exactly as today. Nothing in the web apps knows whether a
desktop shell is around them.

## Crate boundaries

| Crate | Owns | Must not |
| --- | --- | --- |
| `shotcoach-version` | App version, build info, schema ids (`shotcoach.match.v1`) | Any behaviour |
| `shotcoach-core` | Video decode, detection, flights, 3D, datasets, clips | HTTP, HTML, filesystem layout of the server |
| `shotcoach-server` | HTTP routes, job store, uploads, static `dist/`, export files | Pipeline internals, UI markup beyond fallback pages |
| `shotcoach-web-match` | Match UI (Spanish) | Server paths outside its own fetch calls |
| `shotcoach-web-session` | Session UI (Catalan) | Match API |
| `shotcoach-desktop` | Window, server lifecycle, platform dirs, bundled resources | Business logic, routes, its own API |

## HTTP contract (existing, now documented)

| Route | Purpose |
| --- | --- |
| `GET /`, `GET /home` | Home shell: onboarding, library, entry points |
| `GET /api/jobs` | `{jobs: [...]}` newest first (see below) |
| `GET /session`, `GET /match` | The two WASM apps (`/match?job=<id>` deep link) |
| `POST /upload`, `GET /api/jobs/{id}`, `GET /results/{id}` | Session flow |
| `POST /api/match/upload`, `GET /api/match/jobs/{id}`, `.../match.json`, `.../video`, `.../clips`, `.../export.zip` | Match flow |

`/api/jobs` item shape (pinned by server tests):

```json
{
  "id": "ab12cd34ef56", "kind": "match", "status": "done",
  "title": "CB Prat vs CB L'Hospitalet", "shots": 42,
  "detail": "Análisis completado", "updated_at": 1766918400,
  "url": "/match?job=ab12cd34ef56"
}
```

Session items add `makes` and `misses` when a manifest exists. `title` for a
match comes from the stored upload config (competition, else teams, else
"Partido"). The library links only to URLs the server itself emitted.

## Data model on disk

```
<data>/
  uploads/<session-job>.mp4
  results/<session-job>.status.json, results/<session-job>/manifest.json + shots/
  match/
    uploads/<match-job>.<ext>
    jobs/<match-job>.json            status, jobs/<match-job>.config.json
    results/<match-job>/match.json.gz, clips/*.webm
  models/                            optional model overrides
```

Job lifecycle states are the strings already written by the server:
`queued`, `processing`, `done`, `error`. Listing reads the same status files
the status endpoints serve, so the library can never disagree with the app.

Scalability trigger for a database: listing cost is one small JSON read per
job. That is fine for a local app (hundreds of jobs). Revisit only when a
real library passes roughly 500 jobs or multi-user sync becomes a funded
requirement. Until then the seam is the `JobStore` functions inside the
server, not a new crate.

## Server modularisation (Phase 1 refactor, no route changes)

`lib.rs` splits by responsibility, routes and payloads unchanged:

- `state.rs`: `AppState`, path helpers, `atomic_write`.
- `jobs.rs`: job store reads/writes, `list_jobs`, titles, mtimes.
- `pages.rs`: `home_page`, `match_page`, `index`, `dist_fallback`, fallbacks.
- `session_routes.rs`, `match_routes.rs`: the two flows.
- `media.rs`: frame extraction, clip cutting, CSV and ZIP export.

Acceptance: `cargo test -p shotcoach-server` green before and after, and the
route table in this document still matches `app()`.

## Frontend architecture and design direction

Three pages, three jobs, one origin (antislop R-37 direction source: the
existing tokens in `web/match.css`, formalised in Phase 0; there is no
`DESIGN.md` yet and none may be invented over the brand):

- Identity comes from `match.css` today: Barlow and Barlow Condensed, paper
  and ink neutrals, brand blue `#0054a6`, arena navy for video, green/red
  reserved for made/miss. Phase 0 extracts these custom properties into
  `web/tokens.css`, loaded by all three pages, so home stops carrying a
  private palette.
- `home.html` stays a static shell page (vanilla JS): onboarding form,
  profile chip, job library, two entry links. It has no app state worth a
  framework. Migration trigger: search, filters or editing on the library.
- `match` and `session` stay Leptos/WASM apps. Navigation between screens is
  plain anchors to real routes (`/`, `/match?job=`, `/session`,
  `/results/{id}`), never a client-side router over dead links (R-24).

Design Read (antislop): desktop work tool for coaches reviewing their own
analyses, in the existing paper and ink visual language of the match app,
ENERGY 1 / RHYTHM 2 / MOTION 1. Reasons (R-31, one line each): cards only for
jobs, because the library is a scannable list of discrete analyses; brand
blue only for the primary action, because it already means "action" in the
match app; no gradients, glass or glow, because the existing app earns trust
with flat paper surfaces and rules, not decoration; Barlow Condensed for
numbers and headings, because the match app already uses it for scores.

Onboarding and profile: the profile lives in `<data>/profile.json` behind
`GET`/`PUT /api/profile` (guest by default; Phase 2 shipped 2026-12-28), so
it survives WebView profile clears and is shared by every page.
The Google button stays disabled and labelled "próximamente" until a real
auth provider exists; a button that only looks real is a defect (R-26/C-2).

## Desktop shell (Phase 3, crate `shotcoach-desktop`)

Tauri 2, because it is Rust end to end, reuses the server crate directly and
ships small compared with a bundled browser. Responsibilities, all in
`src/main.rs` plus config:

1. Resolve directories: data under the OS app-data dir (never the process
   working directory, which an installed app does not control), `dist/`,
   models and tools from bundled resources.
2. Bind `127.0.0.1:0`, build `AppState`, spawn `serve_listener` on Tauri's
   async runtime, poll `/health`, then open one window (1280x800, minimum
   1024x640) at that origin. The browser binary keeps `HOST`/`PORT` behaviour
   for development and Tailscale use.
3. Nothing else. No Tauri commands, no plugins beyond what the window needs,
   capabilities restricted to the core webview. CSP allows the loopback
   origin only.

Platform constraints to design for, not discover later:

- WebViews differ: Windows WebView2 (Chromium), macOS WKWebView, Linux
  WebKitGTK. WASM and `.webm` clips work on all three; original H.264 uploads
  may not play in WebKitGTK. Mitigation in Phase 3: keep review playback on
  server clips where possible and show an honest fallback (download/open
  externally) when `canPlayType` says no, instead of a black player.
- Bundling needs `ffmpeg`/`ffprobe` per target, ONNX models, the ONNX
  Runtime shared library and `dist/` as resources, icons generated from
  `public/icons/`, and code signing/notarisation where the OS requires it.
  That is Phase 4, per platform, with a launch checklist per OS.

Security model: desktop mode binds loopback on an ephemeral port and needs
no account. Known limit: any local process can reach that port. Accepted for
single-user local software; the trigger to add a per-launch token (checked by
server middleware, injected by the shell) is public distribution. The server
binary alone keeps the documented no-auth warning for network exposure.

## Phases and acceptance checks

| Phase | Work | Acceptance (evidence required) |
| --- | --- | --- |
| 0 | `web/tokens.css` from `match.css`; write `DESIGN.md` from those tokens and the dials above. Done 2026-12-28 | All three pages load tokens; no visual change to match/session (home adopts the paper tokens, session identity unchanged) |
| 1 | Server module split; `/` home, `/api/jobs`, `/match?job=` (already in) | Done 2026-12-28: `cargo test -p shotcoach-server` 13/13. The split had corrupted UTF-8 literals (double-encoded Spanish text) and a gzip-body `match.json` response; both repaired (plain JSON served from `match.json.gz` at rest) |
| 2 | `GET`/`PUT /api/profile`; onboarding reads it, guest default | Done 2026-12-28: profile persisted in `<data>/profile.json`, verified by API roundtrip in the desktop smoke test |
| 3 | `shotcoach-desktop` Tauri shell in dev mode | Done on Windows 2026-12-28: debug and release binaries launch, bind `127.0.0.1:0`, serve home/health/profile/jobs. Upload/clips inside the window not yet exercised manually on macOS/Linux |
| 4 | Per-platform bundles (resources, icons, signing) | Partial: Windows MSI (117 MiB) and NSIS (42 MiB) built via `npm exec --package=@tauri-apps/cli@2 -- tauri build` with `dist/`, `runtime/`, `models/` as resources and generated icons. `cargo install tauri-cli` does not compile with the current toolchain (upstream). macOS/Linux clean-machine launches and code signing pending |
| 5 | Hardening only if distributing: local token, update story | Threat model updated in this file before any code |

UI phases close with the antislop Delivery Gate: a full PASS/FAIL report with
a recorded click-through of every control on home (onboarding submit, guest
continue, config reopen, library links, empty/loading/error states), not a
claim that it was clicked.

## Explicit non-goals

- No rewrite of the Leptos apps, no React, no CSS framework.
- No database, ORM or sync layer before the trigger above is met.
- No auth provider, user accounts or cloud storage in these phases.
- No SPA router, no Tauri command API duplicating HTTP.
- No new brand direction: tokens come from the shipped match app.
