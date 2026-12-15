# ShotCoach

Shooting-technique measurement for basketball coaches: shot mechanics, trajectory arc, and per-shot review from a single camera.

## What it will do

- Measure the shot arc (parabola) and entry angle from tracked ball flight
- Detect the shooter and quantify mechanics at release (elbow, knee, torso angles)
- Draw the arc live over the video and let coaches review every shot
- Browse shots one by one, with makes/misses and session percentages
- Export shooting sessions and build shot maps per player

Competitive features for coaches — shared challenges and leaderboards across sessions — are planned for a later stage.

## Local web app (v0)

React + Vite + TypeScript app for recording a shooting session from the device camera.

```bash
npm install
npm run dev
```

Open the local URL printed by Vite (default `http://localhost:5173`) and allow camera access. Flow: choose the device camera → follow the on-screen placement guide → record while tapping `Metido` / `Fallado` → download the video and the session JSON (shot events with timestamps) on the same device. Entering camera setup requests fullscreen with landscape orientation lock where the browser supports it (Android Chrome); outside that support the setup screen keeps its portrait warning as a fallback.

Notes:

- The pavilion camera option is shown as **Próximamente** (coming soon, centre court only) and is not active in v0.
- Shot counting is manual in this version; automatic detection will reuse the timestamped events once the video-processing pipeline is ready.
- Browsers only allow camera access from secure contexts such as `localhost`. Testing from a phone over the LAN IP address over plain HTTP will be blocked until a local HTTPS setup is added.

Checks: `npm test`, `npm run typecheck`, `npm run build`.

## Status

Early development. This is a clean-room implementation built from published research and permissively licensed components only; no code is copied from unlicensed repositories.

## Working footage

Best results come from a fixed side view: phone on a tripod, landscape, shooter and full arc in frame, 60 fps when available.
