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

## Demo: record a session, upload it, review makes and misses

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
- The setup screen renders as a full-viewport camera view (preview filling the screen, guide and compact status overlaid, app header hidden) and requests browser fullscreen on entry. It samples the live preview ~10x/s and unlocks `Començar` only when the camera has stayed steady for 2 s and a hoop candidate has been tracked in the `Arc i cèrcol` zone. The full checklist and camera restart live behind the help button. The hoop check is a colour/shape heuristic (v0), not a measurement; `Continuar igual` is always offered as a manual override so a false negative never blocks a session.
- The pavilion camera option is shown as **Próximamente** (coming soon, centre court only) and is not active in v0.
- Automatic shot detection runs during recording when the setup screen confirmed the hoop. Setup calibrates the rim ellipse; recording samples the preview at ~25 Hz on a 256 px canvas and runs an on-device pipeline (motion + warm-orange blob detector → constant-velocity tracker → free-fall parabola checked against the rim ellipse). Each finished flight adds a `made` or `miss` event, updates the live tally and shows `Tir detectat: encistellat!` or `Tir detectat: fallat!`. It only reads the preview, so the `MediaRecorder` recording is unaffected. Manual `Encistellat` / `Fallat` / `Desfer l'últim` stay for fallback and correction; `Continuar igual` without a detected hoop runs the session manual-only. v0 limits: the camera must stay fixed, the rim must be visible enough to calibrate, and reflections, occlusion or a floor close to ball orange can cause misses or false events; `BallDetector` is the isolated swap-in point for a trained single-class ball model.
- Browsers only allow camera access from secure contexts such as `localhost`. Testing from a phone over the LAN IP address over plain HTTP will be blocked until a local HTTPS setup is added.

Checks: `npm test`, `npm run typecheck`, `npm run build`.

## Status

Early development. This is a clean-room implementation built from published
research and permissively licensed components only; no code is copied from
unlicensed repositories (the GitHub `shot-tracker` project informed the
architecture and metric set, but has no licence, so its code is not reused).

## Working footage

Best results come from a fixed side view close to the shooter: phone on a
tripod, landscape, shooter and full arc in frame, 60 fps when available.
Whole-court wide shots make the ball small and detection unreliable.
