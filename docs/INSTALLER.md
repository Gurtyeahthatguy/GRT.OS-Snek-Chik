# The installer

The installer is what distinguishes these distributions. Most privacy distros impose choices;
this one explains them and lets the user decide. Every option carries a one-line note on what
it implies. **The installer teaches while it installs.**

Decision taken: **a custom installer, not a Calamares fork, and no webview.** Calamares' module model fights
the teaching flow — its pages assume a configuration wizard, not an explanation. One binary
serves both systems; the profile manifest decides which pages exist.

**Why not Tauri**, when the rest of the GRT line is: a Tauri installer would put
WebKitGTK — a browser engine with a JIT — into the base image of both systems, permanently,
for everyone, including a Chik user who installs nothing. The whole point of this design is
that the system starts with no GRT programs and the engine arrives only if someone asks for
one. An installer built on a webview would make that impossible on the first boot. **Rust with GTK4** draws the same pages and adds nothing that is not already there for XFCE.

Rust rather than Python: one language with the core that touches partitions, one compiled
artifact, and no interpreter in the base image for the sake of the installer alone. The cost is
real and worth naming — gtk4-rs is slower to write than a webview and nobody in the group uses
it yet. That is the price of Chik being able to exist without a browser engine.

One caveat worth stating rather than discovering later: writing a custom *frontend* is a few
weeks of work, writing a custom *partitioner* is where installers eat data. The frontend is
ours; destructive operations delegate to `sfdisk`, `cryptsetup` and `mkfs` with a dry-run
preview shown to the user before anything is written. Nothing hand-rolled touches a partition
table.

## Shape

```
installer/
├── core/                 partitioning, LUKS, copy, bootloader — profile-agnostic
├── ui/                   gtk4-rs frontend, one page per decision
└── manifests/
    ├── snek.yaml
    ├── chik.yaml
    └── software.yaml     the office, antivirus and gaming entries
```

The manifest lists pages, options per page, and the note shown for each option. Adding a VPN
provider is a manifest edit, not a code change.

```yaml
# manifests/chik.yaml (excerpt)
profile: chik
pages:
  - threat_model          # chik only
  - browser
  - vpn
  - dns
  - persistence
  - gpu: { proprietary: false }   # page renders as information, not a choice
  - office                # per-module checkboxes, driven by software.yaml
  - antivirus             # GRT Sentry, VirusTotal off by default
```

## Pages

### Threat model — Chik only, shown first
States plainly what Chik does and does not protect against, and names Tails and Qubes as the
correct answer for a state-level adversary. A user who needs those should learn it before
installing, not from a forum thread afterwards.

### Browser

| Option | Note shown to user | Snek | Chik |
|---|---|---|---|
| Firefox | Hardened config, telemetry off | yes | yes |
| Brave | Chromium-based, built-in blocking, ships its own crypto/ads components | yes | no |
| Tor Browser | Not a system default browser — installed as a separate application | yes | yes |

Tor Browser must never be set as the default handler, on either system. Its protection depends
on all users looking identical; using it as a general-purpose browser breaks that.

### VPN
Proton · Mullvad · None. "None" is a first-class option, not a hidden one.

On Chik, selecting a provider also installs a kill switch: if the tunnel drops, the firewall
blocks all traffic rather than falling back to the clear. On Snek the kill switch is offered
and defaults on.

### DNS
System default · Proton · Mullvad · Quad9 · Cloudflare · custom. Each entry states who operates
the resolver and what their logging policy claims. DoH or DoT enabled whichever is picked.

**Not built.** The page states that names go to the network's server in plaintext, and offers
no resolver: the image has nothing that speaks DNS over TLS, and an earlier version that let a
resolver be picked changed a firewall rule and nothing else, while the answer file recorded the
lookups as encrypted. It returns with systemd-resolved doing DoT and a test on a real network.

### GPU drivers

| Option | Note shown to user |
|---|---|
| Open source (nouveau / amdgpu / i915) | Default. Fully auditable |
| Proprietary NVIDIA / AMD | **Snek only.** Required for most gaming. Closed binary blob running in kernel space — not covered by any sandbox |

Never installed silently on either system. On Chik the page still appears, as a statement that
the choice was made and why, not as a prompt.

