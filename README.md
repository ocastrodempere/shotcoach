# ShotCoach

Shooting-technique measurement for basketball coaches: shot mechanics, trajectory arc, and per-shot review from a single camera.

## Product goal

A player arrives at the gym, taps their phone on an NFC tag, and the ShotCoach
web app opens with their session ready to start. Starting the session starts
the venue camera recording; the local computer processes each shot as it
happens. On their phone the player can follow their progression live, see
their shot map, review the clip of every shot, and export clips and metrics
to their device.

Later analytics, to be defined: streak detection, hot/cold stretches, and
shooting-mechanics trends over time.

## What it will do

- Measure the shot arc (parabola) and entry angle from tracked ball flight
- Detect the shooter and quantify mechanics at release (elbow, knee, torso angles)
- Draw the arc over the video and let coaches review every shot
- Browse shots one by one, separated into makes and misses, with percentages
- Export shooting sessions and build shot maps per player

Competitive features for coaches — shared challenges and leaderboards across sessions — are planned for a later stage.

## Análisis de partido: motor Rust (migración en curso)

El servidor y el pipeline de partido están migrados a Rust en `rust/` (crate `shotcoach`), sin Python ni OpenCV:

- **Entrada de vídeo**: `ffprobe`/`ffmpeg` (metadatos, muestreo por `stride`, escalado, extracción de fotogramas y clips WebM VP8).
- **Detección**: balón por modelo ONNX (BallNet PTZ propio, D-FINE, YOLOv8n) a través de ONNX Runtime (`ort`, carga dinámica) o por color HSV en Rust puro; personas y aros con D-FINE en cámara fija **y** móvil. El detector automático elige el primer modelo disponible.
- **Cámara móvil (PTZ)**: seguimiento del encuadre por homografía con características FAST + BRIEF rotado, emparejamiento Hamming y RANSAC (sustituye a SIFT de OpenCV).
- **Tiros**: segmentación de vuelos, reconstrucción 3D por Levenberg–Marquardt, anotado/fallado, tipo de fallo, zona, parábola y xFG.
- **Acciones**: ataques (una posesión por equipo, agrupando pases), defensa al balón (atribuida al equipo que defiende), bloqueos directos e indirectos, saques de banda y de fondo, cortes, pases, rebotes y pérdidas. Funcionan con cámara fija o móvil cuando hay detector de personas, y siguen dando posesiones, saques, rebotes y pérdidas con solo el balón. Los equipos se separan por color de camiseta y, si no se distingue (blanco/negro), por anclas de tiro y proximidad.
- **Servidor**: subida multiparte en streaming, estado del trabajo con progreso parcial, `match.json`, vídeo con `Range`, fotograma de calibración, clips y export ZIP; sirve la interfaz compilada en `dist/`.

```sh
npm run build                                              # interfaz -> dist/
npm run server:rust                                        # http://localhost:8000/match (HOST, PORT, SHOTCOACH_DATA, SHOTCOACH_DIST)
cargo test --manifest-path rust/Cargo.toml                 # tests unitarios + e2e sintético + servidor
cargo run --release --manifest-path rust/Cargo.toml -- analyze partido.mp4 salida config.json
```

Para los modelos ONNX, `ort` carga `libonnxruntime` en tiempo de ejecución: define `ORT_DYLIB_PATH` (o `SHOTCOACH_ORT_LIB`) si no está en las rutas habituales; sin modelos, el detector HSV sigue funcionando. Los modelos se leen de las mismas rutas que antes (`data/models/ballnet-ptz.onnx`, `data/models/dfine-s-ball-fp16.onnx`, `data/models/yolov8n.onnx`).

El motor Python anterior (`src/shotcoach/`) se conserva como referencia y para la demo de sesión (`/session`); el servidor de partido es el binario Rust.

## Legacy Python demo: record a session, upload it, review makes and misses

Session mode: upload one whole shooting-session recording to the local demo
server. The computer scans it for ball flights, cuts one annotated clip per
shot (tracked trajectory plus fitted parabola), classifies each shot against
the configured rim position, and the result page lists makes and misses in
separate sections, each with its clip and metrics. Processing is
asynchronous, not real-time.

On the computer:

```sh
uv venv --python 3.12 .venv
uv pip install -p .venv -e ".[dev]"
SHOTCOACH_RIM="0.553,0.396;0.166,0.525" .venv/bin/shotcoach   # rim x,y fractions, optional
```

