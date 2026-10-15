# GRT OS — Snek & Chik

Two Debian-based live distributions built from **one source tree** and **two build profiles**.

Status: **both systems build and boot.** Chik passes its own self test 38/38 and
Snek 33/33 on a running system — default-deny firewall in both directions, no listening
services, kernel hardening applied, AppArmor enforcing 39 of 45 profiles with
none in complain, amnesiac boot — with the Secure Boot chain intact from Debian's
signed shim through to a running XFCE desktop. The profile delta is verified on
booted images, not asserted: Snek runs with `unprivileged_userns_clone=1`,
`ptrace_scope=1` and `mitigations=auto`; Chik with `0`, `2` and `mitigations=auto,nosmt`
plus lockdown, module signature enforcement and the IOMMU parameters.

Not yet built: the installer (`installer/` holds its manifest and no code), the
GRT `.deb` packages, branding, and reproducible CI. See [docs/ROADMAP.md](docs/ROADMAP.md).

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
- [Beta testing](docs/BETA-TESTING.md) · [Roadmap](docs/ROADMAP.md) · [Maintenance](docs/MAINTENANCE.md) · [Priorities](docs/PRIORITIES.md) · [Installer](docs/INSTALLER.md) · [GRT integration](docs/GRT-INTEGRATION.md) · [Branding](docs/BRANDING.md) · [Licensing](docs/LICENSING.md)

## Maintenance

Owned by the GRT Project. Release owner: GRT Project. Weekly on-duty rota, minimum two
people able to build and sign a release, twelve-month checkpoint — see
[MAINTENANCE.md](docs/MAINTENANCE.md).

## Open decisions

- Names on the rota, the security contact, and the installer owner
- Release cadence: follow Debian point releases, or independent
- Whether Chik ships a hardened Firefox profile or leaves Firefox stock
- Before writing code: does Bazzite already cover Snek, and Kicksecure already cover Chik?
  If so, contributing the GRT suite and a hardening profile upstream delivers more than
  maintaining two distributions.
