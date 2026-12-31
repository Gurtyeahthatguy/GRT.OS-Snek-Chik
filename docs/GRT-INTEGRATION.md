# GRT suite and product-line integration

The suite ships as Debian packages in a flat apt repository on the medium itself. No custom
repository to host, no signing infrastructure, and nothing installed until someone asks for it.

Ten programs, all at 1.0.0, each from the release of its own repository and pinned in
`packages/grt.lock` by version, commit and sha256:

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
GRT.Office release. `scripts/fetch-grt-packages.sh` downloads them, or copies them from a folder
given with `--from`, and **refuses a file that is not the one pinned in `packages/grt.lock`**; the
build checks again, and refuses a package the lock does not name. These go inside an image that
claims to be verifiable, so taking them on trust would break that claim at the first step.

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

**Not built: ephemeral mode following the session.** The suite has an ephemeral mode — a module
started with `--ephemeral` keeps nothing — and the design is for the OS to start every module that
way when it boots live with no persistence, with the option greyed out and explained. Neither half
exists yet: no module looks at the session, and the menu entries the packages install start the
modules without the flag. On a live boot with no persistence the home directory is in RAM and is
gone at power-off anyway, so nothing survives either way; the difference only matters once
persistence is on.

**Where the programs write.** Each program keeps its settings and state under its own Tauri
identifier — `~/.config/org.grt.<name>`, `~/.local/share/org.grt.<name>`, `~/.cache/org.grt.<name>`.
The two that keep documents of their own, GRT Notes and GRT Dates, use a `GRT Notes` or
`GRT Calendar` folder inside Documents, or in the home directory where no Documents folder is
configured — which is the live system as it boots, since it ships no xdg-user-dirs. Anything else
a program opens or saves, it reaches through Documents and Downloads, under whatever name the
desktop's language gives them. That is enforced rather than described: it is what each program's
AppArmor profile allows, and nothing else in the home is writable to it.

**AppArmor profiles ship with the programs**, not with the OS. Each `.deb` installs
`/etc/apparmor.d/usr.bin.<name>` and its postinst loads it, so the confinement arrives with the
code it describes, and `scripts/check-pool-confinement.sh` refuses to build an image whose
packages would not do that. A module that gains a network feature must gain it in its profile
too, visibly, in a diff.

That check reads the ten GRT releases and only those. The other programs on the medium are not
GRT's and are not confined by GRT: Firefox, Tor Browser, Mullvad Browser and Brave each rely on
their own sandbox, and Brave's own AppArmor profile is `flags=(unconfined)` — it exists to allow
user namespaces, not to confine anything. ClamAV, KeePassXC and Metadata Cleaner carry whatever
Debian ships for them; freshclam, measured in a booted image, runs under Debian's profile for it
in enforce mode. Saying which of them AppArmor confines is the point: a page that implied all of
them were would be worth less than one that says none of this group is.

Whether the programs work under those profiles is a separate question, and it is answered by
`scripts/test-confinement.py`: it installs all ten in a booted image, launches each, and asks the
kernel for the running process's label. In 0.1.2, and again in 0.5.0 on beta 5, all ten run as
`<name> (enforce)` with nothing denied. `--packages DIR` installs newer packages over the medium's
first, and `--profiles DIR` loads their profiles. The image keeps its own copy only of a profile
that still lacks something it needs here (in 1.0.0, GRT Bible's, for the file dialog); an update of
that program leaves its new profile aside until the image is built again. In 0.1.1, the first release whose packages loaded their profiles at all, none of them
started.

**Metadata.** GRT Read rebuilds the files it saves and clears their metadata. There is no
system-wide switch for this, on either system.

**GRT Settings: the permissions page.** `grt-settings` (installer/settings) shows, on both systems,
what each installed GRT program may do (read from its AppArmor profile: network or none, the
folders it may save in, Sentry's reads and quarantine), every exception of the firewall with the
reason its file gives, the camera and the microphone, and on Snek every Flatpak program's
permissions. It changes only the microphone; network exceptions are changed in GRT Software,
Flatpak permissions in Flatseal, AppArmor profiles never from a window.

**Not built: suite-wide behaviour in GRT Settings.** The design also calls for ephemeral mode,
metadata stripping and the document folder in one place, so that ten programs are not configured
one by one. That needs the programs to read a shared setting, which is GRT Suite work; each
program still has its own settings.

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