`SHOTCOACH_RIM` calibrates the hoops visible in the recording (one hoop as
`x,y`, or several separated by `;`). Without it, shots are listed as
unclassified. The ball detector is a YOLOv8n ONNX model: place it at
`data/models/yolov8n.onnx` (or set `SHOTCOACH_MODEL`) to enable it, e.g.
`curl -L -o data/models/yolov8n.onnx https://huggingface.co/salim4n/yolov8n-detect-onnx/resolve/main/yolov8n-onnx-web/yolov8n.onnx`.
Without the file, a colour-based HSV detector is used — not reliable on
wooden courts, where floor and ball share hue.

For access from anywhere (phone on mobile data or any Wi-Fi), install
Tailscale on the computer and on the phone under the same account, then:

```sh
tailscale serve --bg 8000
```

Tailscale prints a private `https://<machine>.<tailnet>.ts.net` URL. Open it
on the phone, record a session with the normal camera app, and upload the
file. Processing runs on the computer; the result page refreshes itself.

Never expose this demo directly to the public internet (no port forwarding):
it has no authentication. Tailscale Serve keeps it inside your tailnet.

```sh
.venv/bin/pytest   # synthetic tests: pipeline, session split make/miss, server page
```

Known limitations of the demo: shots are detected from ball flight only (no
pose/mechanics yet), make/miss needs rim fractions for the specific recording
setup, and long 4K sessions take minutes to scan because decoding dominates.

## Local web app (v0)

React + Vite + TypeScript app for recording a shooting session from the device camera.

```bash
npm install
npm run dev
```

Open the local URL printed by Vite (default `http://localhost:5173`) and allow camera access. Flow: choose the device camera → follow the on-screen placement guide until the camera is steady and the hoop is detected → record while the app counts `Encistellat` / `Fallat` shots automatically (manual buttons stay available as fallback/correction) → download the video and the session JSON (shot events with timestamps) on the same device. Entering camera setup requests fullscreen with landscape orientation lock where the browser supports it (Android Chrome); outside that support the setup screen keeps its portrait warning as a fallback.

Notes:

