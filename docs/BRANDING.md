# Every image these systems show, and how to change it

What a person actually sees, in the order they meet it. Each entry says where
the file lives, what renders it, and what it costs to replace. Everything here
was read out of a built image rather than from the configuration that was meant
to produce it — twice now that difference has been the whole story.

## 1. The boot screen

One file per system, written by a script: `profiles/snek/bootloaders/splash.svg`
and `profiles/chik/bootloaders/splash.svg`.

live-build rasterises it into both screens it needs, with `rsvg-convert` inside
the chroot:

| Where it lands in the ISO | Size | Shown by |
|---|---|---|
| `/isolinux/splash.png` | 640×480 | syslinux, BIOS boot |
| `/boot/grub/splash.png` | 800×600 | grub, UEFI boot |

Each carries that system's logo, embedded as a data URI rather than referenced:
live-build renders the file on its own, with no directory of assets beside it.
**Do not edit either by hand** — `scripts/make-os-logo.py` writes both from one
template, which is what keeps them from drifting now that there are two.
Rendering was checked with `rsvg-convert` at both sizes before either reached a
build.

The tokens are still substituted before rendering: `@LB_ISO_APPLICATION@` is the
ISO application name `auto/config` passes, and the date tokens come from
`SOURCE_DATE_EPOCH`, so the screen is the same bytes on every rebuild of a
commit.

**Keep the artwork in the upper half.** grub draws its menu from 52% down and
syslinux starts its own at about the same line. Anything below that is artwork
with a boot menu written across it: the logo ends at y=186 of 600 and the last
line of text at 296.

## 2. The boot menu's colours

Not an image, but it decides whether the splash is readable.

`boot/grub/theme.cfg` turns a grub **theme** on whenever `splash.png` exists,
and a theme overrides `menu_color_normal` and `menu_color_highlight` entirely.
For a long time this project set those two variables and believed the menu was
yellow; it was Debian's white on grey, on every UEFI boot, which is the only
boot Secure Boot uses.

So `common/hooks/normal/0400-persistence-menu.hook.binary` recolours the theme
itself — `boot/grub/live-theme/theme.txt` — and the syslinux menu in
`isolinux/stdmenu.cfg`, and fails the build if either file stops containing
what it expects to recolour. The three `menu_color_*` lines stay as the
fallback for an image with no splash.

The palette, such as it is: `#ffcc00` bright, `#c8a200` dim, `#8a6d00` for
rules and borders, `#0d0d0d` for black.

## 3. The system's own logo

`assets/logo-snek.png` and `assets/logo-chik.png`, 540×540 with transparency,
are the masters. They arrived as artwork on a white background, in WebP named
`.png`; `scripts/make-os-logo.py --clean RAW.png snek|chik` cut the white away
and stripped every chunk but the image — a PNG here carries `IHDR`, `IDAT` and
`IEND` and nothing else, so nothing about the machine that drew it travels into
an image that has to build to the same bytes twice.

The cut is an anti-aliased circle, not a rule about white: both logos are a
circle filling the square, and the snake and the word "Snek" are white too.
Where the circle's rim had been blended against the white behind it, the blend
is undone from the mask's coverage, or the logo would keep a white fringe on
every dark background it is put on.

Running the script with no arguments writes, for each system:

| Path in the image | What reads it |
|---|---|
| `usr/share/icons/hicolor/<size>/apps/grt-os.png`, 16–256 | every icon theme lookup |
| `usr/share/pixmaps/grt-os.png` | programs that do not read a theme |
| `usr/share/backgrounds/grt/login.png`, 1920×1080 | the login screen |
| `bootloaders/splash.svg` | the boot screen |

Both systems use the name **`grt-os`**, so a desktop file, a greeter or a line
of code names one icon without knowing which system it is on, and each image
answers with its own artwork. `/etc/os-release` says `LOGO=grt-os`, which is
what that field is for; the hook that writes it fails the build if no such icon
is installed, and the selftest checks it again on the running system.

