"""ShotCoach logo proposals x Andromeda LAB v3 (source: CB Prat Lab React
public/brand/andromeda/andromeda-lab-symbol.svg).

A: galaxy kept; the ball sits on the outer orbit at the shot apex.
B: ball (galaxy disc) entering a rim ellipse; dotted trajectory.
C: dotted parabola frozen as data points, ending in the rim ellipse.
All share the official 4-point sparkle signature and violet->cobalt ramp.
Run: python design/logo-proposals/generate.py
"""
from pathlib import Path

ROOT = Path(__file__).parent

SPARKLE = (
    'M49.85 7.05Q50.19 11.51 54.35 11.85Q50.19 12.19 49.85 16.65'
    'Q49.51 12.19 45.35 11.85Q49.51 11.51 49.85 7.05Z'
)

DEFS_A = """<defs>
    <linearGradient id="a-orbit" gradientUnits="userSpaceOnUse" x1="8" y1="42" x2="56" y2="22">
      <stop offset="0" stop-color="#7C4DFF"/><stop offset=".55" stop-color="#8F7BFF"/><stop offset="1" stop-color="#54C8F8"/>
    </linearGradient>
    <linearGradient id="a-ring" gradientUnits="userSpaceOnUse" x1="12" y1="38" x2="52" y2="26">
      <stop offset="0" stop-color="#8B5CF6"/><stop offset=".5" stop-color="#7C6BFF"/><stop offset="1" stop-color="#2B8CFF"/>
    </linearGradient>
    <radialGradient id="a-halo" cx=".5" cy=".5" r=".5">
      <stop offset="0" stop-color="#8B5CF6" stop-opacity="0.38"/><stop offset=".55" stop-color="#2B59FF" stop-opacity=".16"/><stop offset="1" stop-color="#2B59FF" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="a-disc" cx=".5" cy=".5" r=".5" gradientTransform="translate(.5 .5) scale(1 1.22) translate(-.5 -.5)">
      <stop offset="0" stop-color="#FFF6E9"/><stop offset=".22" stop-color="#F5D3E8"/><stop offset=".38" stop-color="#B576DE"/><stop offset=".55" stop-color="#5F3FC0"/><stop offset=".75" stop-color="#37379E"/><stop offset="1" stop-color="#252878"/>
    </radialGradient>
    <radialGradient id="a-core" cx=".5" cy=".5" r=".5">
      <stop offset="0" stop-color="#FFFFFF" stop-opacity=".95"/><stop offset=".35" stop-color="#F8CDEA" stop-opacity=".6"/><stop offset=".65" stop-color="#D47DFF" stop-opacity=".22"/><stop offset="1" stop-color="#8B5CF6" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="a-star" x1="0" y1="1" x2="1" y2="0">
      <stop offset="0" stop-color="#DFF9FF"/><stop offset=".55" stop-color="#AEEBFF"/><stop offset="1" stop-color="#6FD8FF"/>
    </linearGradient>
    <radialGradient id="a-ball" cx=".38" cy=".32" r=".85">
      <stop offset="0" stop-color="#FFE9B8"/><stop offset=".55" stop-color="#FFC247"/><stop offset="1" stop-color="#E08A00"/>
    </radialGradient>
  </defs>"""

SYMBOL_A = f"""{DEFS_A}
  <g transform="rotate(-20 32 32)">
    <ellipse cx="32" cy="32" rx="27" ry="10.5" fill="url(#a-halo)"/>
    <ellipse cx="32" cy="32" rx="26.6" ry="10.4" fill="none" stroke="url(#a-orbit)" stroke-width="1.3" stroke-linecap="round" opacity=".95"/>
    <ellipse cx="32" cy="32" rx="17.9" ry="4.6" fill="url(#a-disc)"/>
    <path d="M10.7 32a21.3 9.4 0 1 0 42.6 0a21.3 9.4 0 1 0-42.6 0M14.2 32a17.8 4.5 0 1 0 35.6 0a17.8 4.5 0 1 0-35.6 0" fill="url(#a-ring)" fill-rule="evenodd"/>
    <ellipse cx="32" cy="32" rx="5.4" ry="5.4" fill="url(#a-core)"/>
    <ellipse cx="32" cy="32" rx="4.35" ry="1.72" fill="#FFFFFF"/>
  </g>
  <circle cx="18.2" cy="27" r="1.6" fill="#8F7BFF" opacity=".75"/>
  <circle cx="12.2" cy="31.2" r="1.1" fill="#5CD6FF" opacity=".55"/>
  <circle cx="28.4" cy="22.2" r="3.6" fill="url(#a-ball)" stroke="#060814" stroke-opacity=".25"/>
  <path d="{SPARKLE}" fill="url(#a-star)"/>"""

