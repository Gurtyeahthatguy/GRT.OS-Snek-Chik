# GRT Chik OS

The same Debian base, the same installer, the same GRT suite as
[GRT Snek OS](../GRT%20Snek%20OS/DESIGN.md) — with no gaming context, and every restriction
that Snek had to relax in order to have one.

**What it is not:** it is still not Tails. Chik gets closer than Snek, but it does not route
traffic through Tor by default, does not isolate the network stack in a separate VM, and does
not defend against a state-level adversary. Anyone who needs that should use Tails or Qubes.
This sentence is the first thing the installer shows.

Base system, common security defaults, build pipeline: [ARCHITECTURE.md](../docs/ARCHITECTURE.md).
Priority order: [PRIORITIES.md](../docs/PRIORITIES.md).
Installer: [INSTALLER.md](../docs/INSTALLER.md).

## Priorities

Security/Privacy → OpSec → Ease of use → Lightweightness.

Gaming is not last on this list. It is **not on it**. There is no Steam package, no Flatpak
runtime, no proprietary driver path, and no setting that would add one. A user who wants to
game reboots into Snek or uses another machine — and that is the honest answer, not a
limitation to apologise for.

## Why this is not just "Snek minus Steam"

Removing the gaming context removes the reason for four specific concessions. Each of these
becomes a default here and cannot be turned off from the GUI:

| Setting | Snek | Chik | What it buys |
|---|---|---|---|
| `kernel.unprivileged_userns_clone` | 1 | **0** | Closes a recurring local-privilege-escalation class. Possible only because nothing here needs Flatpak |
| `kernel.yama.ptrace_scope` | 1 | **2** | Only root may attach to a running process |
| `mitigations=` | `auto` | **`on`** | All CPU mitigations forced, including the expensive ones |
| Proprietary GPU driver | offered | **never** | No closed binary blob in kernel space, ever |

Everything below is additional.

## Kernel and boot

```
slab_nomerge init_on_alloc=1 init_on_free=1 randomize_kstack_offset=1 vsyscall=none
mitigations=auto,nosmt lockdown=confidentiality module.sig_enforce=1
intel_iommu=on amd_iommu=on efi=disable_early_pci_dma debugfs=off
```

- `mitigations=auto,nosmt` is every mitigation the kernel has, SMT disabled where one needs
  it. Not `mitigations=on`: the kernel has no such value and answers it with
  "Unsupported mitigations=on, system may still be vulnerable" — which is what it did here
  until the selftest was taught to read what the kernel said rather than what it was passed
- `lockdown=confidentiality` blocks reading kernel memory even as root
- `module.sig_enforce=1` refuses unsigned modules; `kernel.modules_disabled=1` is set once boot
  completes, so no module can be loaded afterwards at all. What must work later is loaded before
  that: WireGuard, and what the installer needs to write a disk (device mapper, dm-crypt, ext4,
  FAT), measured from an installation rather than guessed
- IOMMU on and early PCI DMA disabled — this is the Thunderbolt / PCIe DMA attack path, and it
  is the one hardware attack an ordinary user actually faces at a border or in a hotel room

## Hardware attack surface

- **Bluetooth is not installed.** Not disabled — absent. Code that is not present cannot be
  enabled by a mistake or an update.
- **`uvcvideo` is blacklisted** and the microphone is muted at boot. A GRT Settings toggle
  loads the module on demand and unloads it on session end. The tray shows an indicator
  whenever either device is live.
- **No swap.** Swap is plaintext session state on disk. Hibernation is disabled for the same
  reason. Under persistence, swap may be enabled only as an encrypted volume with a random
  per-boot key.
- **RAM is wiped on shutdown**, defending against cold-boot recovery of keys and session data.
  Emergency shutdown is bound to removing the boot medium.

## Network

Everything in the common base, plus:

- **The VPN kill switch is mandatory** when a VPN is selected. If the tunnel drops, the
  firewall blocks all traffic rather than falling back to the clear. A silently leaking VPN is
  worse than no VPN, because the user believes they are covered.
- **Brave is not offered.** It ships crypto and ads components; on a system whose entire
  premise is that nothing talks to the outside unasked, that is disqualifying — and switching
  them off by policy, as Snek does, leaves the code on the machine. Firefox (hardened), Tor
  Browser and Mullvad Browser are the options. Mullvad Browser is the Tor Project's own
  browser without the Tor network, made to be used behind a VPN: Tor Browser's protections
  against fingerprinting for someone whose threat is tracking rather than a state, which is
  exactly who Chik is for.
- Tor Browser is still never the default handler — the same reasoning as on Snek.

## Persistence

Live-first, exactly as Snek. The difference is what the installer says: persistence is the
single largest reduction in Chik's guarantees, and the LUKS passphrase is the only thing
between an attacker with the machine and everything on it. The page does not discourage the
choice, it makes sure the choice is informed.

## GRT suite

Identical to Snek — see [GRT-INTEGRATION.md](../docs/GRT-INTEGRATION.md). Two differences:

- Metadata stripping cannot be disabled through the GUI
- No AI assistant is offered, because none exists yet that would run locally. When one does, a
  local model is the only kind compatible with a default-deny outbound firewall: fetched once,
  then no network at all. A hosted assistant would mean sending the documents off the machine,
  which is the one thing Chik exists to prevent

## What Chik is realistically for

Journalists, researchers, people handling other people's data, and anyone whose adversary is
opportunistic rather than governmental: malware, a stolen laptop, a hostile network, a
compromised USB device. That is a real and common threat model, and it is not the one Tails
optimises for.

## Prior art to study first

| Project | What to take from it |
|---|---|
| Kicksecure | Debian hardening done properly, with documented rationale — the closest existing model to Chik |
| Tails | Live-first design, encrypted persistence, RAM wipe, live-build usage |
| Whonix | Network isolation architecture |
| Qubes | What Chik deliberately does not attempt, and how to say so |

Honest question before writing code: does Kicksecure already do 90% of Chik? If it does,
contributing the GRT suite integration and the teaching installer upstream delivers more value
than maintaining a second distribution — and the MIT licence exists to make exactly that
possible. See [LICENSING.md](../docs/LICENSING.md).
