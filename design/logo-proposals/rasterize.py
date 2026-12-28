"""Rasterize ShotCoach proposal A SVGs to PWA PNGs via Chrome headless."""
import subprocess
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
RASTER = Path(__file__).resolve().parent / "raster"
CHROME = r"C:\Program Files\Google\Chrome\Application\chrome.exe"
USER_DIR = r"C:\Temp\chrome-sc"

JOBS = [
    ("public/brand/shotcoach-app-icon.svg", 512, "public/icons/icon-512.png"),
    ("public/brand/shotcoach-app-icon.svg", 512, "design/logo-proposals/raster/icon-512-appsvg.png"),
    ("public/brand/shotcoach-app-icon.svg", 192, "public/icons/icon-192.png"),
    ("public/brand/shotcoach-app-icon.svg", 180, "public/icons/apple-touch-icon.png"),
    ("public/brand/shotcoach-maskable.svg", 512, "public/icons/icon-512-maskable.png"),
]


def shoot(svg_rel: str, size: int, out_rel: str) -> None:
    shot = RASTER / f"tmp-{size}-{Path(out_rel).stem}.png"
    html = RASTER / f"tmp-{size}-{Path(out_rel).stem}.html"
    src = f"../../../{svg_rel}"
    html.write_text(
        f'<!doctype html><html><head><meta charset="utf-8"><style>'
        f'*{{margin:0;padding:0}}html,body{{background:transparent}}'
        f'img{{width:{size}px;height:{size}px;display:block}}</style></head>'
        f'<body><img src="{src}"></body></html>',
        encoding="utf-8",
    )
    url = html.as_uri()
    subprocess.run(
        [
            CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars",
            f"--window-size={size},{size}", f"--user-data-dir={USER_DIR}",
            "--force-device-scale-factor=1", "--default-background-color=00000000",
            f"--screenshot={shot}", url,
        ],
        check=True, capture_output=True, text=True, timeout=120,
    )
    im = Image.open(shot).convert("RGBA")
    assert im.size == (size, size), (out_rel, im.size)
    dest = ROOT / out_rel
    dest.parent.mkdir(parents=True, exist_ok=True)
    im.save(dest)
    alpha_corners = [im.getpixel(p)[3] for p in [(0, 0), (size - 1, 0), (0, size - 1), (size - 1, size - 1)]]
    print(f"{out_rel}: {im.size} corner alphas={alpha_corners}")


if __name__ == "__main__":
    RASTER.mkdir(parents=True, exist_ok=True)
    for svg, size, out in JOBS:
        shoot(svg, size, out)
    for tmp in RASTER.glob("tmp-*"):
        tmp.unlink()
    print("done")
