"""Synthetic elevated half-court match clip with known ground truth.

Used by the match pipeline and server tests, and by the browser end-to-end
check. The camera is a pinhole looking from behind the half-court towards the
hoop; the ball follows physical 3D parabolas (release -> rim / miss target).
"""

from __future__ import annotations

import math

import cv2
import numpy as np

WIDTH, HEIGHT, FPS = 960, 540, 25
HOOP = (0.0, 3.05, 1.575)
RIM_R = 0.225
PAINT_HALF = 2.45
PAINT_LEN = 5.8
THREE_R = 6.75
CORNER_X = 6.6
CORNER_Z = HOOP[2] + math.sqrt(THREE_R * THREE_R - CORNER_X * CORNER_X)
G = 9.81

CAM_POS = np.array([0.0, 9.0, 17.0])
CAM_TARGET = np.array([0.0, 0.6, 4.6])
FOV_DEG = 50.0


def _basis():
    fwd = CAM_TARGET - CAM_POS
    fwd = fwd / np.linalg.norm(fwd)
    right = np.cross(fwd, np.array([0.0, 1.0, 0.0]))
    right = right / np.linalg.norm(right)
    up = np.cross(right, fwd)
    return fwd, right, up


FWD, RIGHT, UP = _basis()
FOCAL = (HEIGHT / 2) / math.tan(math.radians(FOV_DEG) / 2)


def project(p):
    d = np.asarray(p, dtype=float) - CAM_POS
    cz = float(d @ FWD)
    if cz <= 0.15:
        return None
    cx = float(d @ RIGHT)
    cy = float(d @ UP)
    return (WIDTH / 2 + cx / cz * FOCAL, HEIGHT / 2 - cy / cz * FOCAL, cz)


def project_frac(p):
    q = project(p)
    if q is None:
        return None
    return (q[0] / WIDTH, q[1] / HEIGHT)


def _poly(img, pts3d, color, thickness=2, closed=False):
    pts = []
    for p in pts3d:
        q = project(p)
        if q is None:
            return
        pts.append((int(round(q[0])), int(round(q[1]))))
    if len(pts) < 2:
        return
    cv2.polylines(img, [np.array(pts, dtype=np.int32)], closed, color, thickness, cv2.LINE_AA)


def _fill(img, pts3d, color):
    pts = []
    for p in pts3d:
        q = project(p)
        if q is None:
            return
        pts.append((int(round(q[0])), int(round(q[1]))))
    if len(pts) >= 3:
        cv2.fillPoly(img, [np.array(pts, dtype=np.int32)], color, cv2.LINE_AA)


def _arc_points(cx, cz, r, a0, a1, y=0.01, n=48):
    out = []
    for i in range(n + 1):
        a = a0 + (a1 - a0) * i / n
        out.append((cx + math.sin(a) * r, y, cz + math.cos(a) * r))
    return out


def draw_court(img):
    img[:] = (52, 40, 30)  # dark arena background (BGR)
    floor = [(-7.5, 0, 0), (7.5, 0, 0), (7.5, 0, 14), (-7.5, 0, 14)]
    _fill(img, floor, (96, 74, 52))  # wood-ish, low saturation so HSV ignores it
    line = (225, 225, 225)
    _poly(img, floor, line, 3, closed=True)
    # paint
    paint = [(-PAINT_HALF, 0.01, 0), (PAINT_HALF, 0.01, 0), (PAINT_HALF, 0.01, PAINT_LEN), (-PAINT_HALF, 0.01, PAINT_LEN)]
    _fill(img, paint, (120, 86, 58))
    _poly(img, paint, line, 2, closed=True)
    # free-throw circle
    _poly(img, _arc_points(0, PAINT_LEN, 1.8, 0, 2 * math.pi), line, 2)
    # three-point line: corners + arc
    junction = math.atan2(CORNER_X, CORNER_Z - HOOP[2])
    _poly(img, [(-CORNER_X, 0.01, 0), (-CORNER_X, 0.01, CORNER_Z)], line, 2)
    _poly(img, [(CORNER_X, 0.01, 0), (CORNER_X, 0.01, CORNER_Z)], line, 2)
    _poly(img, _arc_points(HOOP[0], HOOP[2], THREE_R, -junction, junction), line, 2)
    # half-court line
    _poly(img, [(-7.5, 0.01, 14), (7.5, 0.01, 14)], line, 2)
    # hoop: pole, backboard, rim, net
    _poly(img, [(0, 0, 0.9), (0, 3.0, 0.9)], (170, 170, 175), 4)
    _poly(img, [(0, 3.0, 0.9), (0, 3.0, 1.2)], (170, 170, 175), 4)
    board = [(-0.9, 2.9, 1.2), (0.9, 2.9, 1.2), (0.9, 3.95, 1.2), (-0.9, 3.95, 1.2)]
    _fill(img, board, (210, 215, 220))
    _poly(img, board, (60, 60, 60), 2, closed=True)
    _poly(img, [(-0.3, 3.05, 1.2), (0.3, 3.05, 1.2), (0.3, 3.45, 1.2), (-0.3, 3.45, 1.2)], (200, 60, 40), 2, closed=True)
    rim = _arc_points(HOOP[0], HOOP[2], RIM_R, 0, 2 * math.pi, y=HOOP[1], n=32)
    _poly(img, rim, (40, 40, 220), 3)
    for i in range(10):
        a = 2 * math.pi * i / 10
        x = HOOP[0] + math.sin(a) * RIM_R
        z = HOOP[2] + math.cos(a) * RIM_R
        _poly(img, [(x, HOOP[1], z), (x * 0.55, HOOP[1] - 0.42, HOOP[2] + (z - HOOP[2]) * 0.55)], (200, 200, 200), 1)


