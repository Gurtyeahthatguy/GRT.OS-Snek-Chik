#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
#
#   ./scripts/make-installer-icon.py
#
# Draws the installer's icon and writes every size the image ships.
#
# The icon is in the repository as PNG because that is what the image needs,
# and the drawing is here beside it so the next person changes the shape rather
# than redrawing eight files by hand. Nothing in the build runs this: run it,
# look at the result, commit both.
#
# The shape is the common install glyph — an arrow going down into a tray —
# because a person meeting this for the first time should not have to learn
# what it means. The colours are the project's: yellow on black, after the flag
# on the desktop and the boot screen.
import os
from PIL import Image, ImageDraw

YELLOW = (255, 204, 0, 255)
DIM = (138, 109, 0, 255)
BLACK = (13, 13, 13, 255)

OUT = os.path.join(
    os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
    "common/includes.chroot/usr/share/icons/hicolor",
)
SIZES = [16, 22, 24, 32, 48, 64, 128, 256]


def draw(size=256):
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    s = size / 256

    d.rounded_rectangle([2 * s, 2 * s, 254 * s, 254 * s], radius=40 * s,
                        fill=BLACK, outline=DIM, width=max(1, int(4 * s)))
    # The arrow: stem, then head.
    d.rectangle([112 * s, 52 * s, 144 * s, 148 * s], fill=YELLOW)
    d.polygon([(84 * s, 136 * s), (172 * s, 136 * s), (128 * s, 196 * s)], fill=YELLOW)
    # The tray it arrives in: a bar with two uprights, drawn as one bracket.
    d.rectangle([68 * s, 206 * s, 188 * s, 220 * s], fill=YELLOW)
    d.rectangle([68 * s, 182 * s, 82 * s, 220 * s], fill=YELLOW)
    d.rectangle([174 * s, 182 * s, 188 * s, 220 * s], fill=YELLOW)
    return img


def main():
    master = draw(256)
    for size in SIZES:
        # Drawn at the size rather than scaled down, below 48: a 16 pixel icon
        # made by shrinking a 256 pixel one is mud.
        img = master if size == 256 else (
            master.resize((size, size), Image.LANCZOS) if size >= 48 else draw(size)
        )
        directory = os.path.join(OUT, f"{size}x{size}", "apps")
        os.makedirs(directory, exist_ok=True)
        path = os.path.join(directory, "grt-software.png")
        img.save(path, optimize=True)
        print(f"wrote {path}")


if __name__ == "__main__":
    main()
