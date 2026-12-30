"""Score pipeline shots (match.json) against MyAutomatic tags.

Usage:
  python score.py <tags.json> <match.json> [--offset S] [--search-offset] [--tol 1.0]
"""
import argparse
import bisect
import json
import re
from pathlib import Path


def match_pairs(gt_times, pred_times, tol):
    """For sorted times, maximize matches, then minimize total timing error."""
    # Crossing pairs can always be uncrossed without increasing absolute error.
    best = [(0, 0.0, ())] * (len(gt_times) + 1)
    for pi, pt in enumerate(pred_times):
        lo = bisect.bisect_left(gt_times, pt - tol)
        hi = bisect.bisect_right(gt_times, pt + tol)
        if lo == hi:
            continue
        for gi in reversed(range(lo, hi)):
            count, score, path = best[gi]
            candidate = count + 1, score - abs(gt_times[gi] - pt), path + ((pi, gi),)
            best[gi + 1] = max(best[gi + 1], candidate)
        for j in range(lo + 1, len(best)):
            best[j] = max(best[j], best[j - 1])
    return list(best[-1][2])


def nearby_stages(log, times, tol):
    """Last observed live stage near each missed tag, not a causal attribution."""
    text = log.decode('utf-16' if log.startswith((b'\xff\xfe', b'\xfe\xff')) else 'utf-8', errors='replace')
    stages = ('ball', 'window', 'fit_rms', 'rise_small', 'no_track', 'seed_ok',
              'hoop', 'far', 'gates', 'miss_reject', 'OK')
    records = [(float(t), stage) for stage, t in re.findall(
        r'live (\w+) t=([\d.]+)', text.partition('live comparison start')[0]) if stage in stages]
    return [max((stage for t, stage in records if abs(t - time) <= tol),
                key=stages.index, default='no_trace') for time in times]