# Light-ground version of A, following the official symbol-light recipe
# (andromeda-lab-symbol-light.svg): deeper orbit/ring stops, disc without the
# white-pink centre, solid brand nucleus, violet->ion-deep sparkle. The gold
# ball and trail dots only deepen one step so they survive on light surfaces.
DEFS_A_LIGHT = """<defs>
    <linearGradient id="l-orbit" gradientUnits="userSpaceOnUse" x1="8" y1="42" x2="56" y2="22">
      <stop offset="0" stop-color="#6D3DF2"/><stop offset=".55" stop-color="#5B4BE0"/><stop offset="1" stop-color="#1B93DB"/>
    </linearGradient>
    <linearGradient id="l-ring" gradientUnits="userSpaceOnUse" x1="12" y1="38" x2="52" y2="26">
      <stop offset="0" stop-color="#6D3DF2"/><stop offset=".5" stop-color="#5B4BE0"/><stop offset="1" stop-color="#1E40D6"/>
    </linearGradient>
    <radialGradient id="l-halo" cx=".5" cy=".5" r=".5">
      <stop offset="0" stop-color="#6D3DF2" stop-opacity="0.28"/><stop offset=".55" stop-color="#1E40D6" stop-opacity=".18"/><stop offset="1" stop-color="#1E40D6" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="l-disc" cx=".5" cy=".5" r=".5" gradientTransform="translate(.5 .5) scale(1 1.22) translate(-.5 -.5)">
      <stop offset="0" stop-color="#8B5CF6" stop-opacity=".95"/><stop offset=".42" stop-color="#7C4DFF" stop-opacity=".85"/><stop offset=".75" stop-color="#6D3DF2" stop-opacity=".6"/><stop offset="1" stop-color="#6D3DF2" stop-opacity=".35"/>
    </radialGradient>
    <radialGradient id="l-core" cx=".5" cy=".5" r=".5">
      <stop offset="0" stop-color="#7C4DFF" stop-opacity=".8"/><stop offset=".5" stop-color="#7C4DFF" stop-opacity=".45"/><stop offset="1" stop-color="#B23BD6" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="l-star" x1="0" y1="1" x2="1" y2="0">
      <stop offset="0" stop-color="#7C4DFF"/><stop offset="1" stop-color="#1B93DB"/>
    </linearGradient>
    <radialGradient id="l-ball" cx=".38" cy=".32" r=".85">
      <stop offset="0" stop-color="#FFE1A8"/><stop offset=".55" stop-color="#FFC247"/><stop offset="1" stop-color="#E08A00"/>
    </radialGradient>
  </defs>"""

SYMBOL_A_LIGHT = f"""{DEFS_A_LIGHT}
  <g transform="rotate(-20 32 32)">
    <ellipse cx="32" cy="32" rx="27" ry="10.5" fill="url(#l-halo)"/>
    <ellipse cx="32" cy="32" rx="26.6" ry="10.4" fill="none" stroke="url(#l-orbit)" stroke-width="1.3" stroke-linecap="round" opacity=".95"/>
    <ellipse cx="32" cy="32" rx="17.9" ry="4.6" fill="url(#l-disc)"/>
    <path d="M10.7 32a21.3 9.4 0 1 0 42.6 0a21.3 9.4 0 1 0-42.6 0M14.2 32a17.8 4.5 0 1 0 35.6 0a17.8 4.5 0 1 0-35.6 0" fill="url(#l-ring)" fill-rule="evenodd"/>
    <ellipse cx="32" cy="32" rx="5.4" ry="5.4" fill="url(#l-core)"/>
    <ellipse cx="32" cy="32" rx="4.35" ry="1.72" fill="#5426C2"/>
  </g>
  <circle cx="18.2" cy="27" r="1.6" fill="#6D3DF2" opacity=".8"/>
  <circle cx="12.2" cy="31.2" r="1.1" fill="#1B93DB" opacity=".75"/>
  <circle cx="28.4" cy="22.2" r="3.6" fill="url(#l-ball)" stroke="#5426C2" stroke-opacity=".45" stroke-width=".8"/>
  <path d="{SPARKLE}" fill="url(#l-star)"/>"""

