# GRT suite and product-line integration

The suite ships as Debian packages in a flat apt repository on the medium itself. No custom
repository to host, no signing infrastructure, and nothing installed until someone asks for it.

Ten programs, all at 0.1.1, all published as releases of their own repositories:

| Module | Purpose | State | Snek | Chik |
|---|---|---|---|---|
| GRT Read | PDF reading and editing | available | optional | optional |
| GRT Graphs | Diagrams and node graphs | available | optional | optional |
| GRT Slides | Presentations | available | optional | optional |
| GRT Paper | Word processing | available | optional | optional |
| GRT Notes | Notes and notebooks | available | optional | optional |
| GRT Dates | Calendar and tasks | available | optional | optional |
| GRT Grid | Spreadsheets | available | optional | optional |
| GRT Tables | Databases | available | optional | optional |
| **GRT Bible** | Offline reading and study of the texts | available | optional | optional |
| **GRT Sentry** | On-demand antivirus and system monitor | available | optional | optional |

Nothing here is "preinstalled". **Every application is an individual choice in the installer**,
never a bundle — see [INSTALLER.md](INSTALLER.md). Modules that are not ready are listed in red
and cannot be selected; the state lives in `installer/manifests/software.yaml`, and a build hook
fails the build if the manifest claims a package the ISO does not carry.

Packaging: the suite is Tauri and its bundler already emits `.deb`, published on the
GRT.Office release. `scripts/fetch-grt-packages.sh` downloads them and **refuses to continue if
a checksum does not match the release's SHA256SUMS** — these go inside an image that claims to
be verifiable, so taking them on trust would break that claim at the first step.

They are **not** put in `config/packages.chroot/`, which would install them. They are staged as
files and turned into a flat apt repository on the medium at `/usr/share/grt/pool`, together
with every Debian package they depend on. The system therefore ships with no GRT program
installed and can still install any of them later, offline, behind a default-deny firewall.

GRT Assistant is **not part of these systems**, and the installer does not mention it. It does
not exist yet: there is no release, so there would be nothing to install and nothing to
confine. When it ships it will be a post-install download rather than an ISO package — a
quantized 8B model is roughly 5 GB and would dominate the image — and it will be added here
then, not before.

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
