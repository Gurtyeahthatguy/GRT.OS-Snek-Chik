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
├── core/                 the manifest, the plans, partitioning, LUKS, the copy, the
│                         bootloader, the resolver, the VPN and the firewall files —
│                         profile-agnostic, and where the tests are
├── ui/                   gtk4-rs window, one page per decision
├── snek/, chik/          the two programs, one per system
└── manifests/
    └── software.yaml     browsers, VPN providers, the suite, antivirus, tools, gaming
packages/
├── third-party.lock      the browsers that are neither GRT's nor Debian's, pinned
└── grt-*/                the few files GRT wraps around them
```

One manifest, filtered per system by a `profile:` field on the entries that belong to one of
them. Adding a program or a VPN provider is a manifest edit, not a code change.

The pages, in order: welcome, the threat model (Chik), programs, DNS, VPN, graphics drivers,
the disk, the account, the summary, and the run. Every page but the summary can be skipped,
and nothing is written until the run.

Every choice is also a flag, for a system with no display and for the tests:

    grt-software --install ID[,ID…]
    grt-software --dns quad9|mullvad|cloudflare|vpn|network|custom [--dns-servers 'ADDR#NAME…']
    grt-software --vpn-import FILE --vpn-provider mullvad|proton|wireguard
                 [--kill-switch|--no-kill-switch] | --vpn-remove

each printing the plan and changing nothing without `--execute`. It is the same plan the
window shows and runs.

## Pages

### Threat model — Chik only, shown first
States plainly what Chik does and does not protect against, and names Tails and Qubes as the
correct answer for a state-level adversary. A user who needs those should learn it before
installing, not from a forum thread afterwards.

### Browser

| Option | What is on the medium | Snek | Chik |
|---|---|---|---|
| Firefox ESR | Debian's package. Telemetry, studies, Pocket and sponsored content off by policy; DNS over HTTPS locked off, so it asks the system's resolver | yes | yes |
| Tor Browser | The Tor Project's signed release, unchanged, inside `grt-tor-browser` | yes | yes |
| Mullvad Browser | The Tor Project's signed release, unchanged, inside `grt-mullvad-browser` | yes | yes |
| Brave | Brave's own `.deb` and keyring from Brave's signed repository, plus `grt-brave` | yes | no |

All four install offline from the pool. Nothing is installed until it is ticked.

**Where the third-party ones come from.** `packages/third-party.lock` pins each file by
version, URL and sha256, and says how the pin was established. `scripts/fetch-third-party.sh`
refuses a file whose bytes differ from the pin, and checks the publisher's signature every
time: the Tor Browser Developers' key (`EF6E 286D DA85 EA2A 4BA7 DE68 4E2C 6E87 9329 8290`)
for the two Tor Project tarballs, Brave's repository for Brave — the InRelease against
Brave's pinned keys, the Packages index against InRelease, the package against the index.
`scripts/build-wrappers.sh` then builds the GRT packages around them in the build container,
with `SOURCE_DATE_EPOCH`, so two builds of one commit produce the same packages byte for byte.

**Tor Browser and Mullvad Browser** are unpacked into `~/.local/share/grt/` the first time
they start, because they update themselves in place and only a copy the user can write to can
be updated. About 400 MB each, in memory on a live session. Tor Browser's `torrc` gets the
setting its own connection page calls "this computer goes through a firewall" —
`ReachableAddresses *:443`, and `*:80,*:443` on Snek — so tor picks relays the firewall lets
it reach: measured, it bootstraps to 100% through the HTTPS exception alone. The cost is
said on the page: bridges and Snowflake, which use other ports, are refused. Mullvad Browser
looks names up itself, over HTTPS, at Mullvad's DNS, which its page also says.

Tor Browser must never be the default handler, on either system. Its protection depends on all
users looking identical; using it as a general-purpose browser breaks that. Its menu entry
names no MIME type, so nothing registers it for links.

**Brave** is offered on Snek only. `grt-brave` adds a managed policy that turns off the
wallet, Rewards and their ads, the VPN, Leo, Brave News, Talk, Tor windows, the usage pings
(P3A, stats), Web Discovery and Chromium's metrics, and sets DNS over HTTPS off so it asks the
system's resolver like Firefox does. It also adds Brave's repository as an apt source, with
`Signed-By`, so apt keeps Brave updated — a Chromium-based browser that stops being updated
has known holes within weeks — and removes the copy of Brave's key that `brave-keyring` puts
in `/etc/apt/trusted.gpg.d`, where it would be trusted for Debian's repositories too.

**Which one opens a link.** `/etc/xdg/mimeapps.list` names Firefox ESR first and Brave second,
and the first one installed wins. Before it, the alphabet decided: installing Brave beside
Firefox made Brave the browser for every link on the desktop, because `brave-browser.desktop`
sorts before `firefox-esr.desktop`, and Brave's package registers itself as `x-www-browser` at
priority 201 against Firefox's 70. Measured in a booted image, and said nowhere on the page.
`grt-brave` now sets `x-www-browser` back to Firefox where Firefox is installed, as a manual
choice, which Brave's own upgrades leave alone.

Brave's own AppArmor profile is `flags=(unconfined)`: it exists to allow user namespaces on
Ubuntu, not to confine anything. Brave, like the two Tor Project browsers and Firefox, relies
on its own sandbox. None of the four is confined by AppArmor on these systems, and the page
does not claim otherwise.

### VPN

None · Mullvad · Proton · another WireGuard provider. "None" is a first-class option, not a
hidden one. When a VPN is already set up, the page offers to keep it, and does by default:
reopening the installer to add a program must not take a VPN away.

Each provider hands its customers a WireGuard configuration file; the page says where to get
it, shown and selectable but never opened — the installer does not go to the network on
anyone's behalf. The file picked is read and checked on the page, not on the last one: a
private key, a peer, an endpoint given as an address (a name would have to be resolved
outside the tunnel, telling the network which VPN this is), and `AllowedIPs = 0.0.0.0/0`.
It is imported into NetworkManager as the connection `grt-vpn`, interface `grt-vpn`, started
at every boot. The private key goes from the file to NetworkManager's keyfile, root's, mode
0600, through a staging copy in `/run/grt` created 0600 and removed after the import; it never
passes through a command line or the answer file.

The providers' own apps are not on the medium. Each runs a service as root that rewrites the
firewall and the DNS configuration by itself, and on these systems the firewall is the point.

**The kill switch** is mandatory on Chik and on by default on Snek, where it can be unticked
and the page says what that costs. It is `31-vpn-killswitch-table.nft`: a table of its own
whose output chain runs at `priority filter - 10`, before the main one, with policy drop. It
lets out the loopback, the tunnel, the tunnel's own packets to its server, DHCP and IPv6
neighbour discovery — nothing else, including connections already open, which would otherwise
carry on outside the tunnel with their destinations in the clear.

It replaced two rules at the end of the main output chain, and the reason is worth keeping:
nftables stops at the first accept, the main chain accepts HTTPS a few lines earlier, and so
the old kill switch was never reached by a single web request. It was a comment that said
"kill switch".

Measured by `scripts/test-catalog.py`, with a WireGuard server in a network namespace inside
the guest: through the tunnel the server answers; with the tunnel taken down, the same server
outside the tunnel and the internet both refuse the connection, and the kill switch logs what
it dropped. On Snek with the kill switch off, the same probe gets through — so the refusal is
the kill switch's.

On Chik, `kernel.modules_disabled=1` closes module loading once the boot is done, so WireGuard
is loaded at boot whether or not a VPN is set up; otherwise a VPN chosen later in a session
could never start.

### DNS

Quad9 · Mullvad · Cloudflare · your own · the VPN's resolver · the network's resolver (Snek
only). Each states who operates it and what they say they keep, written as a claim.

systemd-resolved is the one program on these systems that sends DNS to the network. Every
other program asks it at 127.0.0.53, and the firewall lets no other process send DNS anywhere:
every rule for port 53 or 853 names resolved's user (`meta skuid "systemd-resolve"`). A
program that tries a resolver of its own choosing is refused and logged — measured, for port
53 and for Quad9's DoT port alike.

An encrypted resolver is DNS over TLS, strict: `DNSOverTLS=yes` refuses to fall back to
plaintext, where "opportunistic" would do exactly that for anyone able to make TLS fail. The
server's certificate is checked against its name — measured: a resolver given the right
address and the wrong name resolves nothing. NetworkManager is told `dns=none` for these, so
the network's own servers never reach resolved. `FallbackDNS=` is empty, so a system whose
resolver is unreachable resolves nothing rather than asking someone nobody chose; LLMNR and
multicast DNS are off.

The VPN's resolver is plaintext DNS, allowed only into the tunnel interface, which encrypts
it; with the tunnel down nothing resolves. The network's resolver is plaintext on port 53, and
the page says anyone on the network can read every name looked up.

Snek starts with the network's resolver. **Chik starts with none**: it puts nothing on the wire
in plaintext, so until a resolver is chosen no name resolves, and the installer does not choose
one for anyone — not even when it is reopened only to add a program. A network that wants a
sign-in page first (hotels, trains) cannot be used with an encrypted resolver; the page says so.

Measured by `scripts/test-catalog.py` with a capture taken on the host side of the guest's
network card: after `--dns quad9`, not one packet to port 53 leaves the machine, and DNS over
TLS goes to Quad9's addresses and nowhere else.

### GPU drivers

| Option | Note shown to user |
|---|---|
| Open source (nouveau / amdgpu / i915) | Default. Fully auditable |
| Proprietary NVIDIA / AMD | **Snek only.** Required for most gaming. Closed binary blob running in kernel space — not covered by any sandbox |

Never installed silently on either system. On Chik the page still appears, as a statement that
the choice was made and why, not as a prompt.

**The NVIDIA driver on Snek** (`grt_installer_core::nvidia`; `grt-software --nvidia detect|PACKAGE
[--mok-password-file FILE] [--execute]`). Offered on an installed Snek with an NVIDIA card (vendor
0x10de, class 0x03 on the PCI bus), never on the live system (the module is forgotten at every
start, and enrolling its key needs a restart) and never on Chik. It needs the network:

1. `apt-get update`, then `nvidia-detect`, Debian's tool that names the package for the card
   (the current driver or a legacy branch);
2. that package with `linux-image-amd64 linux-headers-amd64 firmware-misc-nonfree mokutil`. The
   headers follow Debian's newest kernel, so the newest kernel comes too: it is the one the
   restart boots and the one DKMS built the module for (in a VM the running kernel was older,
   and the module was built for the new one only);
3. the driver's files added to Xorg's AppArmor profile (`/etc/apparmor.d/local/Xorg`), only on
   that machine: Debian's profile refused the driver's configuration the moment it was installed;
4. with Secure Boot on: DKMS has signed the module with `/var/lib/dkms/mok.key`; `mokutil
   --timeout -1` (the MOK manager's default is ten seconds: missed, the request is dropped and
   the driver never loads, which is what happened in the VM); `mokutil --import
   /var/lib/dkms/mok.pub --hash-file`, the one-time password hashed by `openssl passwd -6
   -stdin`, never on a command line. At the next start the person enrolls the key on shim's
   blue screen.

Measured in a VM with Secure Boot (no NVIDIA card in it): before enrolling, the module is
refused ("Key was rejected by service"); after, the kernel loads it and it stops only at "No
NVIDIA GPU found"; Xorg 0 denials. What only a real card can confirm: the Xorg profile rules for
the device nodes and libraries, and the frame rate.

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

All eight are available: GRT.Office 1.0.0 publishes a `.deb` for each, and each one is in the
pool on the medium. GRT Bible and GRT Sentry are separate categories, below.

**What choosing any of them costs, stated on the page.** The first module pulls WebKitGTK and
18 other packages from the pool, about 215 MB installed for all eight (measured on 0.1.2 as
167 MB; the eight packages themselves are 80 MB installed in 1.0.0, 32 then). That is a browser engine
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

### ClamAV and ClamTk

ClamAV is a second opinion of a different kind: Sentry looks at behaviour, integrity and, if
asked, VirusTotal; ClamAV matches files against a database of known malware. It comes as
`clamav` with `clamav-freshclam`, in one transaction: a scanner without the service that keeps
its signatures current is a scanner that never learns anything new.

The signatures are not on the medium. They change every day, and an image carrying
yesterday's would be a build that cannot be reproduced tomorrow. Once connected, freshclam
fetches them — about 200 MB — through the HTTPS exception and then checks every hour, as a
background service; until then ClamAV scans nothing, and the page says so. freshclam runs
under Debian's AppArmor profile for it. Measured: the signatures arrive through the firewall,
and clamscan finds the EICAR test file and passes a clean one.

On a live system with encrypted persistence the programs come back at every boot but
`/var/lib/clamav` does not, so freshclam downloads the signatures again after each boot.

ClamTk is its window. It wants a cron daemon to schedule scans, and plain cron — what apt would
pick — is one more daemon running all day; `systemd-cron` turns crontabs into systemd timers
instead, and is installed with it.

### Tools

| Option | Note shown to user |
|---|---|
| KeePassXC | Password manager, one encrypted file you choose where to keep. `keepassxc-minimal`: no network features, no browser integration |
| Metadata Cleaner | Removes author, GPS position, camera and software metadata from photos, documents and audio before they are shared, with mat2 |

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
