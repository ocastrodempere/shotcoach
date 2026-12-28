"""One-off asset builds for the chosen ShotCoach proposal A (Andromeda LAB v3):

1. public/brand/shotcoach-maskable.svg  — full-bleed tile, symbol in safe zone.
2. PDF_LOGO_ASSET in src/match/pdfAssets.ts — regenerated from the proposal A
   app-icon raster (96x96 RGBA -> zlib rows -> base64 rgb/alpha).

Run after rasterizing the app icon to design/logo-proposals/raster/icon-512-appsvg.png
(Chrome headless screenshot of app-icons/shotcoach-a-orbita-app-icon.svg at 512px,
transparent background).
"""
import base64
import re
import zlib
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
PROPOSALS = Path(__file__).resolve().parent


def make_maskable() -> None:
    src = (ROOT / "public/brand/shotcoach-symbol.svg").read_text(encoding="utf-8")
    inner = re.sub(r"^<svg[^>]*>|</svg>\s*$", "", src.strip(), flags=re.S)
    inner = inner.replace('id="a-', 'id="m-').replace("url(#a-", "url(#m-")
    out = f"""<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512" role="img" aria-label="ShotCoach maskable icon">
  <defs><radialGradient id="m-bg" cx="0.34" cy="0.28" r="0.95"><stop offset="0" stop-color="#21256E"/><stop offset="0.55" stop-color="#11163E"/><stop offset="1" stop-color="#090C22"/></radialGradient></defs>
  <rect width="512" height="512" fill="url(#m-bg)"/>
  <g transform="translate(64 64) scale(6)">{inner}</g>
</svg>
"""
    (ROOT / "public/brand/shotcoach-maskable.svg").write_text(out, encoding="utf-8")
    print("maskable written")


def regen_pdf_logo() -> None:
    raster = PROPOSALS / "raster/icon-512-appsvg.png"
    im = Image.open(raster).convert("RGBA").resize((96, 96), Image.LANCZOS)
    w, h = im.size
    rgb_rows = b"".join(bytes(im.crop((0, y, w, y + 1)).convert("RGB").tobytes()) for y in range(h))
    alpha_rows = bytes(p[3] for p in im.getdata())
    rgb_b64 = base64.b64encode(zlib.compress(rgb_rows, 9)).decode()
    alpha_b64 = base64.b64encode(zlib.compress(alpha_rows, 9)).decode()

    path = ROOT / "src/match/pdfAssets.ts"
    text = path.read_text(encoding="utf-8")
    text = text.replace(
        "and public/brand/andromeda-mark.png",
        "and the ShotCoach app icon (public/brand/shotcoach-app-icon.svg, proposal A)",
    )
    text, n1 = re.subn(r'rgbBase64: "[^"]*"', f'rgbBase64: "{rgb_b64}"', text, count=1)
    text, n2 = re.subn(r'alphaBase64: "[^"]*"', f'alphaBase64: "{alpha_b64}"', text, count=1)
    assert n1 == 1 and n2 == 1, (n1, n2)
    path.write_text(text, encoding="utf-8")
    print(f"PDF_LOGO_ASSET regenerated {w}x{h}, rgb {len(rgb_b64)} chars")


if __name__ == "__main__":
    make_maskable()
    if (PROPOSALS / "raster/icon-512-appsvg.png").exists():
        regen_pdf_logo()
    else:
        print("maskable only — raster not found yet")
