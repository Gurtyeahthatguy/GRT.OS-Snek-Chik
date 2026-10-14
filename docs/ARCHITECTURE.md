# Shared architecture

One source tree, one hardened base, two build profiles.

```
./build.sh snek    →  grt-snek-os-<version>-amd64.iso
./build.sh chik    →  grt-chik-os-<version>-amd64.iso
```

Both run `common/`, then overlay `profiles/<name>/`. A profile may add packages, add files,
and tighten settings. **A profile may never loosen a setting from `common/`** — if Snek needs
something looser, that setting was in the wrong place and moves out of `common/` into both
profiles explicitly. This rule is what keeps Chik from silently inheriting a gaming concession.

## Common base

| Component | Choice | Reason |
|---|---|---|
| Base | Debian stable | 5 years of security updates, no telemetry, no forced snap |
| Build tool | live-build | Official Debian tooling, declarative, the stack Tails uses |
| Desktop | XFCE | Runs on 15-year-old hardware, no background service sprawl |
| Init | systemd (Debian default) | Replacing it costs more than it gains |
| Packages | APT, unmodified | No custom repository |
| Kernel | Debian kernel + hardened boot parameters | A custom kernel loses hardware compatibility and adds maintenance |

Rejected for both: Ubuntu (telemetry, snap), Arch (rolling release), custom kernel, custom
package manager or init, own repository. The GRT programs ship as `.deb` packages in a flat
apt repository on the medium itself — no signed, hosted, continuously maintained repository to
run, and nothing installed until someone chooses it.

## Common security defaults

**Network**
- Firewall default-deny, inbound *and* outbound, with explicit exceptions
- No listening services after boot. `ss -tulpn` must come back empty. No avahi, no cups
  listener, no ssh server, no bluetooth active
- MAC randomization on every connection (NetworkManager)
- Fixed generic hostname — a *random* hostname is itself a per-boot identifier
- No automatic connectivity checks phoning home
- **One program sends DNS.** systemd-resolved answers every program at 127.0.0.53, and the
  firewall lets only its user send DNS anywhere — a program asking a server of its own is
  refused and logged. A resolver chosen in the installer is DNS over TLS, strict, with the
  certificate checked against the server's name; no fallback servers; LLMNR and mDNS off.
  Snek starts with the network's resolver, Chik with none until one is chosen. See
  [INSTALLER.md](INSTALLER.md#dns) for what was measured.

**System**
- AppArmor enabled and enforcing for all profiled applications
- Boot parameters: `slab_nomerge init_on_alloc=1 init_on_free=1 mitigations=auto
  randomize_kstack_offset=1 vsyscall=none`
- `kernel.kptr_restrict=2`, `kernel.dmesg_restrict=1`, `kernel.unprivileged_bpf_disabled=1`,
  `net.core.bpf_jit_harden=2`
- Minimal hand-written package list — every installed package is code running on the user's
  machine and must be justified
- No telemetry anywhere in the base system

**Live-first with optional encrypted persistence**
Default: nothing is written to disk. Power off and the session never existed. Persistence is a
LUKS volume the user creates explicitly. This mirrors the Tails model and matches the GRT
suite's ephemeral mode.

## The delta

| | Snek | Chik | Why it differs |
|---|---|---|---|
| Gaming context | Flatpak Steam, restricted | absent | see each DESIGN.md |
| Proprietary GPU driver | offered, explicit | never | a closed blob in kernel space cannot be sandboxed |
| Flatpak | present | not installed | no Flatpak means no attack surface and no userns requirement |
| `kernel.unprivileged_userns_clone` | 1 (Flatpak requires it) | 0 | unprivileged userns is a recurring LPE source |
| `kernel.yama.ptrace_scope` | 1 (Steam overlay needs it) | 2 | 3 breaks debugging entirely; 2 is the strict usable value |
| `mitigations=` | `auto` | `auto,nosmt` | Chik accepts the CPU cost, and losing SMT where a mitigation needs it. `on` is not a value the kernel has |
| Lockdown | off | `lockdown=confidentiality` | blocks kernel memory reads even as root |
| Module loading | normal | `module.sig_enforce=1`, `kernel.modules_disabled=1` after boot | no post-boot module injection |
| IOMMU | default | `intel_iommu=on amd_iommu=on efi=disable_early_pci_dma` | DMA attacks over Thunderbolt/PCIe |
| Bluetooth | not installed yet — the design is installed and disabled, for controllers and headsets; no package list carries it | not installed | code that is absent cannot be enabled by mistake |
| Webcam / mic | available | `uvcvideo` blacklisted, mic muted at boot, GUI toggle to enable | |
| Swap | none yet — the design is encrypted swap with a random key; the installer creates no swap | none; hibernation disabled | swap is plaintext session state |
| RAM wipe on shutdown | no | yes | cold-boot attacks |
| VPN kill switch | on by default, can be turned off | mandatory when a VPN is selected | a leaking VPN is worse than none |
| WireGuard module | loaded on demand | loaded at boot, before module loading closes | otherwise no VPN could start after boot |
| DNS before a choice | the network's resolver, plaintext, through resolved only | none: nothing resolves | Chik puts nothing on the wire in plaintext |
| Browsers | Firefox ESR, Tor Browser, Mullvad Browser, Brave — all on the medium | Firefox ESR, Tor Browser, Mullvad Browser — all on the medium | Brave ships crypto/ads components |
| Approx. ISO size | larger (Flatpak runtimes, drivers) | small | |

## Deliberately shared

Both get the same installer engine — two binaries, one per system, built from one core and
one window crate, so the code that writes to disks exists once — the same ten GRT packages
from the same pool, the same firewall base and AppArmor profiles, and the same build script.
There is no CI for the systems yet: the repository has no remote. Divergence here would be the
beginning of two projects.

## Build pipeline

Declarative and reproducible. The system is described in version-controlled configuration; the
ISOs regenerate with one command each. Never "install by hand, then image it" — that is not
reproducible. Reproducible builds in CI so anyone can verify a published ISO matches the
published source. Both profiles are built and published from the same commit.
