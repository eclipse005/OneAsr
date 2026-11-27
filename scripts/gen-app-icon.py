"""OneAsr app icon — ink Caption 1 on a white squircle (taskbar-safe).

The 1 is a stem, a top flag, and a foot that runs out as the caption line.
Coordinates are a 256 canvas, placed with a small upward nudge.

Run: python scripts/gen-app-icon.py
"""

from __future__ import annotations

import io
import struct
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parents[1] / "assets" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

INK = (17, 17, 17, 255)  # #111111
WHITE = (255, 255, 255, 255)
SIZES = [16, 24, 32, 48, 64, 128, 256]


# symbol.svg lives on a 256 canvas. This is how that canvas sits on the tile:
# scale 0.853, then a small upward nudge (optical centre).
PLACE_X = 21.38
PLACE_Y = 18.81
PLACE_SCALE = 0.853


def draw_logo(size: int) -> Image.Image:
    """Caption 1 in ink on a solid white rounded square."""
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    corner = max(2, round(size * 0.22))
    d.rounded_rectangle((0, 0, size - 1, size - 1), radius=corner, fill=WHITE)

    def at(v: float, origin: float) -> float:
        return (origin + v * PLACE_SCALE) * size / 256

    def bar(x0: float, y0: float, x1: float, y1: float, r: float) -> None:
        left, top = at(x0, PLACE_X), at(y0, PLACE_Y)
        right, bot = at(x1, PLACE_X), at(y1, PLACE_Y)
        rad = min(r * PLACE_SCALE * size / 256, (right - left) / 2, (bot - top) / 2)
        d.rounded_rectangle((left, top, right, bot), radius=max(0.0, rad), fill=INK)

    # Stem, then the flag and the foot. Overlap hides the rounded corners
    # where the three parts join, so the silhouette stays one piece.
    bar(82, 40, 128, 204, 8)
    bar(38, 40, 128, 80, 14)
    bar(38, 176, 212, 204, 14)
    return img


def png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()


def write_ico(path: Path, sizes: list[int]) -> None:
    """ICO container with PNG-compressed images (Windows Vista+)."""
    pngs = [(s, png_bytes(draw_logo(s))) for s in sizes]
    count = len(pngs)
    offset = 6 + 16 * count
    entries: list[tuple[int, int, int, int]] = []
    blobs: list[bytes] = []
    for s, data in pngs:
        w = 0 if s >= 256 else s
        h = 0 if s >= 256 else s
        entries.append((w, h, len(data), offset))
        blobs.append(data)
        offset += len(data)

    out = bytearray()
    out += struct.pack("<HHH", 0, 1, count)
    for w, h, size, off in entries:
        out += struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, size, off)
    for blob in blobs:
        out += blob
    path.write_bytes(out)


def main() -> None:
    write_ico(OUT / "app-icon.ico", SIZES)
    draw_logo(512).save(OUT / "app-icon.png", "PNG")
    draw_logo(256).save(OUT / "app-icon-256.png", "PNG")
    draw_logo(32).save(OUT / "app-icon-32.png", "PNG")
    print(f"wrote {OUT / 'app-icon.ico'} ({(OUT / 'app-icon.ico').stat().st_size} bytes)")


if __name__ == "__main__":
    main()
