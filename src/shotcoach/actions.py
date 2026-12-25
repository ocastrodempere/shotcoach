"""Play / action detection from the ball track, player tracks and shots.

Everything here is heuristic and works in court coordinates (metres), so it
does not depend on the camera moving: the caller maps ball and player
positions through the per-frame homography first.

Detected actions (``type: "action"`` events):
  ataque            possession, classified as contraataque / ataque rápido / ataque posicional
  banda             sideline inbound (saque de banda)
  fondo             baseline inbound (saque de fondo), including after a made basket
  bloqueo_directo   pick and roll: stationary screen next to the ball handler
  bloqueo_indirecto off-ball screen
  defensa           on-ball defence: an opponent stays close to the ball handler
  corte             cut towards the hoop
  pase              pass between two players
  rebote            offensive / defensive rebound after a missed shot
  perdida           turnover (possession changes team without a shot)

The events are deliberately conservative: each one carries a ``confidence``
and the UI lets the coach filter them in the play-by-play.
"""

from __future__ import annotations

import math

import numpy as np

from shotcoach.match import (
    COURT_HALF_WIDTH,
    COURT_LENGTH,
    HOOP_X,
    HOOP_Z,
    _quarter_clock,
)

KIND_LABELS = {
    "ataque": "Ataque",
    "banda": "Saque de banda",
    "fondo": "Saque de fondo",
    "bloqueo_directo": "Bloqueo directo",
    "bloqueo_indirecto": "Bloqueo indirecto",
    "defensa": "Defensa",
    "corte": "Corte",
    "pase": "Pase",
    "rebote": "Rebote",
    "perdida": "Pérdida",
}

_ATTACK_Z = COURT_LENGTH  # half-court line in the calibrated half
_OUT_MARGIN = 0.25


def _other(side: str) -> str:
    return "away" if side == "home" else "home"


def _team_at(t: float, attacking: str, switch_half: bool, duration: float) -> str:
    if switch_half and duration > 0 and t >= duration / 2:
        return _other(attacking)
    return attacking


class _PersonTrack:
    __slots__ = ("id", "frames", "xs", "zs", "hues", "team", "last_frame")

    def __init__(self, tid: int, frame: int, x: float, z: float, hue: float | None):
        self.id = tid
        self.frames = [frame]
        self.xs = [x]
        self.zs = [z]
        self.hues = [hue] if hue is not None else []
        self.team: str | None = None
        self.last_frame = frame

    def add(self, frame: int, x: float, z: float, hue: float | None):
        self.frames.append(frame)
        self.xs.append(x)
        self.zs.append(z)
        if hue is not None:
            self.hues.append(hue)
        self.last_frame = frame

    def pos_at(self, frame: int, max_dt: int) -> tuple[float, float] | None:
        if not self.frames:
            return None
        # frames are appended in order; binary search would be overkill
        lo, hi = 0, len(self.frames) - 1
        if frame < self.frames[0] - max_dt or frame > self.frames[-1] + max_dt:
            return None
        while lo < hi:
            mid = (lo + hi) // 2
            if self.frames[mid] < frame:
                lo = mid + 1
            else:
                hi = mid
        i = lo
        if i > 0 and abs(self.frames[i - 1] - frame) < abs(self.frames[i] - frame):
            i -= 1
        if abs(self.frames[i] - frame) > max_dt:
            return None
        return (self.xs[i], self.zs[i])

    def speed_at(self, frame: int, fps: float, max_dt: int) -> float | None:
        a = self.pos_at(frame - max_dt, max_dt)
        b = self.pos_at(frame, max_dt)
        if a is None or b is None:
            return None
        dt = max_dt / fps
        if dt <= 0:
            return None
        return math.hypot(b[0] - a[0], b[1] - a[1]) / dt


def _track_persons(person_obs, fps: float, stride: int) -> list[_PersonTrack]:
    """Greedy nearest-neighbour tracking in court coordinates."""
    tracks: list[_PersonTrack] = []
    gate = max(1.2, 9.0 * stride / fps)
    max_gap = int(round(1.2 * fps / max(1, stride)))
    next_id = 1
    for frame, obs in person_obs:
        active = [t for t in tracks if frame - t.last_frame <= max_gap]
        used: set[int] = set()
        for ob in obs:
            x, z = ob["x"], ob["z"]
            best = None
            best_d = gate
            for t in active:
                if t.id in used:
                    continue
                p = t.pos_at(t.last_frame, max_gap)
                if p is None:
                    continue
                d = math.hypot(x - p[0], z - p[1])
                if d < best_d:
                    best_d = d
                    best = t
            if best is not None:
                best.add(frame, x, z, ob.get("hue"))
                used.add(best.id)
            else:
                t = _PersonTrack(next_id, frame, x, z, ob.get("hue"))
                next_id += 1
                tracks.append(t)
                used.add(t.id)
    return tracks


