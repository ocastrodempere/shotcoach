"""Experimental 720p PTZ flight replay. Inputs are video observations only."""
import argparse
import json
import re
from pathlib import Path

import numpy as np

from scorebug import made_events


def observations(log):
    data = log.read_bytes()
    text = data.decode('utf-16' if data.startswith(b'\xff\xfe') else 'utf-8', errors='replace')
    rows = re.findall(r'live ball t=([\d.]+) x=([\d.]+) y=([\d.]+)', text)
    if not rows:
        raise ValueError('Missing live ball observations')
    return np.array(rows, dtype=float)


def flights(points):
    result = []
    times = points[:, 0]
    for t, x, y in points:
        if y > 240 or x < 160 or x > 1120:
            continue
        lo, hi = times.searchsorted([t - 0.55, t + 0.56])
        window = points[lo:hi]
        dt = window[:, 0] - t
        dx = window[:, 1] - x
        dy = window[:, 2] - y
        valid = (abs(dx) < 40 + 550 * abs(dt)) & (dy >= -6) & (dy < 30 + 900 * dt**2)
        if valid.sum() < 5 or not any(valid & (dt < -0.1)) or not any(valid & (dt > 0.1)):
            continue
        a, b, c = np.polyfit(dt[valid], dy[valid], 2)
        if not 140 < a < 900 or abs(b / (2*a)) > 0.25:
            continue
        rms = np.sqrt(np.mean((a * dt[valid]**2 + b * dt[valid] + c - dy[valid])**2))
        if rms > 12:
            continue
        vx = np.polyfit(dt[valid], dx[valid], 1)[0]
        if abs(vx) > 550 or (abs(vx) < 30 and dy[valid].max() < 40):
            continue
        candidate = dict(apex=float(t - b / (2*a)), x=float(x), y=float(y + c - b*b / (4*a)),
                         vx=float(vx), quality=float(valid.sum() - rms / 4))
        if result and candidate['apex'] - result[-1]['apex'] < 0.45:
            if candidate['quality'] > result[-1]['quality']:
                result[-1] = candidate
        else:
            result.append(candidate)
    return result


def repeated_attempt(a, b):
    return (7 <= abs(a['apex'] - b['apex']) <= 17
            and abs(a.get('rimOffset', a['x']) - b.get('rimOffset', b['x'])) < 160
            and abs(a['y'] - b['y']) < 60
            and a.get('side') == b.get('side') and a['vx'] * b['vx'] > 0
            and min(abs(a['vx']), abs(b['vx'])) > 160)