### Persistence
Live-first is the default on both. The page explains that choosing persistence means the
session survives seizure of the machine, and that the LUKS passphrase is the only thing
between an attacker and the data. Chik additionally warns that persistence is the single
largest reduction in its guarantees.

**Not built as a page.** `/usr/libexec/grt/persistence-setup` is on the medium and is proven
by `scripts/test-persistence.py` — an encrypted home that survives three boots while `/etc`
does not — but it takes a partition, and creating one on the stick the system booted from is
not something to add to a window without its own test. Until then it is a command:
`sudo /usr/libexec/grt/persistence-setup /dev/sdX2`, then "Start with encrypted persistence"
at the boot menu.

### Office — the GRT suite

**The system boots with no GRT programs installed.** This page asks which ones the user wants,
and **the installer can be reopened at any time** to add more later — installing is not a
one-shot decision made before anyone has used the machine.

**Every module is installed individually.** One checkbox per module, never a single "install
the GRT suite" bundle. A user who wants only GRT Read gets only GRT Read.

Everything installs **offline**. The packages and every dependency they need live in a flat apt
repository on the medium at `/usr/share/grt/pool`, built at image time by
`common/hooks/normal/0500-grt-pool.hook.chroot`. A live system behind a default-deny firewall
can still install GRT Read, because nothing has to be fetched.

| Module | Purpose | State |
|---|---|---|
| GRT Read | PDF reading and editing | available |
| GRT Graphs | Diagrams, graphs, nodes | available |
| GRT Slides | Presentations | available |
| GRT Paper | Word processing | available |
| GRT Notes | Notes and notebooks | available |
| GRT Dates | Calendar and tasks | available |
| GRT Grid | Spreadsheets | available |
| GRT Tables | Databases | available |

All eight are available: GRT.Office 0.1.2 publishes a `.deb` for each, and each one is in the
pool on the medium. GRT Bible and GRT Sentry are separate categories, below.

**What choosing any of them costs, stated on the page.** The first module pulls WebKitGTK and
18 other packages from the pool, about 167 MB installed for all eight. That is a browser engine
with a JIT arriving on a system that forbids runtime code generation everywhere else. It is the
suite's architecture, not a packaging accident, and the user is told before they tick the box.
Someone who installs nothing never has it.

**Modules that are not ready are shown in red and cannot be selected.** They appear in the
list rather than being hidden, so the user sees what the suite will become and does not go
looking for a spreadsheet that has no entry anywhere.

Red alone is not enough: roughly 8% of men cannot reliably distinguish it. Every unavailable
row carries **all three** of a red label, the word `not ready`, and a disabled checkbox — so
the state survives colour-blindness, a monochrome screen, and a screen reader.

The state comes from a manifest field, not from hardcoded UI, so a module that ships later needs
one line changed and no installer release:

```yaml
- id: grt-example
  name: GRT Example
  state: not_ready        # available | not_ready
  package: grt-example-*.deb
```

Nothing is `not_ready` today — every module in the manifest has a release and a `.deb`. The
machinery stays because the next program will arrive before its release does.

The rule that keeps this honest: **a module is `available` only when its `.deb` is actually in
the pool staged on the medium**, `includes.chroot/usr/share/grt/pool`. `scripts/check-manifest.sh`
fails the build if the manifest claims `available` for a package that is not there, so the
installer can never offer something the ISO does not carry.

### Reading — GRT Bible

| Option | Note shown to user |
|---|---|
| GRT Bible | Bible reader, 73-book Catholic canon, public domain texts. Reading, search, notes and highlights need no network. About 74 MB |
| None | — |

It is its own category rather than an office module because it is its own repository and its own
release, and because someone who wants a Bible reader does not necessarily want a spreadsheet.

**It needs no firewall exception.** Nothing in reading, searching, annotating or highlighting
touches the network; the only outbound link is a video reference, which opens in the browser and
is therefore the browser's exception, not Bible's. Its AppArmor profile denies sockets outright,
so this is enforced rather than promised.

### Antivirus — GRT Sentry

| Option | Note shown to user |
|---|---|
| GRT Sentry | On-demand scanner. Nothing runs unless asked: no resident scanner, no polling |
| None | The firewall and AppArmor are the primary defences on both systems |