- The app ships a web app manifest, icons and a minimal service worker: on iPhone use Safari → Share → Add to Home Screen to launch it standalone without Safari's top bar; on desktop Chrome/Edge install it from the browser menu. It is not offline-capable yet; the server must stay reachable.
- The setup screen renders as a full-viewport camera view (preview filling the screen, guide and compact status overlaid, app header hidden) and requests browser fullscreen on entry. It samples the live preview ~10x/s and unlocks `Començar` only when the camera has stayed steady for 2 s and a hoop candidate has been tracked in the `Arc i cèrcol` zone. The full checklist and camera restart live behind the help button. The automatic hoop check is a colour/shape heuristic, so it can miss small or washed-out rims on real footage; `Ajustar aro` lets the user tap the rim centre and then the rim edge on the preview to calibrate the rim ellipse manually (16:9 side-view proportions), and `Continuar igual` is always offered as a manual override so a false negative never blocks a session.
- The pavilion camera option is shown as **Próximamente** (coming soon, centre court only) and is not active in v0.
- Automatic shot detection runs during recording when the setup screen confirmed the hoop (automatically or manually with `Ajustar aro`). Setup calibrates the rim ellipse; recording samples the preview at ~30 Hz on a 640 px-wide canvas and runs an on-device pipeline tuned on phone footage: proportional warm-orange colour gate over connected components + per-component motion fraction against an adapting background (rejects brick walls, parquet and skin) and an area cap (rejects a close foreground person) → multi-track constant-velocity association with short gap expiry → rim-geometry classifier that scans local apexes above the rim, walks back to the release, follows the descent to the first sample below the rim and decides made (`|x − cx| ≤ 0.85·rx` at the rim row) or miss; a ball lost while descending at the rim counts as made when the track ends (lost in the net), and a 1.2 s refractory cooldown stops double counts. Each flight adds a `made` or `miss` event with its normalised release point, updates the live tally and shows `Tir detectat: encistellat!` or `Tir detectat: fallat!`. It only reads the preview, so the `MediaRecorder` recording is unaffected. Manual `Encistellat` / `Fallat` / `Desfer l'últim` stay for fallback and correction; `Continuar igual` without a rim runs the session manual-only. Limits: the camera must stay fixed, automatic hoop detection may need the manual `Ajustar aro` calibration on small rims, and severe occlusion or unusual lighting can cause misses or false events; `BallDetector` is the isolated swap-in point for a trained single-class ball model.
- Session modes (chosen on the start screen): **Lliure** (open-ended), **Intentos fixes** (ends after N shots), **Objectiu d'encerts** (ends after N makes), **Ratxa** (N consecutive makes; a miss resets), **Per temps** (ends when the timer runs out), **Fins a fallar** (ends at the first miss), **Contrarellotge** (N makes against the clock), **Objectiu de punts** (2 points inside the arc, 3 beyond it, estimated from the shot-map projection), **Circuit de zones** (made shots in N different zones) and **Duel A contra B** (turn-based, first to N makes). The chosen mode shows its progress in the recording HUD and finishes the session automatically when its goal ends; the summary states the verdict per mode. Personal records per mode are kept in the browser's local storage and shown on the start screen and in the summary. The live preview also paints the ball trajectory as a diffuse orange trail that stays and fades for 2 s after each classified shot (preview only — the downloaded video stays clean).
- Audio alerts are configured in camera setup (speaker button): an optional synthesised sound per shot (separate preset for makes and misses, with previews) and an optional spoken tally report every N shots (defaults: sound on with swish/thud, report every 50). All audio is generated on-device with WebAudio + the system voices, so it is free and needs no audio assets. During recording, **Aturar àudio** cancels any spoken report and silences alerts for the rest of the session.
- After the session, `Resum` shows an interactive **Mapa de tirs** on the CB Prat Lab half-court template (`/mitjaPistaNoLogo.webp`) with the club's 11 shooting zones, colour scale (< 50% red, 50–70% amber, > 70% green) and percentage + made/attempts per zone. Tapping or hovering a zone or shot dot shows its detail; shot dots can be dragged to correct their court position. For distances, the user selects a detected shot as the **reference** and its known distance (free throw 4.6 m, three-point line 6.75 m, half court 12.4 m or a custom value); the remaining shots are projected from the vector between the rim and that reference shot (inside the 6.75 m three-point line, points scale from rim to the drawn arc; longer shots extend from the arc toward the half-court line). Without a reference the rim size gives an orientative scale (all shots on the central axis). Manual button shots have no position and are excluded from the map (a note says how many). `Descarregar PNG` exports a 1448×1086 shot map with the zones, shot dots, percentages and totals. The projection assumes a fixed side/oblique camera; lateral placement is approximate, which is why the dots can be dragged.
- Browsers only allow camera access from secure contexts such as `localhost`. Testing from a phone over the LAN IP address over plain HTTP will be blocked until a local HTTPS setup is added.

Checks: `npm test`, `npm run typecheck`, `npm run build`, `npm run test:rust`.

### Reference phone video (IMG_1821.MOV)

The detection pipeline was tuned and validated on `data/videos/IMG_1821.MOV` (3840×2160 phone side view, 430 s): it finds **46 shots — 24 made, 22 missed (52%)** and ignores a person walking close to the camera (area cap). The regression test `src/lib/phoneFootage.test.ts` replays the candidates extracted from that video at 640×360 / 30 Hz through the TypeScript `LiveShotTracker` and asserts the 46 / 24 / 22 result. The annotated MP4 with the web-app HUD (`tirs / encistellats`, percentage, `Tir detectat: encistellat!` / `fallat!` notices) is rendered locally to `data/output/IMG_1821_overlay.mp4` (gitignored, like the source video), 1280×720 @ 30 fps H.264 + AAC.

## Status

Early development. The match analysis engine and server are migrating from Python to Rust (`rust/`, see `odd/tasks/rust-migration.md`); the legacy Python engine stays as reference. This is a clean-room implementation built from published
research and permissively licensed components only; no code is copied from
unlicensed repositories (the GitHub `shot-tracker` project informed the
architecture and metric set, but has no licence, so its code is not reused).
The shot map reuses the CB Prat Lab half-court template, zone geometry and
colour scale from the club's own repository.

## Working footage

Best results come from a fixed side view close to the shooter: phone on a
tripod, landscape, shooter and full arc in frame, 60 fps when available.
Whole-court wide shots make the ball small and detection unreliable.
