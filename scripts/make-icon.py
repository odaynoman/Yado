"""Draws the Yado Notch app icon.

Run:  python scripts/make-icon.py            -> writes icons/source.png (1024 px)
Then: npx tauri icon src-tauri/icons/source.png   (regenerates every size)

A blue tile with a dark notch hanging from the top edge and one light
indicator: no effects, so it holds up at 16 px on dark and light taskbars.
"""
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

SIZE = 1024
SCALE = 4  # draw big, then shrink for clean edges
TOP, BOTTOM = (0x4F, 0x8D, 0xFF), (0x2A, 0x5C, 0xE6)
INK = (0x0B, 0x10, 0x1E)
WHITE = (255, 255, 255)


def tile_mask(s: int) -> Image.Image:
    """A squircle (superellipse) filling the canvas with a small margin."""
    m = Image.new("L", (s, s), 0)
    px = m.load()
    half = s * 0.5 * 0.94
    c = s / 2
    n = 5.0
    for y in range(s):
        dy = abs(y + 0.5 - c) / half
        for x in range(s):
            dx = abs(x + 0.5 - c) / half
            if dx**n + dy**n <= 1:
                px[x, y] = 255
    return m


def notch_mask(s: int) -> Image.Image:
    m = Image.new("L", (s, s), 0)
    d = ImageDraw.Draw(m)
    k = s / 1024
    top = s / 2 - s * 0.5 * 0.94  # top edge of the tile
    cx = s / 2
    half_w, h, r, fl = 150 * k, 262 * k, 150 * k, 46 * k
    # body: flat top, fully rounded bottom
    d.rectangle([cx - half_w, top, cx + half_w, top + h - r], fill=255)
    d.pieslice([cx - half_w, top + h - 2 * r, cx + half_w, top + h], 0, 180, fill=255)
    d.rectangle([cx - half_w, top + h - 2 * r, cx + half_w, top + h - r], fill=255)
    # shoulders: concave flares that melt into the top edge
    for sign in (-1, 1):
        x0 = cx + sign * half_w
        sq = [min(x0, x0 + sign * fl), top, max(x0, x0 + sign * fl), top + fl]
        d.rectangle(sq, fill=255)
        cut = [x0 + sign * fl - fl, top + fl - fl, x0 + sign * fl + fl, top + fl + fl]
        d.ellipse(cut, fill=0)
    return m


def draw() -> Image.Image:
    s = SIZE * SCALE
    tile = tile_mask(s)
    grad = Image.new("RGB", (s, s))
    gd = ImageDraw.Draw(grad)
    for y in range(s):
        t = y / (s - 1)
        gd.line([(0, y), (s, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(TOP, BOTTOM)))
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    img.paste(grad, (0, 0), tile)
    notch = ImageChops.multiply(notch_mask(s), tile)  # never spills past the tile
    img.paste(Image.new("RGB", (s, s), INK), (0, 0), notch)
    # the indicator: a small light pill in the notch
    k = s / 1024
    cx, cy = s / 2, s / 2 - s * 0.5 * 0.94 + 150 * k
    ImageDraw.Draw(img).rounded_rectangle(
        [cx - 62 * k, cy - 19 * k, cx + 62 * k, cy + 19 * k], radius=19 * k, fill=WHITE
    )
    return img.resize((SIZE, SIZE), Image.LANCZOS)


if __name__ == "__main__":
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent.parent / "src-tauri/icons/source.png"
    draw().save(out)
    print("wrote", out)
