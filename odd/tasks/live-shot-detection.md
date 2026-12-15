# live-shot-detection

Objective: add on-device automatic make/miss detection to the ShotCoach web app, calibrated at camera setup and reported live during recording.
Branch: `feat/live-shot-detection` · Delivery strategy: ask-on-risk · Test runner: `npm test` (Vitest)

## Specs

- **S1**: "Planifica e implementa en la web app un sistema que haga esto que me has descrito. que el usuario coloque la camara, inicie la sesion y en tiempo real que vaya diciendole: tiros metidos/tiros tirados."
  - Scope: reuse the existing placement/setup screen; calibrate the rim ellipse there and carry it into recording. During recording, detect ball flights on-device from the camera stream, classify each as made/missed with rim-plane geometry, update the live shot/make counts automatically and announce each result on screen.
  - Assumptions (marked): UI copy stays in Catalan per the existing app convention; the detector is a classical motion + orange-colour blob detector in v0 because no trained on-device ball model ships in the repo (swap-in point is isolated); manual Encistellat/Fallat buttons stay as fallback and correction; a session without rim calibration runs manual-only.

## Tasks

- **T1** S1 · Calibrate rim ellipse from setup hoop detection and pass it from setup to recording · route: inline · status: done · commit: bfc8f23
- **T2** S1 · On-device ball detector, tracker and ballistic shot classifier (geometry) with unit tests · route: inline · status: done · commit: fa78553
- **T3** S1 · Live detection hook wired into RecordingSession with real-time made/missed feedback and counts · route: inline · status: done · commit: e351043
- **T4** S1 · Tests, README note and typecheck/build verification · route: inline · status: done · commit: 4b1544c

## Log

- **L1** (2026-12-15) User request verbatim: "Planifica e implementa en la web app un sistema que haga esto que me has descrito. que el usuario coloque la camara, inicie la sesion y en tiempo real que vaya diciendole: tiros metidos/tiros tirados."
- **L2** Design: classical detector (`BallDetector`: background subtraction + orange gate + tiny-blob filters) → `BallTracker` (constant-velocity gating, ends track on gap) → `analyseTrack` (quadratic free-fall fit + rim-ellipse geometry: descending pass inside rim ellipse with below-rim confirmation = made; near-rim but not through = miss). Rim calibration = ellipse bbox of the orange rim component (normalized frame coords) captured during setup. Route inline throughout (single coherent feature, no Writer trigger condition).
- **L3** T1 done (`bfc8f23`): `detectHoop` attaches the normalised rim ellipse; `HoopTracker` smooths it; setup samples the hoop at 640 px and passes the rim through `App` to `RecordingSession`. Tests + typecheck green.
- **L4** T2 done (`fa78553`): `ballDetection.ts` (motion-vs-background + warm-orange gate + blob size/aspect/fill filters), `shotDetection.ts` (constant-velocity tracker with widened first-step gate, quadratic free-fall fit, rim-ellipse make/miss with below-rim confirmation), 16 unit tests including the synthetic detector→tracker→classifier pipeline. `npm test` 51 passed; typecheck green.
- **L5** T3 done (`e351043`): `liveShotAnalysis.ts` (pipeline + 1200 ms cooldown), `useLiveShotDetection` hook (rAF-throttled ~25 Hz sampling of the preview video into a 256 px canvas, skipped while the video is not ready), `RecordingSession` shows the `Tir detectat: encistellat!` / `Tir detectat: fallat!` notice (`role="status"`) and increments the existing tally/events; manual buttons and Undo unchanged; Catalan header text switches on calibration. `liveShotAnalysis` tests 3 passed; total 54 passed; typecheck + Vite build green.
- **L6** T4 done (`4b1544c`): README updated with the automatic detection flow, limits and swap-in point; final checks `npm test` (6 files, 54 tests), `npm run typecheck`, `npm run build` all green. RDD assessment per work-unit commit (untracked `.atl/` excluded): `dcd3593`, `bfc8f23`, `fa78553`, `e351043` → medium / `under_budget`, `4b1544c` → passive; range `ef478ac..HEAD` → medium / `under_budget`, `review_due=false`, so no native review was started.
