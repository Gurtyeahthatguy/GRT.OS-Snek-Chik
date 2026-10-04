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
package manager or init, own repository. The GRT suite ships as AppImage inside the ISO
instead of requiring a signed, hosted, continuously maintained repo.

## Common security defaults

**Network**
- Firewall default-deny, inbound *and* outbound, with explicit exceptions
- No listening services after boot. `ss -tulpn` must come back empty. No avahi, no cups
  listener, no ssh server, no bluetooth active
- MAC randomization on every connection (NetworkManager)
- Fixed generic hostname — a *random* hostname is itself a per-boot identifier
- No automatic connectivity checks phoning home
- DNS over HTTPS or TLS regardless of which resolver the user picked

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
| Bluetooth | installed, disabled | not installed | code that is absent cannot be enabled by mistake |
| Webcam / mic | available | `uvcvideo` blacklisted, mic muted at boot, GUI toggle to enable | |
| Swap | encrypted, random key | none; hibernation disabled | swap is plaintext session state |
| RAM wipe on shutdown | no | yes | cold-boot attacks |
| VPN kill switch | optional | mandatory when a VPN is selected | a leaking VPN is worse than none |
| Browsers | Firefox · Brave · Tor Browser | Firefox · Tor Browser | Brave ships crypto/ads components |
| Approx. ISO size | larger (Flatpak runtimes, drivers) | small | |

## Deliberately shared

Both get the identical installer binary, the identical GRT suite AppImages, the identical
firewall and AppArmor policy, and the identical build and CI pipeline. Divergence here would
be the beginning of two projects.

## Build pipeline

Declarative and reproducible. The system is described in version-controlled configuration; the
ISOs regenerate with one command each. Never "install by hand, then image it" — that is not
reproducible. Reproducible builds in CI so anyone can verify a published ISO matches the
published source. Both profiles are built and published from the same commit.
