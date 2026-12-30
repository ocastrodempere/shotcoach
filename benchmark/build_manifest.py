"""Build benchmark/manifest.json from local Program Feed downloads.

Videos stay outside the repo (~/Downloads, ~/Videos); the manifest stores
path + size + duration + MyAutomatic pairing when known.
"""
import json
import re
import shutil
import subprocess
import unicodedata
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ONLINE_KNOWN = {
    # filename substring -> (video_id, feed_id)
    "NAYOX": (61140, 74100),
}


def slugify(text: str) -> str:
    text = unicodedata.normalize("NFKD", text)
    text = "".join(c for c in text if not unicodedata.combining(c))
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")[:64]


def parse_title_date(name: str):
    date = None
    m = re.match(r"^(\d{4})_(\d{2})_(\d{2})_(.*?)_Program Feed", name)
    if m:
        date = f"{m.group(1)}-{m.group(2)}-{m.group(3)}"
        return date, m.group(4)
    m = re.match(r"^(\d{4})(\d{2})(\d{2})_(.*?)_Program Feed", name)
    if m:
        date = f"{m.group(1)}-{m.group(2)}-{m.group(3)}"
        return date, m.group(4)
    return None, name


def probe_duration(path: Path, ffprobe: str) -> float | None:
    try:
        out = subprocess.run(
            [ffprobe, "-v", "error", "-show_entries", "format=duration",
             "-of", "csv=p=0", str(path)],
            capture_output=True, text=True, timeout=60,
        )
        return float(out.stdout.strip())
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


def main() -> int:
    ffprobe = str(ROOT / "data" / "bin" / "ffprobe.exe")
    if not Path(ffprobe).exists():
        ffprobe = shutil.which("ffprobe") or "ffprobe"
    home = Path.home()
    entries = []

    for path in sorted((home / "Downloads").glob("*Program Feed*.mp4")):
        dur = probe_duration(path, ffprobe)
        if dur is None or dur < 3000:
            continue
        date, title = parse_title_date(path.name)
        online = None
        for needle, (vid, feed) in ONLINE_KNOWN.items():
            if needle in path.name:
                online = {
                    "video_id": vid,
                    "feed_id": feed,
                    "url": f"https://myautomatic.tv/library/video/{vid}/feed/{feed}",
                    "tags_file": f"benchmark/tags/{vid}.json",
                    "duration_s": round(dur),
                }
        entries.append({
            "slug": slugify(f"{date or ''} {title}"),
            "date": date,
            "title": title,
            "local": {
                "dir": "Downloads",
                "file": path.name,
                "size_bytes": path.stat().st_size,
                "duration_s": round(dur),
            },
            "online": online,
            "status": "paired" if online else "local_only",
        })

    jornada = home / "Videos" / "Jornada 10 Prat VS Salou.mov"
    if jornada.exists():
        dur = probe_duration(jornada, ffprobe)
        entries.append({
            "slug": slugify("jornada10 prat salou"),
            "date": None,
            "title": "Prat VS Salou (Jornada 10)",
            "local": {
                "dir": "Videos",
                "file": jornada.name,
                "size_bytes": jornada.stat().st_size,
                "duration_s": round(dur) if dur else None,
            },
            "online": None,
            "status": "local_only",
        })

    entries.append({
        "slug": slugify("2026 prat b salt online only"),
        "date": None,
        "title": "C.B. PRAT B - AIGUES DEL PRAT vs RAMON SOLER CB SALT",
        "local": None,
        "online": {
            "video_id": 67652,
            "feed_id": 83060,
            "url": "https://myautomatic.tv/library/video/67652/feed/83060",
            "tags_file": "benchmark/tags/67652.json",
            "duration_s": 6386,
        },
        "status": "online_only",
    })

    entries.sort(key=lambda e: (e["date"] or "", e["title"]))
    manifest = {
        "generated_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        "source": "MyAutomatic etiquetas + local Program Feed files",
        "entries": entries,
    }
    out = ROOT / "benchmark" / "manifest.json"
    out.write_text(json.dumps(manifest, ensure_ascii=False, indent=1), encoding="utf-8")
    paired = sum(1 for e in entries if e["status"] == "paired")
    print(f"{out}: entries={len(entries)} paired={paired}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
