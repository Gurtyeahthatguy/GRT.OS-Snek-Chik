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

## 8. Everything else

`adwaita-icon-theme` and `hicolor-icon-theme`: the thousands of folder, device
and button icons. They are Debian's and repainting them one by one is not work
worth doing. If the look has to change, ship a theme under
`usr/share/icons/GRT/` and point the XFCE settings at it, or install a theme
package and name it — either way it is one decision, not a thousand files.