def draw_ball(img, p):
    q = project(p)
    if q is None:
        return
    x, y, cz = q
    r = max(4.0, min(22.0, 0.12 * FOCAL / cz))
    cv2.circle(img, (int(round(x)), int(round(y))), int(round(r)), (0, 127, 255), -1, cv2.LINE_AA)
    cv2.circle(img, (int(round(x)), int(round(y))), int(round(r)), (0, 60, 160), 2, cv2.LINE_AA)


def _trajectory(release, direction, h0, h_apex, d_target, target_y=3.05, speed_factor=1.0):
    """3D points of a physical parabola, one per video frame (25 fps)."""
    rise = max(0.05, h_apex - h0)
    u = (math.sqrt(rise) + math.sqrt(max(1e-3, h_apex - target_y))) / d_target
    k = u * u
    b = 2.0 * math.sqrt(k * rise)
    vh = math.sqrt(G / (2.0 * k)) * speed_factor
    k = G / (2.0 * vh * vh)
    b = 2.0 * math.sqrt(k * rise)
    pts = []
    for i in range(int(4.0 * FPS)):
        t = i / FPS
        s = vh * t
        y = h0 + b * s - k * s * s
        if y < 0.12 and i > 2:
            pts.append((release[0] + direction[0] * s, 0.12, release[2] + direction[1] * s))
            break
        pts.append((release[0] + direction[0] * s, y, release[2] + direction[1] * s))
    return pts


def _shot_specs():
    """8 shots + 1 pass + 1 dribble. Ground truth for tests."""
    def rel(dist, theta_deg):
        th = math.radians(theta_deg)
        return (HOOP[0] + math.sin(th) * dist, HOOP[2] + math.cos(th) * dist)

    specs = []
    # 1. 3PT central make
    specs.append({"kind": "shot", "release": rel(7.0, 0), "h0": 2.1, "apex": 4.6, "outcome": "made", "zone": "three_c", "shotType": "3P", "missType": None})
    # 2. 3PT right wing miss long
    specs.append({"kind": "shot", "release": rel(7.2, 40), "h0": 2.05, "apex": 4.4, "outcome": "miss", "zone": "three_r", "shotType": "3P", "missType": "long", "miss": (0.38, 0.0)})
    # 3. paint make
    specs.append({"kind": "shot", "release": rel(1.8, -20), "h0": 2.2, "apex": 3.9, "outcome": "made", "zone": "paint_center", "shotType": "2P", "missType": None})
    # 4. mid-range miss short
    specs.append({"kind": "shot", "release": rel(4.8, 15), "h0": 2.0, "apex": 4.2, "outcome": "miss", "zone": "mid_center", "shotType": "2P", "missType": "short", "miss": (-0.32, 0.0)})
    # 5. corner 3 left make
    specs.append({"kind": "shot", "release": (-6.9, 2.2), "h0": 2.1, "apex": 4.5, "outcome": "made", "zone": "corner_l", "shotType": "3P", "missType": None})
    # 6. left wing 2P miss to the side
    specs.append({"kind": "shot", "release": rel(4.5, -40), "h0": 2.1, "apex": 4.3, "outcome": "miss", "zone": "wing_l_mid", "shotType": "2P", "missType": "right", "miss": (0.0, 0.34)})
    # 7. 3PT central airball
    specs.append({"kind": "shot", "release": rel(7.1, -10), "h0": 2.0, "apex": 4.0, "outcome": "miss", "zone": "three_c", "shotType": "3P", "missType": "airball", "airball": True})
    # 8. paint make
    specs.append({"kind": "shot", "release": rel(2.2, 30), "h0": 2.15, "apex": 3.8, "outcome": "made", "zone": "paint_center", "shotType": "2P", "missType": None})
    return specs