The login screen is the one place the logo is drawn into a background rather
than named: `lightdm-gtk-greeter` takes a background and has no logo setting at
all. `common/includes.chroot/etc/lightdm/lightdm-gtk-greeter.conf.d/10-grt.conf`
points at `/usr/share/backgrounds/grt/login.png`, the same path on both systems.
The live session logs in by itself and never shows it; an installed system shows
it at every boot.

## 4. The desktop

`common/includes.chroot/usr/share/backgrounds/grt/gadsden.png`, 1920×1280.

Named three times in
`common/includes.chroot/etc/xdg/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml`.
Rename the file and change all three, or the desktop comes up grey.

It is the same on both systems, and it is a snake — Snek's emblem, on Chik's
desktop as well. Nobody has decided whether that is deliberate; it predates the
two logos. Making it per-profile is one file and three lines, whenever someone
decides.

## 5. The installer's icon

Drawn by `scripts/make-installer-icon.py` and written to
`common/includes.chroot/usr/share/icons/hicolor/<size>/apps/grt-software.png`
at 16, 22, 24, 32, 48, 64, 128 and 256. Run the script, look at the result,
commit both the script and the PNGs.

`grt-software.desktop` names it, and the window asks for it by name through
`gtk::Window::set_default_icon_name`, so the menu entry and the task bar show
the same thing.

It used to say `Icon=system-software-install`, a theme name borrowed from
Adwaita. Adwaita 48 does not carry that name, so the entry had no icon at all —
which looks like nothing, reports nothing, and is why the selftest now checks
that every `Icon=` in `/usr/share/applications` resolves to a file. Ours fail
the test; Debian's own entries are reported and not failed, since they are not
this project's to fix. One of them, `nm-connection-editor`, is in that state
today.

## 6. The ten programs

Each program carries its own set, in its own repository:

| Repository | Path |
|---|---|
| GRT Suite, eight modules | `modules/<name>/src-tauri/icons/` |
| GRT Sentry | `src-tauri/icons/` |
| GRT Bible | `src-tauri/icons/` |

Of the eighteen files in a Suite module, **five** are used by the packages this
project publishes, because they are the five listed in `tauri.conf.json`:

    icons/32x32.png  icons/128x128.png  icons/128x128@2x.png
    icons/icon.ico   icons/icon.icns

`icon.png` at 512×512 is the master; `npx tauri icon icon.png` regenerates the
rest. The `Square*Logo.png` files are Microsoft Store sizes and nothing here
uses them.

The `.deb` installs three of them, into
`usr/share/icons/hicolor/{32x32,128x128,256x256@2}/apps/<name>.png`, and the
desktop entry refers to them by name.

## 7. GRT Bible on Android

`src-tauri/gen/android/app/src/main/res/`, five densities (`mipmap-mdpi`
through `mipmap-xxxhdpi`), three files each — `ic_launcher.png`,
`ic_launcher_round.png`, `ic_launcher_foreground.png` — plus
`mipmap-anydpi-v26/` for the adaptive icon. Regenerated from the same master.

## 8. The look: icons, theme, window titles

Yellow and black everywhere, after the logos, the flag and the boot screen.
All of it is built by `common/hooks/normal/0550-grt-theme.hook.chroot` from
Debian's own packages; nothing comes from anywhere else, so the image can still
be rebuilt from the repository and the archive alone.

**Icons — `/usr/share/icons/GRT`.** Papirus, Debian's `papirus-icon-theme`,
vector throughout, recoloured. Not the package installed: that is 187 MB of five
variants and an icon for every program that exists. GRT keeps Papirus-Dark at
six sizes (16, 22, 24, 32, 48, 64, with their @2x aliases), and of the
application icons only those this system can show — the image's own menu,
autostart and panel entries, and the menu entry of every package in the pool,
read out of the packages at build time — plus the names XFCE draws its own
menus and settings with. Everything else inherits hicolor, so a program
installed later from Debian shows its own icon rather than nothing. About 22,000
icons; 3 MB compressed.