DEFS_B = """<defs>
    <linearGradient id="b-arc" gradientUnits="userSpaceOnUse" x1="10" y1="34" x2="40" y2="10">
      <stop offset="0" stop-color="#5CD6FF"/><stop offset=".55" stop-color="#7C4DFF"/><stop offset="1" stop-color="#B79BFF"/>
    </linearGradient>
    <linearGradient id="b-rim" gradientUnits="userSpaceOnUse" x1="18" y1="44" x2="48" y2="44">
      <stop offset="0" stop-color="#7C4DFF"/><stop offset=".55" stop-color="#2B59FF"/><stop offset="1" stop-color="#5CD6FF"/>
    </linearGradient>
    <radialGradient id="b-ball" cx=".38" cy=".3" r=".9">
      <stop offset="0" stop-color="#FFF6E9"/><stop offset=".22" stop-color="#F5D3E8"/><stop offset=".42" stop-color="#B576DE"/><stop offset=".65" stop-color="#5F3FC0"/><stop offset="1" stop-color="#252878"/>
    </radialGradient>
    <linearGradient id="b-star" x1="0" y1="1" x2="1" y2="0">
      <stop offset="0" stop-color="#DFF9FF"/><stop offset=".55" stop-color="#AEEBFF"/><stop offset="1" stop-color="#6FD8FF"/>
    </linearGradient>
    <clipPath id="b-clip"><circle cx="33" cy="26" r="12"/></clipPath>
  </defs>"""

SYMBOL_B = f"""{DEFS_B}
  <path d="M9 36C13 16 24 9 34 13" fill="none" stroke="url(#b-arc)" stroke-width="3.4" stroke-linecap="round" stroke-dasharray="0.1 6.8"/>
  <ellipse cx="33" cy="44" rx="15" ry="5" fill="#060814" fill-opacity=".38"/>
  <circle cx="33" cy="26" r="12" fill="url(#b-ball)"/>
  <g clip-path="url(#b-clip)" fill="none" stroke="#FFFFFF" stroke-opacity=".88" stroke-width="2">
    <path d="M33 12V40"/>
    <path d="M21 26H45"/>
    <ellipse cx="33" cy="26" rx="5.5" ry="12"/>
    <path d="M23.5 16.5C28 21 28 31 23.5 35.5"/>
    <path d="M42.5 16.5C38 21 38 31 42.5 35.5"/>
  </g>
  <ellipse cx="33" cy="44" rx="15" ry="5" fill="none" stroke="url(#b-rim)" stroke-width="3.4"/>
  <path d="M26 47.5L24.5 53M33 49V54.5M40 47.5L41.5 53" stroke="#2B59FF" stroke-opacity=".55" stroke-width="1.8" stroke-linecap="round"/>
  <path d="{SPARKLE}" fill="url(#b-star)" transform="translate(2 -1) scale(.82)" transform-origin="49.85 11.85"/>"""

