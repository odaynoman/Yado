"""Draws the README's buttons and badges, so they never depend on a service.

    python scripts/badges.py           writes docs/img/badges/*.svg
    python scripts/badges.py --check   fails if they are out of date

Run it after changing the version; the release build checks it.
"""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "img" / "badges"
VERSION = json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text("utf-8"))["version"]
FONT = "font-family='Segoe UI,Helvetica,Arial,sans-serif'"


def button(text: str, width: int, fill: str) -> str:
    return (
        f"<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='40' role='img' aria-label='{text}'>"
        f"<rect width='{width}' height='40' rx='10' fill='{fill}'/>"
        f"<text x='{width / 2:g}' y='25.5' fill='#fff' font-size='15' font-weight='600' "
        f"text-anchor='middle' {FONT}>{text}</text></svg>\n"
    )


def badge(label: str, value: str, left: int, right: int, fill: str) -> str:
    width = left + right
    return (
        f"<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='22' role='img' aria-label='{label}: {value}'>"
        f"<clipPath id='r'><rect width='{width}' height='22' rx='5'/></clipPath><g clip-path='url(#r)'>"
        f"<rect width='{left}' height='22' fill='#4a4d52'/><rect x='{left}' width='{right}' height='22' fill='{fill}'/></g>"
        f"<g fill='#fff' font-size='12' text-anchor='middle' {FONT}>"
        f"<text x='{left / 2:g}' y='15.3'>{label}</text>"
        f"<text x='{left + right / 2:g}' y='15.3' font-weight='600'>{value}</text></g></svg>\n"
    )


FILES = {
    "download.svg": button("Download for Windows", 200, "#2f63e0"),
    "try.svg": button("Try it in your browser", 190, "#3d4046"),
    "version.svg": badge("version", VERSION, 56, 50, "#2f63e0"),
    "windows.svg": badge("Windows", "10 and 11", 62, 70, "#0067b8"),
    "license.svg": badge("license", "MIT", 54, 38, "#1c7c43"),
}

stale = []
for name, svg in FILES.items():
    path = OUT / name
    if "--check" in sys.argv:
        if not path.exists() or path.read_text("utf-8") != svg:
            stale.append(name)
    else:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(svg, "utf-8", newline="\n")
if stale:
    sys.exit(f"Out of date: {', '.join(stale)}. Run python scripts/badges.py")
