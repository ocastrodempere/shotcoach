"""Read point changes from 1080p MyAutomatic Program Feed score overlays."""
import argparse
import json
from pathlib import Path

import numpy as np


# Eight rows of eleven bits per glyph, least significant bit on the left.
GLYPHS = (
    '1f83fc79e79e79e79e7fe3fc', '1e01f81fe1ee1e01e01e01e0',
    '3fc7fe79e3c01f007c7fe7fe', '3fc7fe78c3e07e078079e3fc',
    '3c03e03f83bc39e7ff7ff380', '7fc7fc01c3fe79e7807be3fc',
    '3f87fc01e3fe7fe71e7bc7fc', '7ff7ff3c01e00f0070078078',
    '3fc7fe79e3fc7be79e7fe3fc', '1fc3fe78f7de7fc7807de3fc',
)
TEMPLATES = np.array([[int(g[i:i+3], 16) for i in range(0, 24, 3)] for g in GLYPHS])
TEMPLATES = (TEMPLATES[:, :, None] >> np.arange(11)) & 1


def digit(frames, x):
    if frames.shape[2] == 160:
        crop = frames[:, 9:21, x//2:(x+23)//2]
        pixels = crop.repeat(2, axis=1).repeat(2, axis=2)[:, :, x%2:x%2+22] > 155
    else:
        pixels = frames[:, 18:42, x:x+22] > 155
    cells = pixels.reshape(-1, 8, 3, 11, 2).sum(axis=(2, 4)) >= 3
    errors = (cells[:, None] != TEMPLATES).sum(axis=(2, 3))
    best = errors.argmin(axis=1)
    best[errors.min(axis=1) > 14] = -1
    return best


def scores(frames):
    left, home, away, right = (digit(frames, x) for x in (51, 74, 257, 280))
    return np.where(home < 0, -1, np.maximum(left, 0) * 10 + home), np.where(
        away < 0, -1, np.where(right < 0, away, away * 10 + right))


def changes(values):
    previous = None
    for i, value in enumerate(values):
        if value < 0 or value == previous or i + 2 >= len(values):
            continue
        if value != values[i+1] or value != values[i+2]:
            continue
        if previous is not None:
            yield i / 2, int(value - previous), int(value)
        previous = value


def made_events(frames, delay):
    events = []
    for team, readings in zip(('home', 'away'), scores(frames)):
        for t, delta, score in changes(readings):
            if delta not in (1, 2, 3):
                continue
            events.append(dict(type='shot', team=team, t=max(0, t - delay),
                               outcome='made', shotType=('FT', '2P', '3P')[delta-1],
                               points=delta, scoreChangeTime=t, needsReview=True,
                               reviewReason='scoreboard_only'))
    return sorted(events, key=lambda e: e['t'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('crops', type=Path, help='Raw gray video: fps=2,crop=320:116:800:936,format=gray')
    parser.add_argument('--delay', type=float, default=1.5, help='Seconds between shot and overlay change')
    args = parser.parse_args()
    frames = np.memmap(args.crops, mode='r', dtype=np.uint8).reshape(-1, 116, 320)
    print(json.dumps({'meta': {'video': {'durationS': len(frames) / 2}},
                      'events': made_events(frames, args.delay)}))


if __name__ == '__main__':
    main()




