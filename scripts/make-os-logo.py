#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
#
#   ./scripts/make-os-logo.py --clean RAW.png snek|chik    once, per artwork
#   ./scripts/make-os-logo.py                              regenerates everything
#
# The logo of each system — the one the artwork was drawn as — and every file
# the image needs it in.
#
# `--clean` takes the artwork as it arrives, on white, in whatever format the
# drawing program saved (the first two were WebP named .png), and writes the
# master this repository keeps: assets/logo-<profile>.png, 540x540, RGBA, the
# white gone and no metadata at all. Both logos are a circle filling the square,
# so the cut is an anti-aliased circle and not a guess about which white is
# background — the snake and the word "Snek" are white too, and a rule like
# "white becomes transparent" would have eaten them.
#
# With no arguments it regenerates, from those masters, everything the images
# ship: the icon theme, /usr/share/pixmaps, the boot screen and the login
# screen's background. Nothing in the
# build runs this: run it, look at the result, commit the masters and what it
# wrote.
import base64
import io
import os
import sys
from PIL import Image

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PROFILES = ("snek", "chik")
SIZES = [16, 22, 24, 32, 48, 64, 128, 256]
# The name the icon theme knows it by, on both systems: code and desktop files
# can name one icon without knowing which system they are on.
NAME = "grt-os"


def master(profile):
    return os.path.join(ROOT, "assets", f"logo-{profile}.png")


def save_png(im, path):
    """A PNG with nothing in it but the picture.

    No text chunks, no timestamp, no colour profile: this goes into an image
    that has to build to the same bytes twice, and Pillow would otherwise be
    free to write what it liked. `optimize` is deterministic — the same input
    gives the same deflate stream.
    """
    os.makedirs(os.path.dirname(path), exist_ok=True)
    out = Image.new("RGBA", im.size)
    out.paste(im)
    out.save(path, "PNG", optimize=True)


def clean(raw_path, profile):
    """The artwork, on white, with the white taken off its corners."""
    im = Image.open(raw_path).convert("RGBA")
    w, h = im.size
    if w != h:
        raise SystemExit(f"{raw_path} is {w}x{h}; the logo is drawn in a square")

    # The circle is inscribed in the square: measured on both, the content
    # reaches 269-270 px from the centre of a 540 px image. Drawn four times
    # over and shrunk, so the rim is smooth rather than a staircase.
    ss = 4
    mask = Image.new("L", (w * ss, h * ss), 0)
    from PIL import ImageDraw
    ImageDraw.Draw(mask).ellipse([0, 0, w * ss - 1, h * ss - 1], fill=255)
    mask = mask.resize((w, h), Image.LANCZOS)

    src = im.load()
    msk = mask.load()
    out = Image.new("RGBA", (w, h))
    px = out.load()
    for y in range(h):
        for x in range(w):
            a = msk[x, y]
            if a == 0:
                continue
            r, g, b, _ = src[x, y]
            if a < 255:
                # This pixel is part the drawing and part the white behind it:
                # the drawing program blended them. Undo that blend with the
                # coverage the mask gives, or the logo keeps a white rim that
                # shows up on every dark background it is ever put on.
                f = a / 255
                r = min(255, max(0, round((r - 255 * (1 - f)) / f)))
                g = min(255, max(0, round((g - 255 * (1 - f)) / f)))
                b = min(255, max(0, round((b - 255 * (1 - f)) / f)))
            px[x, y] = (r, g, b, a)
    save_png(out, master(profile))
    print(f"wrote {os.path.relpath(master(profile), ROOT)} ({w}x{h}, white removed, no metadata)")


def icons(profile):
    im = Image.open(master(profile)).convert("RGBA")
    base = os.path.join(ROOT, "profiles", profile, "includes.chroot/usr/share")
    for s in SIZES:
        save_png(im.resize((s, s), Image.LANCZOS),
                 os.path.join(base, f"icons/hicolor/{s}x{s}/apps/{NAME}.png"))
    # Where a program that does not read an icon theme looks for it, and what
    # LOGO= in /etc/os-release points at.
    save_png(im.resize((128, 128), Image.LANCZOS), os.path.join(base, f"pixmaps/{NAME}.png"))
    print(f"{profile}: {len(SIZES)} icon sizes and a pixmap")