The recolouring is three rules, in the hook where it can be read:

| Kind | What it is | Becomes |
|---|---|---|
| symbolic | one colour, or the colour-scheme classes panels and toolbars use | yellow; red stays red where it means something is wrong |
| coloured | app tiles, folders, file types | saturated colours to yellow (the lightest) through gold (the darker), pure white glyphs to black, light grey bodies to yellow, dark grey tiles to gold — only near-black stays black, or a terminal's tile vanishes on a dark window |
| neutral | greys only: paper, disks, a terminal | the lightest grey is the body and turns yellow; darker greys gold; the darkest umber — never black, or the shape vanishes on a black panel |

Papirus draws highlights and shadows as white and black at low opacity; those
are left alone and not counted, or a highlight becomes "the lightest colour"
of a grey disk and the disk turns black. That happened, in the first draft.

**GTK 3 — `/usr/share/themes/GRT/gtk-3.0`.** Adwaita's dark variant, which ships
inside GTK, with yellow on the default button, focus, progress and switches. A
theme written from nothing breaks on the next GTK; this is a few dozen lines on
top of the one that will not.

Selected *text* is black on yellow. A selected row, a selected file or a
hovered menu item is yellow on deep gold (`#5c4700`) instead: those carry an
icon, the icons are yellow, and on a yellow row Thunar's home folder simply
vanished.

**GTK 4 — `/usr/share/themes/GRT/gtk-4.0`.** The same overrides on top of GTK
4's own dark theme, which GTK 4 also ships inside itself. XSettings name the
theme GRT for GTK 4 as well; without this directory GTK 4 would fall back to its
default without a word. The hook fails the build if a later libgtk-4 stops
carrying the stylesheet this one imports.

**The login screen** of an installed system uses the same theme and icons
(`/etc/lightdm/lightdm-gtk-greeter.conf.d/10-grt.conf`). Until beta 4 it named
"Adwaita-dark", which GTK 3 on trixie cannot find, and drew a white box with a
blue focus ring; the selftest now checks that both names it gives exist.

**Window frames — `/usr/share/themes/GRT/xfwm4`.** xfwm4's Default frame, which
takes its colours from the GTK theme, with the title in yellow (`#ffcc00`
active, `#8a6d00` inactive).

**GRT is written in Old English.** UnifrakturMaguntia, a textura blackletter
under the SIL Open Font License, in
`common/includes.chroot/usr/share/fonts/truetype/grt-blackletter/` with its
licence and where it came from. Old English Text MT — the face the logos were
drawn with — is Monotype's and cannot be given away inside an image;
`/etc/fonts/conf.d/60-grt-olde-english.conf` makes a request for it, or for
"Olde English", find UnifrakturMaguntia instead. It is used for every window
title — xfwm4's frames at 12 pt, and the title of every window that draws its
own bar (GTK 3 and GTK 4 header bars, the installer's included) at 13 pt — the
system's name on the boot screen and on the installer's first page. Nowhere that
has to be read quickly: menus, dialogs and documents stay on the system font.

The selftest checks each piece is there and is the one named, because a theme
that is named and missing is an error nowhere: GTK and xfwm4 fall back to their
defaults and the system simply looks like any other.

## 9. Everything else

`adwaita-icon-theme` and `hicolor-icon-theme` are still installed, as the
fallbacks GRT inherits: a program whose icon GRT does not carry shows its own,
in its own colours. Repainting those is not worth doing — the decision this
section used to describe, "ship a theme under `usr/share/icons/GRT/` and point
the XFCE settings at it", is section 8, and it was one decision, not a thousand
files.

To change the palette, change the four colours at the top of the recolouring
script in the hook (`@BLACK`, `@YELLOW`, `@GOLD`, `@UMBER`) and the handful in
the GTK stylesheet beside it, and rebuild.
