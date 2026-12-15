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
- **T4** S1 · Tests, README note and typecheck/build verification · route: inline · status: done · commit: -

## Log

- **L1** (2026-12-15) User request verbatim: "Planifica e implementa en la web app un sistema que haga esto que me has descrito. que el usuario coloque la camara, inicie la sesion y en tiempo real que vaya diciendole: tiros metidos/tiros tirados."
- **L2** Design: classical detector (`BallDetector`: background subtraction + orange gate + tiny-blob filters) → `BallTracker` (constant-velocity gating, ends track on gap) → `analyseTrack` (quadratic free-fall fit + rim-ellipse geometry: descending pass inside rim ellipse with below-rim confirmation = made; near-rim but not through = miss). Rim calibration = ellipse bbox of the orange rim component (normalized frame coords) captured during setup. Route inline throughout (single coherent feature, no Writer trigger condition).
