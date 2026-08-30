# GRT suite and product-line integration

The suite ships preinstalled as AppImages on both systems — no custom repository, no packaging
maintenance, no signing infrastructure.

| Module | Purpose | State | Snek | Chik |
|---|---|---|---|---|
| GRT Read | PDF reading and editing | available | optional | optional |
| GRT Graphs | Diagrams and node graphs | available | optional | optional |
| GRT Slides | Presentations | available | optional | optional |
| GRT Paper | Word processing | available | optional | optional |
| GRT Notes / Dates | Notes and calendar | **not ready** | — | — |
| GRT Grid | Spreadsheets | **not ready** | — | — |
| GRT Tables | Database | **not ready** | — | — |
| GRT Assistant | Local offline AI | available | optional download | optional download |
| **GRT Sentry** | On-demand antivirus and system monitor | available | optional | optional |

Nothing here is "preinstalled". **Every application is an individual choice in the installer**,
never a bundle — see [INSTALLER.md](INSTALLER.md). Modules that are not ready are listed in red
and cannot be selected; the state lives in `installer/manifests/software.yaml`, and a build hook
fails the build if the manifest claims a package the ISO does not carry.

Packaging: the suite is Tauri, and the Tauri bundler already emits `.deb`. Those land in
`config/packages.chroot/`, which live-build installs at build time with **no repository and no
signing infrastructure** — the same reason the original design reached for AppImage, achieved
without a second packaging format and with AppArmor profiles that can point at real paths.

GRT Assistant stays out of both base ISOs: a quantized 8B model is roughly 5 GB and would
dominate the image. The installer offers to fetch it; on Chik the fetch happens once and the
model then runs with no network access at all, which is the whole point of a local assistant on
a hardened system.

## Why the suite fits

The suite's own principles already match the systems: no network, no telemetry, no persistent
logs, metadata stripped by default. The suite's **ephemeral mode is the same idea as the live
session** — the OS forgets on power-off, the suite forgets on close. Integrating them means
making that one behaviour instead of two.

See `GRTSUITE.md` for the suite's own design document.

## Integration points

**Ephemeral mode follows the session.** When the OS boots live with no persistence, every suite
module starts in ephemeral mode and the option to disable it is greyed out with an explanation.
When persistence exists, ephemeral mode is still the default but can be turned off per module.

**One document root.** Suite modules write only to `~/Documents/GRT` and, under persistence, to
the LUKS volume. Nothing writes outside it. This is what makes the Snek gaming sandbox's
`--nofilesystem=home` meaningful in practice.

**AppArmor profiles ship with the suite**, not with the OS. Each AppImage carries its profile;
a build hook installs and enforces them. A suite module that gains a network feature must gain
it in its profile too, visibly, in a diff.

**Metadata stripping is on by default** on both systems and cannot be silently disabled — on
Chik it cannot be disabled at all through the GUI.

**Shared theming and one settings surface.** A single GRT Settings panel covers suite-wide
behaviour (ephemeral mode, metadata stripping, default document root) so the user does not
configure seven applications separately. On Snek this panel also links to Flatseal for the
gaming sandbox.

**No account, ever.** No suite module asks for a login, a sync service, or a cloud backend on
either system. If a future GRT product needs one, it does not ship in the ISO.

**GRT Sentry is the one application with an outbound path**, and only if the user enables
VirusTotal lookups at install time. Without it Sentry is fully offline: hashing, process and
socket monitoring, offline GeoIP, integrity and autostart baselines, auth log checks. The
firewall exception is created only when the feature is enabled, so "declined VirusTotal" and
"cannot reach VirusTotal" are the same state at the packet level rather than a setting Sentry
could later flip on its own.

## Product-line rule

Anything in the GRT line may be offered in the installer only if it satisfies all four: no
network by default, no telemetry, no persistent logs, an AppArmor profile that ships with it.
A module that cannot meet these is offered as a download, never bundled.

Sentry satisfies "no network by default" because the VirusTotal client is inert until a key is
entered and the feature enabled. That is the standard every future GRT application is held to:
a network feature may exist, but it may not be the default, and enabling it must be a visible
act by the user rather than a consequence of installing.