def evaluate(gt, pred, offset, tol, clip_dur):
    if not (0 < clip_dur < float('inf') and 0 <= tol < float('inf')):
        raise ValueError('Expected positive duration and non-negative tolerance')
    gt = sorted((g for g in gt if offset <= g['t'] < offset + clip_dur), key=lambda g: g['t'])
    pred = sorted(pred, key=lambda p: p['t'])
    if any(not 0 <= p['t'] < clip_dur for p in pred):
        raise ValueError('Prediction outside clip')
    gt_times = [g['t'] for g in gt]
    shifted = [p['t'] + offset for p in pred]
    pairs = match_pairs(gt_times, shifted, tol)
    tp = len(pairs)
    fp = len(pred) - tp
    fn = len(gt) - tp
    outcome_pairs = [(pi, gi) for pi, gi in pairs if gt[gi].get('outcome') in ('made', 'miss')]
    outcome_ok = sum(pred[pi].get('outcome') == gt[gi]['outcome'] for pi, gi in outcome_pairs)

    matched = {gi: pred[pi] for pi, gi in pairs}
    matched_pred = {pi for pi, _ in pairs}

    def matrix(actual, predicted, classes):
        rows = {label: dict.fromkeys((*classes, 'unknown', 'undetected'), 0) for label in classes}
        for gi, shot in enumerate(gt):
            label = shot.get(actual)
            if label in rows:
                value = matched.get(gi, {}).get(predicted)
                column = value if value in classes else 'unknown'
                rows[label][column if gi in matched else 'undetected'] += 1
        return rows

    labeled = {i for i, g in enumerate(gt) if g.get('shot_type') in ('2P', '3P', 'FT')
               and g.get('outcome') in ('made', 'miss')}
    correct_pred = {pi for pi, gi in pairs if gi in labeled
                    and pred[pi].get('outcome') == gt[gi]['outcome']
                    and pred[pi].get('shotType') == gt[gi]['shot_type']}
    correct = len(correct_pred)
    review = {i for i, p in enumerate(pred) if p.get('needsReview') is True}
    scorable = {pi for pi, gi in pairs if gi in labeled} | (set(range(len(pred))) - matched_pred)
    errors = scorable - correct_pred
    automatic = scorable - review
    type_pairs = [(pi, gi) for pi, gi in pairs if gt[gi].get("shot_type") in ("2P", "3P")]
    type_ok = sum(1 for pi, gi in type_pairs if pred[pi].get("shotType") == gt[gi].get("shot_type"))
    mae = (sum(abs(shifted[pi] - gt[gi]["t"]) for pi, gi in pairs) / tp) if tp else None
    return {
        "offset_s": offset,
        "tol_s": tol,
        "window_gt": len(gt),
        "pred": len(pred),
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "fn_times_s": [t for i, t in enumerate(gt_times) if i not in matched],
        "fp_times_s": [t for i, t in enumerate(shifted) if i not in matched_pred],
        "precision": tp / len(pred) if pred else 0.0,
        "recall": tp / len(gt) if gt else 0.0,
        "f1": 2 * tp / (len(gt) + len(pred)) if gt or pred else 0.0,
        "outcome_matrix": matrix('outcome', 'outcome', ('made', 'miss')),
        "type_matrix": matrix('shot_type', 'shotType', ('2P', '3P', 'FT')),
        "fully_labeled_gt": len(labeled),
        "fully_correct": correct,
        "fully_correct_rate": correct / len(labeled) if labeled else None,
        "review": {
            "flagged": len(review),
            "flagged_fraction": len(review) / len(pred) if pred else None,
            "errors_flagged": len(errors & review),
            "errors_unflagged": len(errors - review),
            "automatic_correct": len(correct_pred - review),
            "automatic_precision": len(correct_pred - review) / len(automatic) if automatic else None,
            "automatic_coverage": len(correct_pred - review) / len(labeled) if labeled else None,
        },
        "outcome_tp": len(outcome_pairs),
        "type_tp_2p3p": len(type_pairs),
        "outcome_accuracy_tp": outcome_ok / len(outcome_pairs) if outcome_pairs else None,
        "type_accuracy_tp_2p3p": type_ok / len(type_pairs) if type_pairs else None,
        "timing_mae_s": mae,
    }


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("tags")
    ap.add_argument("match")
    ap.add_argument("--offset", type=float, default=0.0)
    ap.add_argument("--search-offset", action="store_true")
    ap.add_argument("--tol", type=float, default=1.0)
    ap.add_argument('--duration', type=float, help='Clip duration in seconds, overrides metadata')
    ap.add_argument('--diag', type=Path, help='Reference SHOTCOACH_DIAG log for nearby stages')
    args = ap.parse_args()

    tags = json.loads(Path(args.tags).read_text(encoding="utf-8"))
    match = json.loads(Path(args.match).read_text(encoding="utf-8"))
    if match.get('status') == 'live' or match.get('meta', {}).get('partial'):
        ap.error('Refusing to score a partial match; wait for final output')
    gt = tags['shots']
    pred = [e for e in match['events'] if e.get('type') == 'shot']
    clip_dur = args.duration if args.duration is not None else match.get('meta', {}).get('video', {}).get('durationS')
    if clip_dur is None or not 0 < float(clip_dur) < float('inf'):
        ap.error('Provide --duration in seconds or positive meta.video.durationS')
    clip_dur = float(clip_dur)

    if args.search_offset:
        gt_max = max((e["t"] for e in tags["events"]), default=0)
        best = None
        off = 0.0
        while off <= max(0, gt_max - clip_dur):
            r = evaluate(gt, pred, off, args.tol, clip_dur)
            if best is None or r['tp'] > best['tp']:
                best = r
            off += 1.0
        result = best
        result['offset_fitted_on_ground_truth'] = True
    else:
        result = evaluate(gt, pred, args.offset, args.tol, clip_dur)

    if args.diag:
        times = result['fn_times_s']
        stages = nearby_stages(args.diag.read_bytes(), [t - result['offset_s'] for t in times], args.tol)
        result['fn_nearby_stage'] = [{'t': t, 'stage': s} for t, s in zip(times, stages)]
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
