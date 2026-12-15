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

## Status

Early development. This is a clean-room implementation built from published
research and permissively licensed components only; no code is copied from
unlicensed repositories (the GitHub `shot-tracker` project informed the
architecture and metric set, but has no licence, so its code is not reused).

## Working footage

Best results come from a fixed side view close to the shooter: phone on a
tripod, landscape, shooter and full arc in frame, 60 fps when available.
Whole-court wide shots make the ball small and detection unreliable.