def make_match_clip(path, with_noise: bool = False):
    """Render the synthetic clip and return ground truth (calibration + shots)."""
    writer = cv2.VideoWriter(str(path), cv2.VideoWriter_fourcc(*"mp4v"), FPS, (WIDTH, HEIGHT))
    assert writer.isOpened()
    base = np.zeros((HEIGHT, WIDTH, 3), dtype=np.uint8)
    draw_court(base)

    def blank():
        return base.copy()

    def hold(n):
        for _ in range(n):
            writer.write(blank())

    def fly(points, step=1):
        for i in range(0, len(points), step):
            img = blank()
            draw_ball(img, points[i])
            writer.write(img)

    truth_shots = []
    frame_cursor = 0
    hold(20)
    frame_cursor += 20
    for spec in _shot_specs():
        rel = spec["release"]
        h0 = spec["h0"]
        apex = spec["apex"]
        rim_xy = (HOOP[0], HOOP[2])
        dx = rim_xy[0] - rel[0]
        dz = rim_xy[1] - rel[1]
        dist = math.hypot(dx, dz)
        ux, uz = dx / dist, dz / dist
        if spec.get("airball"):
            direction = (ux, uz)
            pts = _trajectory((rel[0], 0, rel[1]), direction, h0, apex, dist, speed_factor=0.82)
            target = None
        elif spec["outcome"] == "made":
            direction = (ux, uz)
            pts = _trajectory((rel[0], 0, rel[1]), direction, h0, apex, dist)
            target = (HOOP[0], HOOP[2])
        else:
            along, side = spec["miss"]
            tx = HOOP[0] + ux * along + (-uz) * side
            tz = HOOP[2] + uz * along + ux * side
            ddx, ddz = tx - rel[0], tz - rel[1]
            dd = math.hypot(ddx, ddz)
            direction = (ddx / dd, ddz / dd)
            pts = _trajectory((rel[0], 0, rel[1]), direction, h0, apex, dd)
            target = (tx, tz)
        # flight: full arc until the floor (capped at 2.2 s)
        flight = pts[: int(2.2 * FPS)]
        truth_shots.append({
            "release": rel,
            "h0": h0,
            "apex": apex,
            "outcome": spec["outcome"],
            "zone": spec["zone"],
            "shotType": spec["shotType"],
            "missType": spec["missType"],
            "distanceM": round(dist, 2),
            "target": target,
            "startFrame": frame_cursor,
            "startSec": round(frame_cursor / FPS, 2),
        })
        fly(flight)
        frame_cursor += len(flight)
        hold(30)
        frame_cursor += 30

    # A pass (low arc, ends far from the rim) and a dribble: must be ignored.
    pass_pts = _trajectory((-3.0, 0, 6.0), (0.98, 0.2), 1.8, 2.6, 6.2, target_y=1.6)
    fly(pass_pts[:30])
    hold(15)
    for i in range(25):
        img = blank()
        y = 0.15 + abs(math.sin(i * 0.55)) * 0.7
        draw_ball(img, (2.0, y, 5.0))
        writer.write(img)
    hold(20)
    writer.release()

    paint = [
        project_frac((-PAINT_HALF, 0.0, 0.0)),
        project_frac((PAINT_HALF, 0.0, 0.0)),
        project_frac((-PAINT_HALF, 0.0, PAINT_LEN)),
        project_frac((PAINT_HALF, 0.0, PAINT_LEN)),
    ]
    rim_c = project_frac(HOOP)
    rim_edge = project_frac((HOOP[0] + RIM_R, HOOP[1], HOOP[2]))
    rim_radius_u = abs(rim_edge[0] - rim_c[0])
    return {
        "rim": {"u": rim_c[0], "v": rim_c[1], "radiusU": rim_radius_u},
        "paint": [[p[0], p[1]] for p in paint],
        "shots": truth_shots,
        "frames": frame_cursor + 15,
        "durationS": round((frame_cursor + 15) / FPS, 2),
    }


if __name__ == "__main__":
    import json
    import sys

    out = sys.argv[1] if len(sys.argv) > 1 else "data/synthetic-match.mp4"
    truth = make_match_clip(out)
    print(json.dumps(truth, indent=2))