def _cluster_hues(tracks: list[_PersonTrack]) -> dict[int, int]:
    """Split track torso hues into two clusters (0/1). Returns track id -> cluster."""
    hues = []
    for t in tracks:
        if len(t.frames) >= 4 and t.hues:
            hues.append((t.id, float(np.median(t.hues))))
    if len(hues) < 2:
        return {}
    vals = np.array([h for _, h in hues], dtype=float)
    # circular k-means on the hue circle (OpenCV hue 0..179)
    ang = vals * (2 * math.pi / 180.0)
    c0, c1 = ang[0], ang[len(ang) // 2]
    for _ in range(12):
        d0 = np.abs(np.angle(np.exp(1j * (ang - c0))))
        d1 = np.abs(np.angle(np.exp(1j * (ang - c1))))
        m0 = d0 <= d1
        if m0.any():
            c0 = float(np.angle(np.mean(np.exp(1j * ang[m0]))))
        if (~m0).any():
            c1 = float(np.angle(np.mean(np.exp(1j * ang[~m0]))))
    d0 = np.abs(np.angle(np.exp(1j * (ang - c0))))
    d1 = np.abs(np.angle(np.exp(1j * (ang - c1))))
    out = {}
    for (tid, _), a in zip(hues, ang):
        out[tid] = 0 if abs(np.angle(np.exp(1j * (a - c0)))) <= abs(np.angle(np.exp(1j * (a - c1)))) else 1
    return out


def _assign_teams(
    tracks: list[_PersonTrack],
    clusters: dict[int, int],
    shots: list[dict],
    ball_court: list[tuple[int, float, float]],
    attacking: str,
    switch_half: bool,
    duration: float,
    fps: float,
    stride: int,
) -> None:
    """Map colour clusters to home/away using the detected shots as anchors."""
    max_dt = max(2, int(round(0.5 * fps / max(1, stride))))
    votes: dict[tuple[int, str], int] = {}
    for sh in shots:
        f = sh.get("releaseFrame")
        if f is None:
            continue
        team = sh.get("team")
        if team not in ("home", "away"):
            continue
        # nearest track to the ball at release
        best = None
        best_d = 2.5
        for t in tracks:
            p = t.pos_at(int(f), max_dt)
            if p is None:
                continue
            d = math.hypot(p[0] - sh.get("courtX", 0.0), p[1] - sh.get("courtZ", 0.0))
            if d < best_d:
                best_d = d
                best = t
        if best is None or best.id not in clusters:
            continue
        votes[(clusters[best.id], team)] = votes.get((clusters[best.id], team), 0) + 1
    cluster_team: dict[int, str] = {}
    for c in (0, 1):
        vh = votes.get((c, "home"), 0)
        va = votes.get((c, "away"), 0)
        if vh or va:
            cluster_team[c] = "home" if vh >= va else "away"
    if len(cluster_team) == 1:
        c = next(iter(cluster_team))
        cluster_team[1 - c] = _other(cluster_team[c])
    if not cluster_team:
        # no shots to anchor: the cluster with more time near the ball attacks
        near = {0: 0, 1: 0}
        for f, x, z in ball_court:
            for t in tracks:
                if t.id not in clusters:
                    continue
                p = t.pos_at(f, max_dt)
                if p is not None and math.hypot(p[0] - x, p[1] - z) < 1.8:
                    near[clusters[t.id]] += 1
        first = attacking if near[0] >= near[1] else _other(attacking)
        cluster_team = {0: first, 1: _other(first)}
    for t in tracks:
        c = clusters.get(t.id)
        t.team = cluster_team.get(c) if c is not None else None


def detect_actions(
    *,
    ball_track: list[tuple[int, float, float]],
    person_obs: list[tuple[int, list[dict]]],
    cam,
    shots: list[dict],
    fps: float,
    stride: int,
    q_seconds: float,
    quarters: int,
    attacking: str,
    switch_half: bool,
    duration: float,
) -> list[dict]:
    """Return action events (``type: "action"``) sorted by time."""
    if not ball_track:
        return []
    step = stride / fps
    max_dt = max(2, int(round(0.5 * fps / max(1, stride))))

    # Ball in court coordinates (held ball ~1.0 m above the floor).
    ball_court: list[tuple[int, float, float]] = []
    for f, rx, ry in ball_track:
        x, z = cam.court_at(rx, ry, 1.0)
        if not (math.isfinite(x) and math.isfinite(z)):
            continue
        if abs(x) > 14.0 or z < -6.0 or z > 22.0:
            continue
        ball_court.append((f, x, z))
    if len(ball_court) < 5:
        return []

    tracks = _track_persons(person_obs, fps, stride)
    clusters = _cluster_hues(tracks)
    _assign_teams(tracks, clusters, shots, ball_court, attacking, switch_half, duration, fps, stride)

    # Index tracks by frame for quick nearest-player queries.
    track_by_frame: dict[int, list[tuple[_PersonTrack, float, float]]] = {}
    for t in tracks:
        for f, x, z in zip(t.frames, t.xs, t.zs):
            track_by_frame.setdefault(f, []).append((t, x, z))

    def nearest_player(frame: int, x: float, z: float, radius: float = 2.2):
        best = None
        best_d = radius
        for t, px, pz in track_by_frame.get(frame, ()):
            d = math.hypot(px - x, pz - z)
            if d < best_d:
                best_d = d
                best = t
        return best

    # ── Ball owner per sample ────────────────────────────────────────────────
    owner: list[_PersonTrack | None] = []
    for f, x, z in ball_court:
        owner.append(nearest_player(f, x, z))
    # smooth owner over a short window (majority)
    win = max(1, int(round(0.25 * fps / max(1, stride))))
    smooth: list[_PersonTrack | None] = []
    for i in range(len(owner)):
        counts: dict[int, int] = {}
        ref: dict[int, _PersonTrack] = {}
        for j in range(max(0, i - win), min(len(owner), i + win + 1)):
            t = owner[j]
            if t is not None:
                counts[t.id] = counts.get(t.id, 0) + 1
                ref[t.id] = t
        if counts:
            best_id = max(counts, key=lambda k: counts[k])
            smooth.append(ref[best_id] if counts[best_id] >= 2 else owner[i])
        else:
            smooth.append(None)

    # ── Out of bounds (banda / fondo) ────────────────────────────────────────
    out_events: list[dict] = []
    out_run: list[tuple[int, float, float, str]] = []

    def flush_out():
        nonlocal out_run
        if len(out_run) >= 2:
            f0, x0, z0, side = out_run[0]
            f1 = out_run[-1][0]
            out_events.append({
                "frame": f0,
                "frameEnd": f1,
                "kind": "banda" if side == "banda" else "fondo",
                "x": x0,
                "z": z0,
            })
        out_run = []

    for (f, x, z) in ball_court:
        side = None
        if abs(x) > COURT_HALF_WIDTH + _OUT_MARGIN:
            side = "banda"
        elif z < -_OUT_MARGIN:
            side = "fondo"
        if side is not None:
            if out_run and out_run[-1][3] != side:
                flush_out()
            out_run.append((f, x, z, side))
        else:
            if out_run and f - out_run[-1][0] > max(3, int(round(0.6 * fps / max(1, stride)))):
                flush_out()
            elif out_run and len(out_run) >= 2:
                flush_out()

    # ── Possessions ──────────────────────────────────────────────────────────
    shot_frames = sorted(
        (int(sh.get("releaseFrame", 0)), sh) for sh in shots if sh.get("releaseFrame") is not None
    )
    shot_end_frames = sorted(
        (int(sh.get("endFrame", sh.get("releaseFrame", 0))), sh) for sh in shots if sh.get("releaseFrame") is not None
    )

    def shot_between(f0: int, f1: int) -> dict | None:
        for sf, sh in shot_frames:
            if f0 - max_dt <= sf <= f1 + max_dt:
                return sh
        return None

    def shot_ending_before(f: int, window: int) -> dict | None:
        best = None
        for ef, sh in shot_end_frames:
            if f - window <= ef <= f:
                best = sh
        return best

    # possession segments: list of (start_idx, end_idx, team, owner_track)
    segments: list[dict] = []
    cur: dict | None = None
    for i, (f, x, z) in enumerate(ball_court):
        t = smooth[i]
        team = t.team if t is not None else None
        if cur is None:
            if t is not None:
                cur = {"i0": i, "i1": i, "team": team, "track": t, "frames": [f]}
            continue
        same = (t is not None and t.id == cur["track"].id) or (team is not None and team == cur["team"] and t is None)
        gap = f - cur["frames"][-1]
        if same and gap <= max(4, int(round(0.8 * fps / max(1, stride)))):
            cur["i1"] = i
            cur["frames"].append(f)
            if team is not None:
                cur["team"] = team
            if t is not None:
                cur["track"] = t
        else:
            segments.append(cur)
            cur = {"i0": i, "i1": i, "team": team, "track": t, "frames": [f]} if t is not None else None
    if cur is not None:
        segments.append(cur)

    # Merge segments separated by a shot (same team keeps the ball) and drop tiny ones.
    merged: list[dict] = []
    for seg in segments:
        if seg["i1"] - seg["i0"] < 1:
            continue
        if merged:
            prev = merged[-1]
            gap_frames = ball_court[seg["i0"]][0] - ball_court[prev["i1"]][0]
            sh = shot_between(ball_court[prev["i1"]][0], ball_court[seg["i0"]][0])
            if sh is not None and prev["team"] == seg["team"] and gap_frames <= int(round(6.0 * fps / max(1, stride))):
                prev["i1"] = seg["i1"]
                prev["frames"].extend(seg["frames"])
                continue
        merged.append(seg)

    actions: list[dict] = []

    def add_action(frame: int, frame_end: int, kind: str, team: str, detail: str, confidence: float, **extra):
        t = max(0.0, frame / fps)
        t_end = max(t, frame_end / fps)
        q, clock = _quarter_clock(t, q_seconds, quarters)
        ev = {
            "id": "",
            "type": "action",
            "kind": kind,
            "t": round(t, 2),
            "tEnd": round(t_end, 2),
            "q": q,
            "clock": round(clock, 1),
            "team": team,
            "player": f"{team}-unassigned",
            "detail": detail,
            "confidence": round(max(0.0, min(1.0, confidence)), 2),
            "scoreAfter": {"home": 0, "away": 0},
        }
        ev.update(extra)
        actions.append(ev)

    # ── Possession / attack events ───────────────────────────────────────────
    for seg in merged:
        f0 = ball_court[seg["i0"]][0]
        f1 = ball_court[seg["i1"]][0]
        dur = (f1 - f0) / fps
        team = seg["team"] or _team_at(f0 / fps, attacking, switch_half, duration)
        x0, z0 = ball_court[seg["i0"]][1], ball_court[seg["i0"]][2]
        x1, z1 = ball_court[seg["i1"]][1], ball_court[seg["i1"]][2]
        sh = shot_between(f0, f1)
        out_after = None
        for oe in out_events:
            if f1 - max_dt <= oe["frame"] <= f1 + int(round(2.0 * fps / max(1, stride))):
                out_after = oe
        if sh is not None:
            outcome = "tiro"
            end_frame = int(sh.get("endFrame", f1))
        elif out_after is not None:
            outcome = "saque"
            end_frame = out_after["frame"]
        else:
            # possession change without a shot: turnover unless the segment is tiny
            outcome = "perdida" if dur >= 1.0 else "fin"
            end_frame = f1
        # classification
        if outcome == "tiro":
            if dur <= 8.0 and (z0 > _ATTACK_Z - 1.0 or abs(x0) > 4.0):
                detail = "Contraataque"
            elif dur <= 12.0:
                detail = "Ataque rápido"
            else:
                detail = "Ataque posicional"
        elif outcome == "saque":
            detail = "Ataque cortado por saque"
        elif outcome == "perdida":
            detail = "Posesión perdida"
        else:
            detail = "Posesión"
        conf = 0.55 + (0.2 if sh is not None else 0.0) + (0.1 if seg["track"].team else 0.0)
        add_action(f0, end_frame, "ataque", team, detail, conf, outcome=outcome, courtX=round(x0, 2), courtZ=round(z0, 2))

    # ── Inbounds (banda / fondo) ─────────────────────────────────────────────
    for oe in out_events:
        f0, f1 = oe["frame"], oe["frameEnd"]
        # team that gets the ball next
        next_team = None
        for seg in merged:
            if ball_court[seg["i0"]][0] >= f1 - max_dt:
                next_team = seg["team"]
                break
        if next_team is None:
            next_team = _team_at(f0 / fps, attacking, switch_half, duration)
        label = "Saque de banda" if oe["kind"] == "banda" else "Saque de fondo"
        add_action(f0, f1, oe["kind"], next_team, label, 0.6, courtX=round(oe["x"], 2), courtZ=round(oe["z"], 2))

    # Saque de fondo after a made basket: next possession starts near the baseline.
    for _sf, sh in shot_frames:
        if sh.get("outcome") != "made":
            continue
        ef = int(sh.get("endFrame", _sf))
        for seg in merged:
            f0 = ball_court[seg["i0"]][0]
            f1 = ball_court[seg["i1"]][0]
            if f1 < ef:
                continue
            if f0 > ef + int(round(7.0 * fps / max(1, stride))):
                break
            x0, z0 = ball_court[seg["i0"]][1], ball_court[seg["i0"]][2]
            if z0 < 2.5 and abs(x0) < 8.0:
                team = seg["team"] or _other(sh.get("team", attacking))
                add_action(max(f0, ef), f1, "fondo", team, "Saque de fondo tras canasta", 0.55, courtX=round(x0, 2), courtZ=round(z0, 2))
            break

    # ── Rebounds after missed shots ──────────────────────────────────────────
    for _sf, sh in shot_frames:
        if sh.get("outcome") != "miss":
            continue
        ef = int(sh.get("endFrame", _sf))
        for seg in merged:
            f0 = ball_court[seg["i0"]][0]
            f1 = ball_court[seg["i1"]][0]
            if f1 < ef:
                continue
            if f0 > ef + int(round(5.0 * fps / max(1, stride))):
                break
            reb_team = seg["team"]
            if reb_team is None:
                break
            off = reb_team == sh.get("team")
            add_action(max(f0, ef), f1, "rebote", reb_team, "Rebote ofensivo" if off else "Rebote defensivo", 0.5, courtX=round(ball_court[seg["i0"]][1], 2), courtZ=round(ball_court[seg["i0"]][2], 2))
            break

    # ── Turnovers ────────────────────────────────────────────────────────────
    for k in range(1, len(merged)):
        prev, seg = merged[k - 1], merged[k]
        f_prev_end = ball_court[prev["i1"]][0]
        f_start = ball_court[seg["i0"]][0]
        if f_start - f_prev_end > int(round(3.0 * fps / max(1, stride))):
            continue
        if shot_between(f_prev_end, f_start) is not None:
            continue
        # a possession change right after a shot is a rebound or an inbound, not a turnover
        if shot_ending_before(f_prev_end, int(round(2.5 * fps / max(1, stride)))) is not None:
            continue
        if any(f_prev_end - max_dt <= oe["frame"] <= f_start + max_dt for oe in out_events):
            continue
        if prev["team"] and seg["team"] and prev["team"] != seg["team"]:
            add_action(f_prev_end, f_start, "perdida", prev["team"], "Pérdida de balón", 0.45, courtX=round(ball_court[prev["i1"]][1], 2), courtZ=round(ball_court[prev["i1"]][2], 2))

    # ── Screens (bloqueo directo / indirecto) and cuts ───────────────────────
    screen_win = max(2, int(round(0.4 * fps / max(1, stride))))
    for seg in merged:
        i0, i1 = seg["i0"], seg["i1"]
        if i1 - i0 < 3:
            continue
        handler = seg["track"]
        team = seg["team"]
        if team is None:
            continue
        direct_done = False
        indirect_done = False
        cut_done = False
        for i in range(i0, i1 + 1):
            f, bx, bz = ball_court[i]
            hx, hz = handler.pos_at(f, max_dt) or (bx, bz)
            hspeed = handler.speed_at(f, fps, screen_win) or 0.0
            # teammates near the handler
            for t, px, pz in track_by_frame.get(f, ()):
                if t.id == handler.id or t.team != team:
                    continue
                d = math.hypot(px - hx, pz - hz)
                if d > 1.8:
                    continue
                sp = t.speed_at(f, fps, screen_win)
                if sp is None:
                    continue
                if not direct_done and sp < 1.0 and hspeed > 1.2 and d < 1.5:
                    # the handler must then move towards the hoop past the screen
                    later = handler.pos_at(f + int(round(1.2 * fps / max(1, stride))), max_dt)
                    if later is not None and later[1] < hz - 0.4:
                        add_action(f, f + int(round(1.0 * fps / max(1, stride))), "bloqueo_directo", team, "Bloqueo directo (pantalla al balón)", 0.5, courtX=round(px, 2), courtZ=round(pz, 2))
                        direct_done = True
                        break
                if not indirect_done and not direct_done and sp < 0.8 and d > 1.5:
                    # stationary player next to a moving teammate (not the handler)
                    for t2, qx, qz in track_by_frame.get(f, ()):
                        if t2.id in (handler.id, t.id) or t2.team != team:
                            continue
                        d2 = math.hypot(qx - px, qz - pz)
                        if d2 < 1.5:
                            sp2 = t2.speed_at(f, fps, screen_win) or 0.0
                            if sp2 > 1.5:
                                add_action(f, f + int(round(1.0 * fps / max(1, stride))), "bloqueo_indirecto", team, "Bloqueo indirecto (pantalla sin balón)", 0.4, courtX=round(px, 2), courtZ=round(pz, 2))
                                indirect_done = True
                                break
                    if indirect_done:
                        break
            if not cut_done and team == _team_at(f / fps, attacking, switch_half, duration):
                for t, px, pz in track_by_frame.get(f, ()):
                    if t.id == handler.id or t.team != team:
                        continue
                    sp = t.speed_at(f, fps, screen_win)
                    if sp is None or sp < 4.5:
                        continue
                    later = t.pos_at(f + int(round(0.6 * fps / max(1, stride))), max_dt)
                    if later is not None and later[1] < pz - 1.0 and pz < 10.0:
                        add_action(f, f + int(round(0.8 * fps / max(1, stride))), "corte", team, "Corte hacia el aro", 0.4, courtX=round(px, 2), courtZ=round(pz, 2))
                        cut_done = True
                        break

    # ── On-ball defence: an opponent stays close to the ball handler ─────────
    defend_win = max(2, int(round(0.5 * fps / max(1, stride))))
    for seg in merged:
        i0, i1 = seg["i0"], seg["i1"]
        if i1 - i0 < 3:
            continue
        handler = seg["track"]
        team = seg["team"]
        if team is None:
            continue
        run_start = None
        run_def = None
        run_pos = None
        done = False
        for i in range(i0, i1 + 1):
            f, bx, bz = ball_court[i]
            hx, hz = handler.pos_at(f, max_dt) or (bx, bz)
            best = None
            best_d = 1.8
            for t, px, pz in track_by_frame.get(f, ()):
                if t.id == handler.id or t.team is None or t.team == team:
                    continue
                d = math.hypot(px - hx, pz - hz)
                if d < best_d:
                    best_d = d
                    best = (t, px, pz)
            if best is None:
                run_start = None
                run_def = None
                continue
            if run_start is None:
                run_start = f
                run_def = best[0]
                run_pos = (best[1], best[2])
            elif f - run_start >= defend_win * max(1, stride) and not done:
                add_action(run_start, f, "defensa", team, "Defensa al balón", 0.45, courtX=round(run_pos[0], 2), courtZ=round(run_pos[1], 2))
                done = True
                break

    # ── Passes: fast ball movement between two different owners ──────────────
    pass_gap = max(2, int(round(0.6 * fps / max(1, stride))))
    for k in range(1, len(ball_court)):
        f, x, z = ball_court[k]
        pf, px, pz = ball_court[k - 1]
        dt = (f - pf) / fps
        if dt <= 0:
            continue
        speed = math.hypot(x - px, z - pz) / dt
        if speed < 7.0:
            continue
        a = smooth[k - 1]
        b = smooth[k]
        if a is None or b is None or a.id == b.id:
            continue
        if shot_between(pf - max_dt, f + max_dt) is not None:
            continue
        if any(pf - max_dt <= oe["frame"] <= f + max_dt for oe in out_events):
            continue
        team = a.team or _team_at(pf / fps, attacking, switch_half, duration)
        add_action(pf, f, "pase", team, "Pase", 0.4, courtX=round(px, 2), courtZ=round(pz, 2))

    actions.sort(key=lambda e: (e["t"], e["kind"]))
    return actions
