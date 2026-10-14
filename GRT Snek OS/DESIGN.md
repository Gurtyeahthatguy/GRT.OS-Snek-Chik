# GRT Snek OS

A Debian-based live distribution with sane privacy and security defaults, a guided installer
that lets the user choose their browser, VPN and DNS instead of imposing them, working gaming
support isolated from the rest of the system, the GRT suite preinstalled, and low resource
usage.

**What it is not:** it is not Tails. It does not aim at strong anonymity against a state-level
adversary. Anyone who needs that should use Tails or Qubes — and the README says so plainly.
Anyone who wants the same base without the gaming concession should use
[GRT Chik OS](../GRT%20Chik%20OS/DESIGN.md).

Base system, common security defaults, build pipeline: [ARCHITECTURE.md](../docs/ARCHITECTURE.md).
Priority order: [PRIORITIES.md](../docs/PRIORITIES.md).
Installer: [INSTALLER.md](../docs/INSTALLER.md).

## Priorities

Security/Privacy → OpSec → **Gaming** → Ease of use → Lightweightness.

Gaming sitting at position 3 is the entire difference between this system and Chik. Everything
below follows from it.

## Gaming — the isolated context

**Mechanism: Flatpak with restricted permissions.** Steam and game launchers run as Flatpak
applications with permissions tightened via `flatpak override`:

| Permission | Setting | Reason |
|---|---|---|
| `--nofilesystem=home` | revoked | Steam must not see the user's documents |
| `--nofilesystem=host` | revoked | Safety net |
| Dedicated data directory | granted | Games need somewhere to live |
| Network | granted | Unavoidable. **This is where OpSec ends** |
| `--device=dri` | granted | GPU access only — never `--device=all` |
| D-Bus system interfaces | restricted | Reduce attack surface |

These overrides are kept in `profiles/snek/flatpak-overrides/` and installed where Flatpak reads
system-wide overrides, `/var/lib/flatpak/overrides/`, so the user does not have to know they
exist. Until build 0.1.0 beta 2 they were copied to a directory live-build ignores, and no image
carried them. Flathub is preconfigured in `/etc/flatpak/remotes.d/`; before that, Flatpak had
nowhere to install Steam or Flatseal from. Anyone who does want to see or change them can, through
Flatseal — **offered by the installer as a Flatpak, not preinstalled as a Debian package.**

The reason is the project's own argument turned on itself. As a `.deb`, Flatseal drags in
WebKitGTK — an entire browser engine — plus GStreamer and its codecs and GJS, because it is a
GNOME app. That does not survive the rule that every package in the list must be justified, and
it would be paid for by every user of the ISO including those who never game. As a Flatpak it
brings its own runtime inside the sandbox and adds nothing to the base system.

It also broke the first Snek build outright: the dependency chain ends at
`dictionaries-common`, whose trigger calls `aspell`, which `--apt-recommends false` leaves
uninstalled. The build failed at `dpkg --configure` with no ISO produced.

### Separation from the normal context

The gaming profile shares no session, browser, VPN or identity with normal use. The user is
told, in plain words, that they are identified while gaming. It is a banner on first launch,
not a line in a manual.

### What gaming costs the base system

Two settings are looser here than in Chik, and both are direct consequences of Flatpak:

- `kernel.unprivileged_userns_clone=1` — Flatpak's sandbox is built on unprivileged user
  namespaces, which have been a recurring source of local privilege escalation
- `kernel.yama.ptrace_scope=1` instead of 2 — the Steam overlay needs it

Neither is hidden. Both are listed in `/etc/grt-os/tradeoffs` on the installed system, which is
a plain text file the user can read.

### Known limitation — must be documented

**Proprietary GPU drivers cannot be sandboxed.** Flatpak isolates the application; the driver
runs in the host kernel. Steam in Flatpak with a proprietary driver means: application isolated,
kernel still exposed to a closed binary blob. Stating this clearly is mandatory. A sandbox that
gives a false sense of security is worse than no sandbox.

### Performance

A few percent below native, plus occasional friction with mods, third-party launchers, and
games that write outside their directory. Expect issue reports about this.

### Out of scope: kernel-level anticheat

EAC, BattlEye and similar are kernel modules with full privileges and no source. Security is
priority 1; they are incompatible with it regardless of context isolation. **This goes in the
README.** It will be the single most requested feature.

## Rejected: optional advertising

An idea was raised: let users opt into ads and share revenue with them and with the OS
creators, off by default. This must not be implemented.

1. **Advertising is telemetry.** Serving an ad requires a connection to an external server, a
   device identifier, and — to pay a user's share — an individual account tied to them. That is
   the most precise tracking system possible, at OS level rather than browser level.
2. **Opt-in does not save it.** The code that displays ads is installed on every machine
   regardless. Nobody can then claim the system does not talk to the outside.
3. **Precedent.** This is what damaged Brave's reputation with its VPN component, and Ubuntu's
   with the Amazon search integration in 2012.
4. **It is not a feature, it is founding a company.** Revenue sharing requires a legal entity,
   ad network contracts, payment processing and tax obligations.

Sustainability instead: donations, GitHub sponsors, paid support. This applies to Chik too.

## Prior art to study first

| Project | What to take from it |
|---|---|
| Tails | Live-first design, encrypted persistence, live-build usage |
| Kicksecure | Debian hardening done properly, documented rationale |
| Whonix | Network isolation architecture |
| Nobara | Gaming distro that stayed maintainable |
| Bazzite | Immutable base + Flatpak gaming — the closest existing model to Snek |

Honest question before writing code: does Bazzite already do 90% of Snek? The gap that appears
genuinely unfilled is a privacy-hardened Debian where gaming works and the installer teaches
you what you are choosing. Privacy distros ignore gaming; gaming distros ignore privacy.