Sentry is offered on Snek and Chik alike, and it fits both: it is on-demand by design, its
optional folder watcher and scheduled scan are off until switched on, and it has no resident
component competing for memory on old hardware.

**VirusTotal lookups are a separate question, asked separately.** Sentry can query VirusTotal
by file hash, which means outbound traffic to an external service on every unknown file. That
is a reasonable trade for many users and unacceptable for others, so it is never on by default:

| | Snek | Chik |
|---|---|---|
| VirusTotal lookups | offered, default off | offered, default off, with an explicit warning |
| Firewall exception | added only if enabled | added only if enabled — otherwise Sentry is blocked outbound like everything else |
| API key | optional, may be entered here or later in Sentry | same |

Everything else in Sentry — hashing, the process and socket monitor, offline GeoIP, autostart
and integrity baselines, the auth log check — works with no network at all. A user who declines
VirusTotal still gets a working scanner, and the installer says so, so that declining does not
feel like disabling the product.

**The API key may be entered during installation** if the user wants it, or left empty and
added later from Sentry's own settings. The field appears only after VirusTotal lookups are
enabled, and it is never required to finish the page.

Where the key goes matters more than whether it is asked:

- it is written **only** to Sentry's config, `~/.config/grt-sentry/config.toml`, mode `0600`
- it is **never** written to `/etc/grt-os/install.yaml`, which records every other choice and
  is world-readable. That file gets `virustotal: enabled` and nothing else
- it is never written to the installer log, and the summary screen shows `key set` rather than
  the value
- on a live session with no persistence it lives in RAM and dies with the session, like
  everything else

This is the general rule, not a Sentry special case: **the answer file records that a secret
was provided, never the secret.** Any future GRT application that needs a credential follows
the same path.

### Other GRT line applications

The same per-application rule applies to anything else from the GRT line: individual
checkboxes, red and disabled when not ready, and the manifest as the single source of truth.
See [GRT-INTEGRATION.md](GRT-INTEGRATION.md).

## Installing onto a disk

The window's disk page and `grt-software --install-to DISK` run the same plan from
`installer/core/src/target.rs`, and the summary screen shows every command of it before
anything runs. The disk is erased and laid out as:

| Partition | Size | Holds |
|---|---|---|
| 1 | 512 MiB | the EFI system partition: Debian's signed shim and grub, at `EFI/GRT` with a firmware entry, and again at `EFI/BOOT/BOOTX64.EFI` for firmware that loses its entries |
| 2 | 1 GiB | `/boot`, plaintext, only when encrypting — so the initramfs asks for the passphrase once, and grub is never asked to do argon2id in firmware memory |
| 2 or 3 | the rest | the root: ext4, inside LUKS2 with argon2id when encrypting |

What makes the installed system a different machine from the live one: a host name and
`/etc/hosts`, fstab and crypttab by UUID, an emptied machine-id, a real account whose sudo asks
for its password, the live session's account and its passwordless sudo rule removed, the
live-boot packages purged, and the live command line carried over minus everything that only
makes sense live — the hardening stays.

Chik does not pass TRIM through the encrypted container, because it reveals which blocks hold
data; Snek offers it.

**How it is known to work:** `scripts/test-install.py` boots an image under UEFI, installs onto
an empty virtual disk with `--execute`, then boots that disk alone under fresh firmware with
Secure Boot enforcing, types the passphrase on the serial console, logs in as the new account
and asks the system what it is. Both layouts pass — Chik encrypted, Snek plain — and the four
defects that stood in the way of the first real installation are written up in the commit that
fixed them.

The unattended form takes every answer as a flag and every secret as a file, never as an
argument, and writes nothing without `--execute`:

    grt-software --install-to /dev/sdX --user NAME --hostname NAME \
                 --password-file FILE [--passphrase-file FILE] [--encrypt|--no-encrypt] --execute

## Rules

- No page may have a silent default that carries a privacy cost
- Every option shows its implication in one line, in the user's language, before selection
- The summary screen restates every choice and its consequence before anything is written
- Choices are written to `/etc/grt-os/install.yaml` so the system can explain itself later,
  and so a build is reproducible from a recorded answer file