SPLASH = '''<?xml version="1.0" encoding="UTF-8"?>
<!-- SPDX-License-Identifier: MIT

     The boot screen of GRT {title} OS. Written by scripts/make-os-logo.py from
     assets/logo-{profile}.png: do not edit it by hand, edit the script, which
     writes both systems' screens from one template so they cannot drift.

     live-build rasterises it into both sizes it needs — 640x480 for isolinux
     and 800x600 for grub — and substitutes the tokens first.
     @LB_ISO_APPLICATION@ is the ISO application name auto/config passes, and
     the date comes from SOURCE_DATE_EPOCH, so a rebuild of a commit draws the
     same screen.

     Everything stays in the upper half on purpose: grub's menu is drawn from
     52% down and isolinux starts its own around the same line. Art below that
     is art with a boot menu written across it.

     The logo is embedded rather than referenced: live-build renders this file
     on its own, with no directory of assets beside it. -->
<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600" viewBox="0 0 800 600">
  <rect width="800" height="600" fill="#000000"/>
  <rect x="24" y="24" width="752" height="552" fill="none" stroke="#8a6d00" stroke-width="2"/>

  <image x="320" y="26" width="160" height="160"
         xlink:href="data:image/png;base64,{logo}"
         xmlns:xlink="http://www.w3.org/1999/xlink"/>

  <!-- UnifrakturMaguntia: the Old English blackletter GRT is written in,
       installed in the image at /usr/share/fonts/truetype/grt-blackletter,
       which is where rsvg-convert finds it when live-build renders this. -->
  <text x="400" y="244" text-anchor="middle" fill="#ffcc00"
        font-family="UnifrakturMaguntia" font-size="62">@LB_ISO_APPLICATION@</text>

  <line x1="260" y1="266" x2="540" y2="266" stroke="#ffcc00" stroke-width="2"/>

  <text x="400" y="296" text-anchor="middle" fill="#8a6d00"
        font-family="DejaVu Sans" font-size="16">live system — nothing is installed until you ask it to be — @YEAR@-@MONTH@-@DAY@</text>
</svg>
'''


def splash(profile):
    im = Image.open(master(profile)).convert("RGBA").resize((320, 320), Image.LANCZOS)
    buf = io.BytesIO()
    # Through the same writer as every other file here, so the bytes embedded
    # are the bytes a rebuild embeds.
    flat = Image.new("RGBA", im.size)
    flat.paste(im)
    flat.save(buf, "PNG", optimize=True)
    path = os.path.join(ROOT, "profiles", profile, "bootloaders/splash.svg")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as f:
        f.write(SPLASH.format(title=profile.capitalize(), profile=profile,
                              logo=base64.b64encode(buf.getvalue()).decode()))
    print(f"{profile}: boot screen, logo embedded ({len(buf.getvalue()) // 1024} KiB)")


def greeter(profile):
    """The login screen's background: the logo on black.

    The greeter has no logo of its own — lightdm-gtk-greeter takes a background
    and nothing else — so the logo is drawn into one.

    Near the top, not merely above centre: the greeter's login box covers the
    middle fifth of the screen, and a photograph of the first installed system
    showed it sitting across the bottom of the logo. At 5% down, the logo ends
    a third of the way down the screen and the box starts below it. The greeter
    scales the background to cover, which preserves the vertical fraction on
    every aspect ratio, so that holds on a 4:3 screen as well as a 16:9 one.

    The live session logs in by itself and never shows this. An installed
    system shows it at every boot.
    """
    w, h = 1920, 1080
    bg = Image.new("RGBA", (w, h), (13, 13, 13, 255))
    logo = Image.open(master(profile)).convert("RGBA").resize((300, 300), Image.LANCZOS)
    bg.alpha_composite(logo, ((w - 300) // 2, int(h * 0.05)))
    path = os.path.join(ROOT, "profiles", profile,
                        "includes.chroot/usr/share/backgrounds/grt/login.png")
    save_png(bg, path)
    print(f"{profile}: login background {w}x{h}")


def main():
    args = sys.argv[1:]
    if args and args[0] == "--clean":
        if len(args) != 3 or args[2] not in PROFILES:
            raise SystemExit("usage: make-os-logo.py --clean RAW.png snek|chik")
        clean(args[1], args[2])
        args = []
    if args:
        raise SystemExit(__doc__ or "usage: make-os-logo.py [--clean RAW.png snek|chik]")
    for p in PROFILES:
        if not os.path.exists(master(p)):
            print(f"no master for {p}; skipping", file=sys.stderr)
            continue
        icons(p)
        splash(p)
        greeter(p)


if __name__ == "__main__":
    main()
