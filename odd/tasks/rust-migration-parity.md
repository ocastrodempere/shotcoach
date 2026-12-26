# Rust migration parity completion

Branch: `feat/rust-migration` (worktree `~/.capy/worktrees/jam_01MAQ9GH9SMTZHY4KRXNB2453K/shotcoach`) · Delivery: local work-unit commits on the feature branch, no push · Runner: `cargo test --workspace` + `cargo check --target wasm32-unknown-unknown -p shotcoach-web-match -p shotcoach-web-session`

## Specs

- S1 — `feat/rust-migration` must include every behavior of `origin/main` at `9763090`: BallNet PTZ detector option, on-ball defence (`defensa`), relaxed 3D fit / `max_gap = stride * 9`, `/` -> `/match` redirect and `/session`; audited against `src/shotcoach/*.py`, `src/match/*.ts(x)` and `src/*.ts(x)`.
- S2 — Match app renders the 3D court (`Court3D` in Partido, `Shot3DView` in shot detail and shot map) replacing the 2D parabola SVG: orbit/zoom/pan, camera presets per focus, detail modes (`Lateral`, `Aro`, `Tv`), parabola arc and shot markers — port of `src/match/court3d.tsx` (`logic/court3d.rs` + `app/court3d.rs`).
- S3 — Match app exports a full match report PDF: id `pdf`, title `Informe del partido`, format `PDF`, filename `<slug>-informe.pdf`, mime `application/pdf`, description `Informe listo para imprimir o compartir: marcador, parciales, comparativa de equipos, mejores jugadores, mapa de tiro a pista completa, zonas, perfil, box score, listado de tiros y notas.`, meta `<KB> KB, A4`. Sections in order: cover + scoreboard + dual KPI grid + `Parciales por cuarto` + `Claves del partido` + `Mejores jugadores`; `Comparativa de equipos` + `Por cuarto`; `Mapa de tiro` + `Porcentaje por zona` + `Perfil de tiro` + `Tipo de jugada`; `Box score`; `Listado completo de tiros` + `Notas`. Port of `src/match/pdf.ts::buildMatchReportPdf` with identical embedded Barlow fonts/logo and PDF byte structure (`%PDF-1.4`, xref table, `/FontFile2`, `/Subtype /Image`, `/SMask`).
- S4 — Match app exports a filtered actions PDF from Jugadas (`Acciones filtradas`): id `plays-pdf`, filename `<slug>-acciones.pdf`, format `PDF`, paginated play-by-play grouped by quarter with headings `<q>º cuarto` / `<q>º cuarto (cont.)` and footer `Página n / total`. Port of `src/match/pdf.ts::buildActionsPdf`.
- S5 — Export modal handles binary PDF items: no `Copiar` button; `Abrir en pestaña` link, summary line (`<filename> · PDF · <KB> KB · <desc>`), `iframe.pdf-preview`, `Descargar <filename>`; text items keep `Copiar` + `<pre>` preview. Datos tab shows the PDF card first with button `Vista previa`; Jugadas format selector offers `CSV`, `JSON`, `PDF` and defaults to `PDF`.
- S6 — README known limitations and CHANGELOG no longer say the 3D court or PDF report were not ported; they document both as part of the Rust migration.
- S7 — `cargo test --workspace` passes, including new unit tests mirroring `src/match/pdf.test.ts` (valid PDF structure, report section strings, actions PDF, pagination with `cont.` and `Página 2 /`).

## Tasks

- T1 — Audit branch against `origin/main@9763090`; finish 3D court WIP (`crates/shotcoach-web-match/src/{app,logic}/court3d.rs`, wiring) — inline; status: done (compiles, 7 logic tests pass).
- T2 — Generate embedded PDF assets (`crates/shotcoach-web-match/assets/pdf/*`, `src/logic/pdf_assets.rs`) from `src/match/pdfAssets.ts` — inline.
- T3 — Port `src/match/pdf.ts` to `crates/shotcoach-web-match/src/logic/pdf.rs` with tests — inline.
- T4 — Wire PDF exports into `state.rs`, `dom.rs`, `modals.rs`, `data.rs`, `plays.rs` — inline.
- T5 — Update README/CHANGELOG — inline.
- T6 — Run focused tests + full workspace suite + wasm check — inline.

## Log

- L1 (user, verbatim): "Revisa la rama de la migracion. Mira si esta 100% migrada y sino acaba la migracion completa!"
- Audit: branch `feat/rust-migration` (8fd85fa) already ports `9763090` (BallNet PTZ, `defensa`, `max_gap` x9, rms thresholds, `/match` redirect). README lists two unported items: 3D court view and PDF report export. WIP in worktree implements 3D court (`app/court3d.rs`, `logic/court3d.rs` untracked; `results.rs`/`map.rs`/`dom.rs`/`mod.rs` modified); builds and tests pass. PDF export absent (no `pdf` refs in crates); main has `src/match/pdf.ts` (2053 lines) + `src/match/pdfAssets.ts` (239 KB embedded subset fonts + logo).