def combine(arcs, makes, duration=None):
    attempts = []
    for arc in arcs:
        prev = attempts[-1] if attempts else None
        if prev and prev.get('side') == arc.get('side') and (
                arc['apex'] - prev['apex'] < 1.3 or
                ('contact' in arc and 'contact' in prev and abs(arc['contact'] - prev['contact']) < 0.65)):
            if 'contact' in arc:
                prev['contact'] = max(prev.get('contact', 0), arc['contact'])
            elif arc['quality'] > attempts[-1]['quality']:
                attempts[-1] = arc.copy()
        else:
            attempts.append(arc.copy())
    arcs = attempts
    events = []
    unused = set(range(len(arcs)))
    for event in makes:
        event = event.copy()
        near = [i for i in sorted(unused) if 0 <= event['scoreChangeTime'] - arcs[i]['apex'] <= 12]
        if near:
            i = min(near, key=lambda j: abs(arcs[j]['apex'] + 1 - event['t']))
            unused.remove(i)
            last = arcs[i]
            # Operators sometimes post both free throws together after the second attempt.
            previous = [j for j in sorted(unused) if j < i and repeated_attempt(arcs[j], last)]
            if previous and event['points'] in (1, 2):
                j = previous[-1]
                unused.remove(j)
                first = arcs[j]
                both = event['points'] == 2
                first_only = first.get('through') and not last.get('through')
                for arc, made in [(first, both or first_only), (last, both or not first_only)]:
                    shot = dict(type='shot', t=round(arc['apex'] + 1.0, 2), team=event['team'],
                                shotType='FT', points=1, outcome='made' if made else 'miss',
                                needsReview=True, reviewReason='grouped_free_throws')
                    if made:
                        shot['scoreChangeTime'] = event['scoreChangeTime']
                    events.append(shot)
                continue
            elif event['shotType'] == '3P' or (event['shotType'] == '2P' and abs(last['vx']) < 300):
                event.pop('reviewReason')
                event['needsReview'] = False
        events.append(event)
    for i in sorted(unused):
        arc = arcs[i]
        repeated = any(repeated_attempt(other, arc) for other in arcs)
        if not repeated and 'side' in arc and i + 2 < len(arcs):
            first, second = arcs[i+1:i+3]
            # A missed attempt on a shooting foul does not count as a field goal attempt.
            if (first['side'] == arc['side'] and 7 <= first['apex'] - arc['apex'] <= 30
                    and repeated_attempt(first, second)
                    and not any(arc['apex'] < e['t'] < first['apex'] for e in makes)):
                continue
        if repeated or (arc.get('scale', 0) >= 0.9 and abs(arc['vx']) > 300):
            kind = 'FT'
        elif arc.get('height', 220 - arc['y']) > 105:
            kind = '3P'
        else:
            kind = '2P'
        shot = dict(type='shot', t=round(arc['apex'] + 0.5, 2), shotType=kind,
                    points={'FT': 1, '2P': 2, '3P': 3}[kind], outcome='miss',
                    needsReview=True, reviewReason='unconfirmed_flight')
        if 'contact' in arc:
            # Keep the video contact separate from the estimated time the miss is recorded.
            shot['contactTime'] = float(arc['contact'])
            shot['t'] = round(shot['contactTime'] + 1.0, 2)
        events.append(shot)
    if duration is not None:
        for event in events:
            event['t'] = min(event['t'], max(0, duration - 0.01))
    return sorted(events, key=lambda e: e['t'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='scan_shots directory or reference diagnostic log')
    parser.add_argument('crops', type=Path, nargs='?', help='Full-resolution crops for reference logs')
    parser.add_argument('--boards', type=Path, help='160x90 4 Hz video or scan directory for board verification')
    parser.add_argument('--calibration', type=Path, help='Prat 61140 full-feed board reference for other clips')
    args = parser.parse_args()
    if args.source.is_dir():
        scan = json.loads((args.source / 'scan.json').read_text(encoding='utf8'))
        points = np.array(scan['points'], dtype=float)
        duration = scan['durationS']
        frames = np.memmap(args.source / 'scores.gray', mode='r', dtype=np.uint8).reshape(-1, 24, 160)
        if abs(len(frames) / 2 - duration) > 0.5:
            parser.error('Incomplete score observations')
    else:
        if args.crops is None:
            parser.error('Reference logs require score crops')
        frames = np.memmap(args.crops, mode='r', dtype=np.uint8).reshape(-1, 116, 320)
        points = observations(args.source)
        duration = len(frames) / 2
    arcs = flights(points)
    if args.boards or (args.source / 'boards.gray').is_file():
        import boards
        view = boards.video(args.boards or args.source)
        reference = boards.video(args.calibration) if args.calibration else view
        if len(reference) <= 1688 or abs(len(view) / 4 - duration) > 0.5:
            parser.error('Expected a complete board scan and a full Prat calibration reference')
        arcs = boards.verify(arcs, points, view, boards.calibrate(reference))
        arcs = [arc for arc in arcs if arc['distance'] <= 90 and arc['height'] > 20]
    events = combine(arcs, made_events(frames, 1.5), duration)
    print(json.dumps({'meta': {'video': {'durationS': duration}}, 'events': events}))


if __name__ == '__main__':
    main()























