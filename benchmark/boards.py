"""Localize both backboards in 160x90 grayscale frames sampled at 4 Hz."""
import cv2
import numpy as np


def video(path):
    if path.is_dir():
        return np.memmap(path / 'boards.gray', mode='r', dtype=np.uint8).reshape(-1, 48, 160)
    return np.memmap(path, mode='r', dtype=np.uint8).reshape(-1, 90, 160)


def calibrate(reference):
    # Prat Program Feed calibration: two unobstructed boards and rim centers in crop pixels.
    boards = [(reference[540, 13:30, 34:63], 22), (reference[1688, 13:30, 104:133], 5)]
    return [(cv2.resize(image, (round(29*k), round(17*k)), interpolation=cv2.INTER_AREA),
             offset*k, 15*k, k, side) for side, (image, offset) in enumerate(boards)
            for k in np.arange(0.55, 1.11, 0.05)]


def locate(frame, templates):
    best = None
    for image, dx, dy, scale, side in templates:
        similarity = cv2.matchTemplate(frame[:48], image, cv2.TM_CCOEFF_NORMED)
        _, score, _, (x, y) = cv2.minMaxLoc(similarity)
        if best is None or score > best[0]:
            best = (score, (x+dx)*8, (y+dy)*8, scale, side)
    return best


def verify(arcs, points, frames, templates):
    times = points[:, 0]
    verified = []
    for arc in arcs:
        t = arc['apex']
        lo, hi = times.searchsorted([t + 0.1, t + 1.5])
        distances = []
        below = []
        apex_board = None
        for index in range(int(4*t), int(4*t) + 7):
            if not 0 <= index < len(frames):
                continue
            score, x, y, scale, side = locate(frames[index], templates)
            if score < 0.65:
                continue
            if index == int(4*t):
                apex_board = (side, (arc['x'] - x) / scale)
            for time, bx, by in points[lo:hi]:
                if abs(time - (index + 0.5) / 4) > 0.13:
                    continue
                if time < t + 1.0:
                    distances.append((np.hypot(x-bx, y-by) / scale, time, scale, side, y, x))
                if abs(x-bx) < 30*scale and 30*scale < by-y < 100*scale:
                    below.append((time, side))
        if distances:
            distance, time, scale, side, rim_y, rim_x = min(distances)
            offset = apex_board[1] if apex_board and apex_board[0] == side else (arc['x'] - rim_x) / scale
            verified.append(dict(arc, distance=distance, contact=time, scale=scale, rimOffset=offset,
                                 through=any(s == side and after > time for after, s in below),
                                 side=side, height=(rim_y - arc['y']) / scale))
    return verified









