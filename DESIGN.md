# ShotCoach design direction

This file is the design direction for every ShotCoach screen. Antislop is
the filter applied on top of it (rules R-01 to R-40); this file owns identity.
Token values live in `web/tokens.css` and were extracted verbatim from the
shipped match app. Do not invent new values here without updating that file
and the contrast evidence below in the same change.

## Design Read

Desktop work tool for coaches reviewing their own analyses, in the existing
paper and ink visual language of the match app.
Dial: ENERGY 1 / RHYTHM 2 / MOTION 1.

- ENERGY 1: a tool people open to work, not a landing page. No hero, no
  marketing sections, no decorative motion.
- RHYTHM 2: consistent page structure with variation only where content
  differs (library list vs video review vs shot map).
- MOTION 1: hover and focus states only. The one running animation in the
  product (the processing pulse in the match app) signals live progress.

## Palette (from `web/tokens.css`)

Light theme, the default since Phase 0:

| Token | Value | Use |
| --- | --- | --- |
| `--paper` | `#f1eee5` | Page background |
| `--paper-2` | `#e6e2d5` | Sunken surfaces, secondary panels |
| `--surface` | `#fbfaf6` | Cards and modal sheets |
| `--ink` | `#14191f` | Primary text |
| `--ink-2` | `#3b444e` | Secondary text |
| `--ink-3` | `#5c6672` | Muted text and metadata |
| `--rule`, `--rule-2` | `#cfc9b9`, `#a9a28f` | Borders, dividers |
| `--brand` | `#0054a6` | Primary actions, links, focus |
| `--brand-ink` | `#00427f` | Brand text on paper |
| `--brand-soft` | `#dbe7f4` | Selected or tinted states |
| `--made` | `#1b7a44` | Made baskets only |
| `--miss` | `#b3261e` | Missed baskets only |
| `--gold` | `#8a5a00` | Warnings and processing state |
| `--arena` | `#0b1a2b` | Video and 3D court surfaces |

Dark theme (`:root[data-theme="dark"]`, used by the match app today):
paper `#0f141a`, surface `#141b23`, ink `#eef1f4`, ink-3 `#95a2b0`,
brand `#1f6fc4`, arena `#0a1624`. Same roles, values in `tokens.css`.

## Typography

- `--body`: Barlow (400, 500, 600, 700), system fallbacks. Reason: already
  the shipped text face of the match app, readable at data densities.
- `--display`: Barlow Condensed (600, 700, 800) for headings, scores and
  big numbers. Reason: condensed numerals suit scoreboards and stay legible
  where Barlow would wrap.

## Contrast evidence (measured 2026-12-28, WCAG AA)

| Pair | Ratio | Floor |
| --- | --- | --- |
| ink on paper | 15.23 | 4.5 |
| ink-3 on paper | 5.03 | 4.5 |
| ink-2 on surface | 9.47 | 4.5 |
| white on brand | 7.45 | 4.5 |
| made on paper | 4.62 | 4.5 |
| gold on paper | 5.11 | 4.5 |
| miss on paper | 5.63 | 4.5 |
| brand-ink on paper | 8.68 | 4.5 |
| ink on dark paper | 16.32 | 4.5 |
| ink-3 on dark paper | 7.11 | 4.5 |
| white on dark brand | 5.09 | 4.5 |

Any new text/background pairing must be measured the same way before it
ships (antislop R-25). "Global" decorative text at 12px still counts as
normal text.

## Component and layout rules

- Flat paper surfaces with rule borders. No shadows on cards (the token
  `--shadow` is `none` by design), no glow, no glass, no gradients except
  the subtle surface-to-surface gradient on home action cards, which exists
  to separate the two entry actions from the library below them.
- Small radii (3 to 6px) from the shipped apps. Pills are reserved for
  status labels that encode a real state (done, processing, queued), which
  is their functional job on the home library.
- One accent per screen: brand blue for the primary action. Made green and
  miss red appear only where the data is a made or missed basket.
- Cards are for discrete items (one analysis, one shot). Page sections are
  not cards inside cards.
- Every control ships with its states: empty, loading and error for data
  views (R-27); hover, active, disabled and a visible focus ring for
  interactive elements (R-32, R-39); 44px minimum tap targets on coarse
  pointers (R-03).
- Links go only to routes that exist (`/`, `/match?job=<id>`). Unbuilt
  features are labelled in text, never dressed as working controls
  (R-24, R-26, R-38).
- UI copy in Spanish (match, home), plain sentences,
  no em dashes, no marketing buzzwords, CTAs named by their action
  ("Analizar un partido", not "Get Started").

## Reasons on record (R-31)

- Paper background over white: the match app shipped on paper; warmth
  separates screens from browser chrome white and carries the brand.
- Brand blue reserved for actions: in the match app blue already means
  "act" (primary buttons, focus, home team), so home reusing it costs the
  user no relearning.
- Arena navy only behind video and 3D: dark surfaces belong to the court
  view, they are content, not page decoration.
- Barlow Condensed for scores: tabular, narrow digits keep scoreboards and
  shot counts on one line at small widths.
- No theme toggle on home yet: the token dark variant exists and is used by
  the match app; home follows the system chosen there later rather than
  growing a second, divergent toggle now.

## Changing this direction

A change here is a product decision, not a restyle drive-by. Update
`tokens.css`, this file and the contrast table together, then re-run the
Delivery Gate click-through on every affected page.
