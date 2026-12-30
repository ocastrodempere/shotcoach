"""Extract MyAutomatic etiquetas from an Orca browser snapshot JSON.

Usage: python extract_tags.py <snapshot.json> <video_id> <feed_id> <out.json>
Snapshot files redirected from PowerShell are UTF-16; direct captures may be UTF-8.
"""
import json
import re
import sys
from pathlib import Path

TIME_RE = re.compile(r"^(\d+):([0-5]\d)$")

SHOT_MAP = {
    "Canasta de 2": ("made", "2P"),
    "Canasta de 3": ("made", "3P"),
    "Canasta de Tiro Libre": ("made", "FT"),
    "Intento fallado de 2": ("miss", "2P"),
    "Intento fallado de 3": ("miss", "3P"),
    "Intento fallado de Tiro Libre": ("miss", "FT"),
}


def repair(s: str) -> str:
    if all(ord(c) < 128 for c in s):
        return s
    try:
        return s.encode("cp437").decode("utf-8")
    except (UnicodeEncodeError, UnicodeDecodeError):
        return s


def load_texts(path: Path) -> list[str]:
    raw = path.read_bytes()
    for enc in ("utf-16", "utf-8"):
        try:
            data = json.loads(raw.decode(enc))
            break
        except (UnicodeDecodeError, json.JSONDecodeError):
            continue
    else:
        raise SystemExit(f"cannot decode snapshot JSON: {path}")
    texts = []

    def walk(x):
        if isinstance(x, str):
            texts.append(x)
        elif isinstance(x, dict):
            for v in x.values():
                walk(v)
        elif isinstance(x, list):
            for v in x:
                walk(v)

    walk(data)
    return texts


def main() -> int:
    if len(sys.argv) != 5:
        print(__doc__)
        return 2
    snapshot, video_id, feed_id, out = sys.argv[1:5]
    texts = load_texts(Path(snapshot))
    seq = []
    for t in texts:
        seq += [repair(s) for s in re.findall(r'StaticText "([^"]+)"', t)]

    title = ""
    for s in seq[:30]:
        if len(s) > 20 and s.count("-") >= 1 and not TIME_RE.match(s):
            title = s
            break

    events = []
    for i, s in enumerate(seq):
        m = TIME_RE.match(s.strip())
        if not m or i < 1:
            continue
        # normal: [..., label, team, time]; no-team: [..., label, time]
        if TIME_RE.match(seq[i - 1].strip()) or (i >= 2 and TIME_RE.match(seq[i - 2].strip())):
            label, team = seq[i - 1], None
        else:
            label = seq[i - 2] if i >= 2 else seq[i - 1]
            team = seq[i - 1]
        events.append({
            "t": int(m.group(1)) * 60 + int(m.group(2)),
            "label": label,
            "team": team,
        })

    shots = []
    for e in events:
        mapped = SHOT_MAP.get(e["label"])
        if mapped:
            shots.append({
                "t": e["t"],
                "outcome": mapped[0],
                "shot_type": mapped[1],
                "team": e["team"],
            })

    payload = {
        "video_id": int(video_id),
        "feed_id": int(feed_id),
        "title": title,
        "source": "myautomatic.tv etiquetas (Orca browser snapshot)",
        "events": events,
        "shots": shots,
    }
    Path(out).parent.mkdir(parents=True, exist_ok=True)
    Path(out).write_text(json.dumps(payload, ensure_ascii=False, indent=1), encoding="utf-8")
    print(f"{out}: events={len(events)} shots={len(shots)} title={title!r}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