DEFS_C = """<defs>
    <linearGradient id="c-arc" gradientUnits="userSpaceOnUse" x1="8" y1="48" x2="52" y2="16">
      <stop offset="0" stop-color="#5CD6FF"/><stop offset=".5" stop-color="#7C4DFF"/><stop offset="1" stop-color="#E066FF"/>
    </linearGradient>
    <linearGradient id="c-rim" gradientUnits="userSpaceOnUse" x1="34" y1="40" x2="56" y2="40">
      <stop offset="0" stop-color="#2B59FF"/><stop offset="1" stop-color="#5CD6FF"/>
    </linearGradient>
    <radialGradient id="c-ball" cx=".38" cy=".32" r=".85">
      <stop offset="0" stop-color="#FFE9B8"/><stop offset=".55" stop-color="#FFC247"/><stop offset="1" stop-color="#E08A00"/>
    </radialGradient>
    <linearGradient id="c-star" x1="0" y1="1" x2="1" y2="0">
      <stop offset="0" stop-color="#DFF9FF"/><stop offset=".55" stop-color="#AEEBFF"/><stop offset="1" stop-color="#6FD8FF"/>
    </linearGradient>
  </defs>"""

SYMBOL_C = f"""{DEFS_C}
  <g transform="rotate(-20 32 32)" opacity=".34">
    <ellipse cx="32" cy="32" rx="26.6" ry="10.4" fill="none" stroke="#7C4DFF" stroke-width="1.3"/>
  </g>
  <path d="M10 47C19 15 35 9 45 33" fill="none" stroke="url(#c-arc)" stroke-width="3.6" stroke-linecap="round" stroke-dasharray="0.1 7"/>
  <circle cx="26.5" cy="16.5" r="4" fill="url(#c-ball)" stroke="#060814" stroke-opacity=".25"/>
  <circle cx="25.2" cy="15.1" r="1.1" fill="#FFFFFF" opacity=".85"/>
  <ellipse cx="45" cy="40" rx="11" ry="4" fill="#060814" fill-opacity=".38"/>
  <ellipse cx="45" cy="40" rx="11" ry="4" fill="none" stroke="url(#c-rim)" stroke-width="3"/>
  <path d="{SPARKLE}" fill="url(#c-star)" transform="translate(3.5 -2.5) scale(.78)" transform-origin="49.85 11.85"/>"""

SYMBOLS = {
    "a-orbita": SYMBOL_A,
    "a-orbita-light": SYMBOL_A_LIGHT,
    "b-aros": SYMBOL_B,
    "c-parabola": SYMBOL_C,
}


def symbol_svg(name: str, inner: str) -> str:
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" '
        f'role="img" aria-label="ShotCoach proposal {name}">\n  {inner}\n</svg>\n'
    )


def app_icon_svg(name: str, inner: str) -> str:
    # Unique gradient ids per file so the board can inline several icons.
    prefixed = inner.replace('id="a-', 'id="i-').replace('id="b-', 'id="i-').replace('id="c-', 'id="i-')
    prefixed = (
        prefixed.replace("url(#a-", "url(#i-").replace("url(#b-", "url(#i-").replace("url(#c-", "url(#i-")
    )
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512" role="img" aria-label="ShotCoach app icon proposal {name}">
  <defs>
    <radialGradient id="i-bg" cx="0.34" cy="0.28" r="0.95">
      <stop offset="0" stop-color="#21256E"/><stop offset="0.55" stop-color="#11163E"/><stop offset="1" stop-color="#090C22"/>
    </radialGradient>
  </defs>
  <rect x="12" y="12" width="488" height="488" rx="128" fill="url(#i-bg)" stroke="#3A56A8" stroke-opacity="0.5" stroke-width="7.2"/>
  <g transform="translate(38.4 38.4) scale(6.8)">
  {prefixed}
  </g>
</svg>
"""


def main() -> None:
    written = 0
    for name, inner in SYMBOLS.items():
        (ROOT / "symbols" / f"shotcoach-{name}-symbol.svg").write_text(
            symbol_svg(name, inner), encoding="utf-8"
        )
        written += 1
        if name.endswith("-light"):
            continue  # light symbols have no dark-tile app icon
        (ROOT / "app-icons" / f"shotcoach-{name}-app-icon.svg").write_text(
            app_icon_svg(name, inner), encoding="utf-8"
        )
        written += 1
    print(f"wrote {written} SVGs to {ROOT}")


if __name__ == "__main__":
    main()
