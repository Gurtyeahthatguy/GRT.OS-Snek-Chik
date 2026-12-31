# GRT OS — Snek & Chik

Two Debian-based live distributions built from **one source tree** and **two build profiles**.

Status: **0.1.0**, the first release: [what is in it, and its known limits](docs/RELEASE-0.1.0.md).
Both systems build, boot, install and are tested on every image
by four scripts that boot it in a virtual machine:

- **test-iso**: the boot menu and the self test on a running system (more than ninety checks
  on each): default-deny firewall in both directions, no listening
  services, kernel hardening, AppArmor, amnesiac boot.
- **test-install**: the installer writes the system to an empty disk (Chik encrypted with
  LUKS2, Snek plain), and the disk then boots alone under UEFI with Secure Boot enforcing,
  through Debian's signed shim, to a login with the account that was asked for.
- **test-confinement**: the ten GRT programs installed from the medium and run in a desktop
  session under their AppArmor profiles, in enforce mode, with every denial listed.
- **test-catalog**: every program the installer offers (eighteen on Snek, seventeen on Chik)
  installs offline from the medium, and no service fails for it; DNS over TLS, the VPN and its
  kill switch measured on the wire.

Plus **test-persistence** (encrypted persistence made by the installer on the stick the system
started from, across three boots) and a reproducibility check (two builds of one commit give
the same image).

What exists: the installer, one engine with a GTK 4 window and a command line, for programs,
DNS, VPN, persistence and installation to disk; the GRT programs at 1.0.0 on the medium, each
confined; the branding. Not yet: signed checksums, and tests on many real computers. See
[docs/ROADMAP.md](docs/ROADMAP.md) and [docs/BETA-TESTING.md](docs/BETA-TESTING.md).

| | **GRT Snek OS** | **GRT Chik OS** |
|---|---|---|
| For | Daily driver with privacy defaults | Hardened workstation, opsec first |
| Gaming | Yes, in an isolated Flatpak context | No. Not a setting, not present |
| Proprietary GPU drivers | Optional, explicit choice | Never installed |
| Priority order | Security > OpSec > Gaming > Ease > Light | Security > OpSec > Ease > Light |
| Unprivileged user namespaces | Enabled (Flatpak needs them) | Disabled |
| Browsers offered | Firefox · Tor Browser · Mullvad Browser · Brave | Firefox (hardened) · Tor Browser · Mullvad Browser |
| Persistence | Live-first, optional LUKS | Live-first, optional LUKS, harder warnings |
| RAM wipe on shutdown | No | Yes |
| GRT suite | On the medium, installed per program when chosen | On the medium, installed per program when chosen |
| DNS | The network's, or DNS over TLS when chosen | None until chosen; DNS over TLS or through the VPN |
| VPN | WireGuard file from any provider, kill switch on by default | Same, kill switch mandatory |
| Antivirus offered | GRT Sentry · ClamAV · ClamTk | GRT Sentry · ClamAV · ClamTk |
| Licence (own components) | MIT | MIT |

Neither is Tails. Neither aims at anonymity against a state-level adversary.
Chik gets closer than Snek, but if that is your threat model, use Tails or Qubes.
This sentence stays in both READMEs.

## Why one tree

The hard part of a distribution is not the first ISO, it is the fourteenth month.
Every Debian CVE, point release and broken driver becomes yours — once per distribution.

Two separate projects means paying that twice. One tree with two profiles means paying it
about 1.2 times: shared hardening, shared installer, shared suite integration, and a small
per-profile delta. **Any change that cannot be expressed as a profile delta does not belong
in this project.**

## Layout

```
grt-os/
├── LICENSE                       MIT — see docs/LICENSING.md for scope
├── SECURITY.md                   how to report a vulnerability, and how to check a download
├── build.sh                      ./build.sh snek | ./build.sh chik
├── common/                       everything both systems share
│   ├── package-lists/            hand-curated base
│   ├── includes.chroot/          hardening, sysctl, AppArmor, NetworkManager
│   └── hooks/                    build-time scripts
├── profiles/
│   ├── snek/                     gaming context, driver choice, Flatpak overrides
│   └── chik/                     stricter sysctl, module blacklist, no plaintext DNS
├── installer/                    one core, one window, two binaries — one per system
│   └── manifests/software.yaml   what the installer offers: browsers, VPN providers,
│                                 the suite, antivirus, tools, gaming
├── packages/                     the few files GRT wraps around programs that are
│   └── third-party.lock          neither GRT's nor Debian's — Tor Browser, Mullvad
│                                 Browser, Brave — each pinned by sha256
├── assets/                       the two systems' logos, as drawn
├── scripts/                      fetching, checking, and the tests that boot an image
└── docs/
    ├── RELEASE-0.1.0.md          the first release: what is in it, and its known limits
    ├── BETA-TESTING.md           the complete list for the first testers
    ├── PRIORITIES.md             the tie-breaker list and its trade-offs
    ├── ARCHITECTURE.md           how the profiles differ, and why
    ├── INSTALLER.md              custom installer design
    ├── GRT-INTEGRATION.md        suite and product-line integration
    ├── BRANDING.md               every image these systems show, and how to change it
    ├── LICENSING.md              what MIT covers and what it does not
    ├── ROADMAP.md                phased plan, and where the profiles fork
    └── MAINTENANCE.md            who is on duty, and the twelve-month checkpoint
```

## Documents

- [GRT Snek OS design](GRT%20Snek%20OS/DESIGN.md)
- [GRT Chik OS design](GRT%20Chik%20OS/DESIGN.md)
- [Shared architecture](docs/ARCHITECTURE.md)
- [Security](SECURITY.md) · [Beta testing](docs/BETA-TESTING.md) · [Roadmap](docs/ROADMAP.md) · [Maintenance](docs/MAINTENANCE.md) · [Priorities](docs/PRIORITIES.md) · [Installer](docs/INSTALLER.md) · [GRT integration](docs/GRT-INTEGRATION.md) · [Branding](docs/BRANDING.md) · [Licensing](docs/LICENSING.md)

## Maintenance

Owned by the GRT Project. Release owner: GRT Project. Weekly on-duty rota, minimum two
people able to build and sign a release, twelve-month checkpoint — see
[MAINTENANCE.md](docs/MAINTENANCE.md).

## Open decisions

- Names on the rota, the security contact (who answers GitHub's private reports), and the installer owner
- Release cadence: follow Debian point releases, or independent
- Whether Chik ships a hardened Firefox profile or leaves Firefox stock
- Before writing code: does Bazzite already cover Snek, and Kicksecure already cover Chik?
  If so, contributing the GRT suite and a hardening profile upstream delivers more than
  maintaining two distributions.
