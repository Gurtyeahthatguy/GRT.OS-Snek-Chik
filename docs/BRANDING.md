# Every image these systems show, and how to change it

What a person actually sees, in the order they meet it. Each entry says where
the file lives, what renders it, and what it costs to replace. Everything here
was read out of a built image rather than from the configuration that was meant
to produce it — twice now that difference has been the whole story.

## 1. The boot screen

One file: `common/bootloaders/splash.svg`.

live-build rasterises it into both screens it needs, with `rsvg-convert` inside
the chroot:

| Where it lands in the ISO | Size | Shown by |
|---|---|---|
| `/isolinux/splash.png` | 640×480 | syslinux, BIOS boot |
| `/boot/grub/splash.png` | 800×600 | grub, UEFI boot |

It is one file for both systems because live-build substitutes tokens before
rendering, and `@LB_ISO_APPLICATION@` is what `auto/config` passes as the ISO
application name: "GRT Snek OS" in one image, "GRT Chik OS" in the other. The
date tokens come from `SOURCE_DATE_EPOCH`, so the screen is the same bytes on
every rebuild of a commit.

**Keep the artwork in the upper half.** grub draws its menu from 52% down and
syslinux starts its own at about the same line. Anything below that is artwork
with a boot menu written across it.

`build.sh` stages `common/bootloaders/` and then `profiles/<name>/bootloaders/`
over it, so a profile can replace the file outright if the two systems ever
need different boot screens.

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

## 3. The desktop

`common/includes.chroot/usr/share/backgrounds/grt/gadsden.png`, 1920×1280.

Named three times in
`common/includes.chroot/etc/xdg/xfce4/xfconf/xfce-perchannel-xml/xfce4-desktop.xml`.
Rename the file and change all three, or the desktop comes up grey.

## 4. The installer's icon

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

## 5. The ten programs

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

## 6. GRT Bible on Android

`src-tauri/gen/android/app/src/main/res/`, five densities (`mipmap-mdpi`
through `mipmap-xxxhdpi`), three files each — `ic_launcher.png`,
`ic_launcher_round.png`, `ic_launcher_foreground.png` — plus
`mipmap-anydpi-v26/` for the adaptive icon. Regenerated from the same master.

## 7. Everything else

`adwaita-icon-theme` and `hicolor-icon-theme`: the thousands of folder, device
and button icons. They are Debian's and repainting them one by one is not work
worth doing. If the look has to change, ship a theme under
`usr/share/icons/GRT/` and point the XFCE settings at it, or install a theme
package and name it — either way it is one decision, not a thousand files.
