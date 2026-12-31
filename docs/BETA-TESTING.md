# GRT Snek OS / GRT Chik OS — 0.1.0 Full Beta: the complete test list

Thank you for testing. This is a **beta**, not a release. It boots, installs and has passed its
automated tests in virtual machines, but it has **never run on real hardware** — that is what we
need you for.

| Image | sha256 |
|---|---|
| `grt-snek-os-0.1.0-full-beta-amd64.iso` | `98672c0279011c48800077d1f85188158795d79682f49f5ade4961926ee01e10` |
| `grt-chik-os-0.1.0-full-beta-amd64.iso` | `5b992a4f931008bb7b870ec41a02477336d2c9acceb6ea25dd0bd1ffe2060f9f` |

Both images are built from commit 21eeea2 of this repository, and building that commit again
gives the same bytes.

- **Snek** — daily driver with privacy defaults; gaming (Steam via Flatpak) allowed.
- **Chik** — hardened: no gaming, locked-down kernel, no plaintext DNS, VPN kill switch mandatory.

**What changed in the Full Beta: everything a complete run of this list found.** Before
publishing, every test below was done by hand on both systems in virtual machines, as a tester
would, not only by the automated tests — twice. That found twenty-six problems the automated
tests had missed. The ones in the system are fixed:

- **Tor Browser connects.** In beta 6 it stayed on "Establishing a Connection": at its first
  start it dropped the firewall setting it had been given (P-04, P-05).
- **Sound works**, and there is a volume icon in the panel with a mixer behind it. In beta 6
  there was no sound at all on either system (H-04, H-05). (Chik) The microphone is now really
  muted at boot, also at the first login of a new account on an installed system; in beta 6 it
  was not.
- **The live session no longer locks itself.** Beta 6 locked the screen after a few idle
  minutes, even in the middle of an installation, with a password nobody had been told (L-07).
- **A USB stick shows in the file manager** and opens with a click (H-12; on Chik, plugged in
  before boot).
- **The clock is set from the network** (L-11). Nothing set it before.
- **The GRT programs' Open and Save dialogs** open on Documents, where the programs may save,
  and fit on a laptop's screen. Before, the first save went to the home folder and was refused
  (GRT Graphs said nothing and kept nothing), and the dialog's Save button was below the bottom
  edge of a 1366 × 768 screen (P-20). The programs are under Office in the menu, not Other.
- **A second keyboard layout can be used**: its name is in the panel, and a click switches
  (H-11). Before, adding one left the first in use with no way to change.
- **(Chik) apt updates in two seconds.** It also tried plain HTTP, which Chik's firewall
  refuses, and ended in "Some index files failed to download" (9-14). Both systems now fetch
  from Debian over HTTPS only.
- **Steam gets the GPU and no other device** (10-01). Its restriction took away nothing in
  beta 6.
- **If you installed a Full Beta with a sha256 other than the two above, install again.** Those
  images left the live session's root access on the installed disk: an account named `grt` logged
  in and became root without a password. These images remove it.
- **The fail-safe boot entry has the same protections as the normal one**, and uses every
  processor core. Before, it started without them, and a system installed from it kept them off.
- **An installed system keeps your time zone**, chosen on the account page (9-16). Before, both
  systems were always on UTC, an hour behind in Italy. The live system stays on UTC on purpose.
- **GRT Sentry's scheduled scan says when it has finished**: its notification was refused by
  its own confinement.
- **A laptop shows its battery, and its brightness keys work** (H-08, H-15): XFCE's power manager
  was not in either image.
- **New: GRT Settings** (K-11), in Settings: what each installed GRT program may do, the
  firewall's exceptions with their reasons, the camera and the microphone (with a Mute button),
  and on Snek the Flatpak programs' permissions.
- **New on Snek: the proprietary NVIDIA driver from GRT Software** (10-03), with the Secure Boot
  key it needs. Tried in virtual machines up to the key's enrolment; never on a real card, so
  this test is the one we most need from anyone with an NVIDIA card.
- **(Chik) A computer with speakers and no microphone keeps its sound.** The service that mutes
  the microphone at login muted the speakers instead when there was no microphone to mute.
- **The live system switches itself off.** Started from a DVD, or in a VirtualBox machine with
  its default settings, it used to stop at shutdown and wait for Enter; and every live shutdown
  printed a red "FAILED" line (L-13).
- **Installing ClamAV no longer leaves the system "degraded"** when there is no network yet (on
  Chik, before a resolver is chosen): of Debian's two updaters for it, the one that gave up and
  failed is switched off.
- The live account's password (`live`, public on purpose) is stored with SHA-512 instead of the
  old DES hash live-config uses, which GRT Sentry flags in a scan of the live system.
- The Applications menu has icons again (K-01), a file selected in Thunar is gold rather than
  blue, focused or not (K-05), the volume and keyboard layout in the panel are yellow (K-10),
  the menu has no "Mail Reader" that opened nothing, the installed system's boot menu is yellow
  and names the system (9-17), the BIOS boot menu starts by itself (B-05), Tor Browser says so when it has no
  room to unpack, and the installer wraps its long lines, names the machine `grt` by default and
  boots the installed system quietly with a readable passphrase prompt.

Two problems are in the GRT programs themselves and wait for their next release: OCR in GRT Read
does not work (P-33), and the programs are not drawn in yellow and black (K-09). Both are in
"Known gaps" below. Printing is not available, by design (P-35 is gone).

**What changed in beta 6: persistence from the installer, and a session that remembers.**
This is the candidate for 0.1.0: unless you find something blocking, 0.1.0 will be this system,
rebuilt with nothing added but the fixes for what you report.

- **Persistence is a page in the installer** ("Keep your files on this stick"). It finds the
  stick the system started from and the free space after the image, and makes the encrypted
  volume there. No more partitioning by hand (section E).
- **With persistence, your network choices come back**: the resolver, the VPN, the kill switch
  and VirusTotal, made again at every start from the image. So do ClamAV's signatures, without
  downloading them again (E-06 to E-08).
- **(Chik) Before you choose a resolver, a site fails at once** instead of after a 40-second
  wait (D-01).
- **The GRT programs are drawn in the GRT theme**, yellow and black like the rest (K-09). Since
  beta 4 they could not read it.
- The installer fixes of the rebuilt beta 5 are in: the last page installs, it says what is
  missing, and no red line at boot.

**What changed in beta 5: newer programs.** The ten GRT programs move from 0.1.2 to 0.5.0, four
releases at once: office formats including old .doc/.xls/.ppt, charts, drawing, OCR and forms in
GRT Read, encrypted backups in Notes and Dates, and much more in Sentry and Bible. Tor Browser goes
to 16.0.1, Mullvad Browser to 16.0.2, Brave to 1.100.58, and every Debian package to its current
security update. The firewall now also counts what it refuses (test L-02b). Tests P-30 to P-36 are
new in beta 5.

**What changed in beta 4: the look.** Every icon on the desktop is now yellow and black, and
vector, so it is sharp at any size — in beta 3 most icons were blurred pictures, because the
part of GTK that draws vector icons was missing from the image. "GRT" and every window title are
written in Old English blackletter. The login screen of an installed system, which was a white box,
is dark with yellow like the rest. Nothing else changed: everything you tested on beta 3 behaves
the same. The new look has its own section, **K**, below.

**What changed in beta 3.** In beta 1 and beta 2, clicking "GRT Software" did nothing at all:
the menu entry called `pkexec`, which was not installed. Fixed — and the first-run window,
which used to be a terminal that could not install anything, is now the real installer window.
If you reported "the installer does not open", please try again (tests I-01 and L-12).

Every test has an ID. Tests marked **(Snek)** or **(Chik)** apply to that system only; everything
else applies to both, and **should be done on both** if you can.

---

## 0. Safety and setup — read first

- **Installing to a disk erases the whole disk.** Do sections 9 and 10 only on a spare computer
  or a spare disk. Everything else is done in the live session and touches no disk.
- The live session logs in automatically as `grt` with no password, and forgets everything at
  power-off. It does not lock the screen by itself. If you lock it by hand (Ctrl+Alt+L), the
  password that unlocks it is `live`.
- Write the image with `dd`, Balena Etcher or Rufus (DD mode). Everything on the stick is erased.

| ID | Test | Expected |
|---|---|---|
| S-01 | `sha256sum grt-*-full-beta-amd64.iso` (Windows: `certutil -hashfile FILE SHA256`) | Matches the table above exactly |
| S-02 | Write the image to a USB stick | The stick shows a partition named "GRT Snek OS" / "GRT Chik OS" |

## How to report

For each problem: the **test ID**, the **system** (Snek/Chik), the **machine** (make, model, CPU,
GPU, Wi-Fi chip if known), what you did, what you expected, what happened, and a photo of the
screen if useful. Always attach the self test (test L-10) and, if you used the installer,
`/etc/grt-os/install.yaml` — it never contains passwords or keys, it is safe to share.

Report what **works** too: "B-01 to H-12 all OK on a ThinkPad T480" is valuable.

---

## B. Boot

| ID | Test | Expected |
|---|---|---|
| B-01 | Boot the stick with **UEFI and Secure Boot ON** | Boots without asking to disable Secure Boot |
| B-02 | Boot the stick with UEFI, Secure Boot OFF | Boots |
| B-03 | Boot in **legacy BIOS/CSM** mode, if the machine has it | Boots |
| B-04 | Look at the boot menu | The system's logo, its name in yellow Old English (blackletter) lettering on black, and an entry "Start with encrypted persistence" |
| B-04b | Look at the login screen of an **installed** system (section 9) | The logo on a near-black background, and a dark login box with yellow highlights — not a white one |
| B-04c | `cat /etc/os-release` on any system | `LOGO=grt-os`, and that icon exists at 8 sizes |
| B-05 | Wait at the menu without touching anything | The default entry starts by itself after 10 seconds, in UEFI and in BIOS mode alike |
| B-06 | Time from menu to desktop | Note it. Chik is expected to be slower (all CPU mitigations; SMT off where needed) |
| B-07 | Desktop appears | XFCE desktop with the GRT wallpaper, logged in as `grt`, at the screen's native resolution |
| B-08 | (Chik) A machine with Thunderbolt: boot with a Thunderbolt dock/device connected | Boots; tell us whether the device works (IOMMU is forced on) |

## H. Hardware in the live session

| ID | Test | Expected |
|---|---|---|
| H-01 | Wired network | Connects by itself |
| H-02 | Wi-Fi | Networks listed; you can connect with a password |
| H-03 | Wi-Fi after suspend/resume | Reconnects |
| H-04 | Sound: play any audio | Plays through speakers and headphones. The speaker icon in the panel changes the volume |
| H-05 | Microphone | (Snek) works; (Chik) **muted at boot by design** — unmute it in the mixer (speaker icon in the panel → Audio mixer, tab Input Devices) and it works |
| H-06 | Webcam | (Snek) works; (Chik) **does not work, by design** |
| H-07 | Bluetooth | **Absent on both** in this beta (Chik by design; on Snek it is not built yet) |
| H-08 | Brightness and volume keys | Work |
| H-09 | External monitor / projector | Detected; mirroring and extending work |
| H-10 | Touchpad: click, tap, two-finger scroll | Works |
| H-11 | Keyboard layout: add yours in XFCE settings (Keyboard → Layout), click the layout's name in the panel (`us`) until it shows yours, and type accented letters (è, à, ñ…) | Works. The panel shows the layout in use |
| H-12 | USB stick plugged in **after** boot | (Snek) appears under Devices in the file manager; one click opens it. (Chik) see H-13: plugged in after boot it does not work, by design; plugged in **before** boot it appears the same way |
| H-13 | (Chik) A USB Wi-Fi dongle or other device needing a driver, plugged in **after** boot | **Does not work, by design** (module loading is closed after boot). Plugged in before boot, it works |
| H-14 | Suspend (close the lid) and resume | Resumes. Installed system: asks your password. Live system: no lock |
| H-15 | Battery level shown, laptop runs on battery | A battery icon in the panel, beside the volume; clicking it shows the charge and the screen's brightness. Unplugged, the laptop keeps running |
| H-16 | GPU: note the driver in use (`lspci -k | grep -A3 VGA`) | Open-source driver (amdgpu / i915 / nouveau). Note any glitches |
| H-17 | HiDPI screen | Text readable; note if scaling is wrong |

## L. Live system and its promises

| ID | Test | Expected |
|---|---|---|
| L-01 | `sudo ss -tulpn` | Nothing listening except on 127.0.0.x (and, with a VPN, WireGuard's own port) |
| L-02 | `sudo nft list ruleset` | Input, forward and output policies are `drop` |
| L-02b | `sudo nft list counters` | Two counters, `dns-refused` and `egress-refused`. Numbers above zero are normal; tell us how big they get after a day |
| L-03 | MAC address: `ip link` before and after reconnecting to the same network | The address changes every connection |
| L-04 | Host name: `hostname` | The fixed generic name `grt` (a random one would itself identify you) |
| L-05 | `cat /etc/os-release` | Says GRT Snek OS / GRT Chik OS 0.1.0 |
| L-06 | Create a file in the home folder, reboot without persistence | The file is gone |
| L-07 | Screen lock | Installed system: Ctrl+Alt+L or a few idle minutes lock it, your password unlocks it. Live system: it never locks by itself; Ctrl+Alt+L locks it and `live` unlocks it |
| L-08 | (Snek) `cat /etc/grt-os/tradeoffs` | Lists the settings Snek relaxes for gaming, and why |
| L-09 | (Chik) `cat /proc/sys/kernel/modules_disabled` after the desktop is up | `1` |
| L-10 | **Self test**: `sudo /usr/libexec/grt/selftest > selftest.txt 2>&1` | Ends with `GRT-SELFTEST-RESULT: PASS`. **Send us the file either way** |
| L-11 | Time and date | Correct after connecting to the network (on Chik, after choosing a resolver). `timedatectl` says `System clock synchronized: yes`. The live system shows **UTC** on purpose (it says nothing about where you are): in Italy that is an hour behind in winter. An installed system shows the zone chosen in the installer (9-16) |
| L-12 | The installer opens by itself at first login | The "GRT Software" window appears a few seconds after the desktop, once, with no password asked (live system) |
| L-13 | Shut the live system down (Log Out → Shut Down), also when started from a DVD or in a virtual machine | It switches itself off within seconds: no "press ENTER" to wait for, no red `FAILED` line |

## K. The look — new in beta 4

Screenshots are the best report here. A screenshot: the Print Screen key, or
`xfce4-screenshooter`.

| ID | Test | Expected |
|---|---|---|
| K-01 | Open the Applications menu, Thunar (the file manager) and Settings | Every entry of the menu has an icon, and every icon is yellow and black. Note any icon that is a blank square, a blurred picture, or still in its old colours |
| K-02 | Make the screen bigger or smaller (Settings → Display), or zoom a Thunar window (Ctrl and +) | Icons stay sharp at every size |
| K-03 | Look at the title bar of Thunar, the terminal and Settings | The title is in yellow Old English (blackletter) lettering |
| K-04 | Look at the title bar of the "GRT Software" window | "GRT Snek OS — install" (or Chik) in blackletter, and under it a small line in ordinary lettering |
| K-05 | Click a file in Thunar (icon view and list view); point at an entry of the Applications menu | The highlighted file or row is dark gold with yellow text, with the window focused or not, and its icon is still clearly visible |
| K-06 | Settings → Appearance, and Settings → Window Manager | Style "GRT", Icons "GRT"; window theme "GRT" |
| K-07 | `fc-match "Old English Text MT"` in a terminal | `UnifrakturMaguntia-Book.ttf: "UnifrakturMaguntia" "Book"` — the free blackletter that stands in for it |
| K-09 | Open any GRT program (GRT Paper, GRT Notes, GRT Sentry...) | The title bar is the GRT one. The inside is the program's own palette (Settings → Theme), not yet yellow and black: a known gap |
| K-10 | The right end of the panel | The network, the keyboard layout (`us`) and the volume are all yellow |
| K-11 | Settings → GRT Settings | Lists the GRT programs you installed and what each may do, the files of the firewall with their reasons, the camera and the microphone; on Snek, the Flatpak programs. Mute and Unmute change the microphone |
| K-08 | Anything you have to read quickly — menus, buttons, dialogs, documents | Ordinary lettering, not blackletter. Tell us if anything you need to read is hard to read |

## I. The installer ("GRT Software" in the menu)

Nothing is written until the last page. It can be reopened at any time.

| ID | Test | Expected |
|---|---|---|
| I-01 | Open it from the menu (Applications → System → GRT Software) | Live system: opens with no password. Installed system: a password dialog appears first, then it opens. **If nothing at all happens, that is the bug beta 2 had — report it** |
| I-02 | Go through every page with Next and Back | All pages readable, nothing cut off, Back keeps your choices |
| I-03 | (Chik) First page after welcome | The threat-model page: says what Chik does **not** protect against and names Tails and Qubes |
| I-04 | Graphics page | (Chik) states proprietary drivers are never installed; (Snek) explains how to add them yourself |
| I-05 | Summary page | Lists every command and file that will be written, before anything runs |
| I-06 | Run page with "Dry run" ticked (default) | Prints what would happen, changes nothing |
| I-06b | After the dry run, untick the box | The button changes from *Dry run* to *Install* and works. **If it stays greyed out or does nothing, that is the bug beta 5 had — report it** |
| I-06c | Leave the user name empty, then open the summary | A line in orange at the top says what is missing and on which page; the last page refuses before changing anything |
| I-06d | (Chik) Install to a disk from the window, encrypted | Runs to the end with "finished"; the log follows the newest line. **Beta 5 stopped at `cryptsetup open` with "Cannot initialize device-mapper"** |
| I-08 | After installing to a disk, start from the disk (in a virtual machine: detach the ISO first) | The installed system starts; at the first login the installer does **not** open by itself. Opened from the menu, it says the system is installed and has no disk page. **If the installation seems to start over, report it: say whether the ISO or stick was still attached** |
| I-07 | Reopen the installer after installing something | Installed programs show "(installed)"; your DNS and VPN choices are pre-selected, not reset |

## P. Programs — everything installs offline

Do at least one install round with **the network cable unplugged and Wi-Fi off**: it must work.

| ID | Test | Expected |
|---|---|---|
| P-01 | Install with no network at all | Succeeds |
| P-02 | **Firefox ESR**: open sites, play a video | Works. `about:policies` shows the GRT policies active (telemetry off, DNS over HTTPS off) |
| P-03 | **Tor Browser**: first start | Unpacks (~400 MB, takes a moment), then shows Tor's connect page. On a live system short of memory it says so in a notification instead of doing nothing |
| P-04 | Tor Browser: click *Connect* | Connects to Tor; check.torproject.org says you are using Tor |
| P-05 | Tor Browser: settings → Connection | Shows "This computer goes through a firewall" with ports 443 (and 80 on Snek). Bridges/Snowflake **are blocked by design** |
| P-06 | Click a link in another program (e.g. a mail or document) | **Never** opens in Tor Browser |
| P-07 | **Mullvad Browser** | Opens sites; mullvad.net/check shows it uses Mullvad's encrypted DNS |
| P-08 | (Snek) **Brave** | Opens sites. `brave://policy` lists BraveRewardsDisabled, BraveWalletDisabled, BraveVPNDisabled, TorDisabled… as active; no wallet/rewards/Leo icons |
| P-09 | (Snek) With Firefox **and** Brave installed, click a link elsewhere | Opens in **Firefox** |
| P-10 | (Snek) Brave updates: `sudo apt update` with network | Brave's repository is contacted (and Debian's) without errors |
| P-11 | **GRT Read**: open a PDF, annotate, save | Works |
| P-12 | **GRT Graphs**: make a diagram, save, reopen | Works |
| P-13 | **GRT Slides**: make a presentation, save, reopen | Works |
| P-14 | **GRT Paper**: write a document, save, reopen | Works |
| P-15 | **GRT Notes**: create notes, close, reopen | Notes are still there |
| P-16 | **GRT Dates**: create an event and a task, reopen | Still there |
| P-17 | **GRT Grid**: spreadsheet with formulas, save, reopen | Works |
| P-18 | **GRT Tables**: create a table, add rows, reopen | Works |
| P-19 | **GRT Bible**: read, search, add a note and a highlight | Works with no network |
| P-20 | Any GRT program started from the menu: File → Open / Save as… | The file dialog opens on Documents, fits on the screen with its buttons visible, and saving there works. Downloads works too. The home folder itself, Desktop and other folders are refused, by design: the program says "Save failed" (GRT Graphs does not yet, see Known gaps) |
| P-21 | **GRT Sentry**: scan a folder | Scans; the process/socket monitor shows data |
| P-22 | Sentry with VirusTotal enabled in the installer and an API key | Hash lookups work; `/etc/nftables.d/50-sentry-vt-output.nft` exists; the key is **not** in `/etc/grt-os/install.yaml` |
| P-23 | **ClamAV**: after install, connect to the internet and wait a few minutes | `ls /var/lib/clamav` shows `main.cvd` and `daily.cvd` |
| P-24 | ClamAV: scan the EICAR test string (eicar.org) | Detected as `Eicar-Test-Signature` |
| P-25 | **ClamTk**: scan a folder, update signatures from the window | Works |
| P-26 | **KeePassXC**: new database, add an entry, save, reopen | Works; there is no browser-integration option (by design) |
| P-27 | **Metadata Cleaner**: clean a phone photo with GPS | The cleaned copy has no location (check with any EXIF viewer) |
| P-28 | (Snek) **Flatseal** from the installer (needs network) | Installs and opens (Flathub is preconfigured) |
| P-29 | Uncheck nothing / install a second batch later | Earlier programs stay installed |
| P-30 | The GRT programs' version: Help → About in the office programs, Settings in Sentry and in Bible | Says 0.5.0 |
| P-31 | **GRT Paper**: open a `.docx` and an old `.doc` someone sent you, save as `.odt` | Opens and saves; tell us what looks different from Word or LibreOffice |
| P-32 | **GRT Grid**: open an `.xlsx` with formulas and charts | Values match Excel/LibreOffice |
| P-33 | **GRT Read**: OCR a scanned page | **Known not to work in this image** ("Recognise text failed"); fixed in the programs' next release. Tell us only if it works |
| P-34 | **GRT Notes** or **Dates**: encrypted backup onto a USB stick (click the stick in the file manager first, so it is opened) | The backup is written to the stick. This permission is new and has never been tried on a real machine |
| P-36 | `sudo journalctl -k \| grep -c DENIED` after using the GRT programs for a while, Open and Save dialogs included | `0`. Anything else: send us the lines |

## D. DNS — who answers your lookups

| ID | Test | Expected |
|---|---|---|
| D-01 | (Chik) Before choosing a resolver, open any site | **Nothing resolves, by design**, and the error comes at once, not after half a minute |
| D-02 | (Snek) Before choosing | Sites open (the network's own resolver) |
| D-03 | Choose **Quad9** in the installer, run | Sites open |
| D-04 | `resolvectl status \| grep -E 'Protocols\|Current DNS'` | `+DNSOverTLS` and `9.9.9.9#dns.quad9.net` (or the IPv6 one) |
| D-05 | Repeat with **Mullvad DNS** and **Cloudflare** | Same, with their servers |
| D-06 | "Your own DNS-over-TLS resolver" with `9.9.9.9#wrong.example` | **Nothing resolves** (certificate name check). Then set a working one back |
| D-07 | Any site test like dnsleaktest.com (extended test) | Only the chosen provider's servers appear |
| D-08 | Hotel/train Wi-Fi with a sign-in page | **Does not work with an encrypted resolver** — known. (Snek) switching to "the network's own resolver" lets you sign in |
| D-09 | `cat /etc/grt-os/install.yaml` | The `dns:` section names your choice |

## V. VPN — **we especially need this tested; it has never met a real provider**

You need a WireGuard configuration file from your provider: Mullvad (Account → WireGuard
configuration), Proton VPN (Downloads → WireGuard configuration) or any WireGuard provider.

| ID | Test | Expected |
|---|---|---|
| V-01 | Pick the provider, choose the file | The page shows the file and the server address |
| V-02 | Choose a wrong file (any text file) | The page says why it is refused |
| V-03 | A config whose `Endpoint` is a host name instead of an address | Refused, with the reason |
| V-04 | Run the installer | `ip link show grt-vpn` exists; `sudo wg show` shows a recent handshake |
| V-05 | Provider's check page (mullvad.net/check, ip.me…) | Shows the VPN's address, not yours |
| V-06 | DNS leak test with the VPN on | Only the chosen resolver (through the tunnel) appears |
| V-07 | **Kill switch**: `sudo nmcli connection down grt-vpn`, then open a site | **Nothing loads.** If anything loads with the VPN down, it is a serious bug — report it at once |
| V-08 | Reconnect: `sudo nmcli connection up grt-vpn` | Sites load again |
| V-09 | Pull the network cable / switch Wi-Fi off and on with the VPN up | The VPN comes back by itself; nothing leaks in between |
| V-10 | (Snek) Untick the kill switch, re-import, repeat V-07 | Sites **do** load with the VPN down (that is what "off" means) |
| V-11 | (Chik) Try to untick the kill switch | Not possible, by design |
| V-12 | Choose "The VPN's resolver, inside the tunnel" as DNS | Sites resolve with the VPN up; nothing resolves with it down |
| V-13 | Choose "No VPN" and run | The VPN is removed, browsing works normally |
| V-14 | `sudo grep -r PrivateKey /etc/grt-os/` | Finds nothing — the key is only in NetworkManager's file |
| V-15 | Tor Browser with the VPN on | Still connects (Tor over VPN) |

## E. Encrypted persistence (live system that remembers)

Needs a USB stick at least 1 GB bigger than the image: the volume goes in the free space after it.

| ID | Test | Expected |
|---|---|---|
| E-01 | Installer, page "Keep your files on this stick" | Names your stick and its free space. Started from a DVD or a virtual machine's disk, it says why it cannot |
| E-02 | Tick it, give a passphrase twice, go to the last page, dry run, then Install | The log ends with "finished. To use persistence, restart and choose..." |
| E-03 | Reboot, choose "Start with encrypted persistence" | Asks the passphrase at boot |
| E-04 | Files in the home folder | Survive reboots |
| E-05 | Programs installed before the reboot | Come back by themselves at boot (from the stick, no network) |
| E-06 | Choose a resolver (and a VPN, if you have one) before the reboot | After it, `resolvectl status` shows the same resolver; the VPN is there with its kill switch |
| E-07 | With ClamAV installed and its signatures downloaded, reboot | `ls /var/lib/clamav` shows the `.cvd` files before any download |
| E-08 | Normal boot entry (without persistence) | Nothing of the persistent session is visible |
| E-09 | Reopen the installer on a stick that has persistence | The page says the volume exists, and offers nothing to erase |

## 9. Install to a disk — spare machine or spare disk only

| ID | Test | Expected |
|---|---|---|
| 9-01 | Disk page | Lists your disks; refuses the USB stick you booted from, saying why |
| 9-02 | Install **encrypted** (Chik default) | At boot the passphrase is asked, on a readable screen ("Please unlock disk grt-root"); the system starts |
| 9-03 | Install **without encryption** (Snek default) | Boots directly |
| 9-04 | Log in | Only with the account and password chosen in the installer; there is no `grt` live user |
| 9-05 | `sudo -v` | Asks for your password |
| 9-06 | Secure Boot ON on the installed system | Boots |
| 9-07 | Unplug the USB stick and reboot | Boots from the disk alone |
| 9-08 | The firmware boot menu (F12 etc.) | Shows a "GRT" entry |
| 9-09 | NVMe disk | Works (tell us the disk model) |
| 9-10 | Machine with two disks | Only the chosen disk is changed; the other is untouched |
| 9-11 | Programs, DNS choice and VPN set up in the live session before installing | Present on the installed system after reboot |
| 9-12 | `cat /etc/grt-os/install.yaml` | Records your choices; no passwords or keys |
| 9-13 | (Snek) TRIM option ticked, SSD | Installs and boots |
| 9-14 | `sudo apt update && sudo apt upgrade` on the installed system, with network and a resolver chosen | Debian updates download and install |
| 9-15 | `hostname` on the installed system, if you kept the installer's default | `grt`, the same generic name as the live system |
| 9-16 | Account page: choose your **time zone** (type in the open list to find it, e.g. `Rome`); install; start the installed system | The panel clock shows your local time; `timedatectl` names your zone. Left at UTC, it shows UTC |
| 9-17 | The boot menu of the installed system (hold Shift or press Esc as it starts if it does not show) | Yellow on black, and the entry is called "GRT Snek OS GNU/Linux" or "GRT Chik OS GNU/Linux" |

## 10. Gaming (Snek)

| ID | Test | Expected |
|---|---|---|
| 10-01 | Install Steam from Flathub (`flatpak install flathub com.valvesoftware.Steam`) | Installs; `flatpak override --system --show com.valvesoftware.Steam` shows `!home`, `!host` and `devices=dri;!all;`, and `flatpak run --command=ls com.valvesoftware.Steam /dev` lists `dri` but no `input`, `snd` or disks |
| 10-04 | In Steam, try to open a file from your Documents folder | Steam cannot see it (that is the sandbox working) |
| 10-05 | Open Flatseal and look at Steam's permissions | Shows the same restrictions, and you can change them |
| 10-02 | Start a game | Runs. Tell us the game, the GPU and the frame rate |
| 10-03 | (Snek, NVIDIA card) On the installed system: GRT Software → Graphics drivers → tick "Install the proprietary NVIDIA driver", choose a one-time password, install, restart; on the blue screen choose Enroll MOK, Continue, Yes, the password, Reboot | `nvidia-smi` names the card; a game runs on it. `sudo journalctl -k \| grep -c DENIED` is `0`. Tell us the card |

## 11. Updates of the browsers themselves

| ID | Test | Expected |
|---|---|---|
| 11-01 | Tor Browser: menu → Help → About | Checks for updates and updates itself. On a live system the update is unpacked in memory: with many programs installed there it runs out of room and fails, and the menu keeps offering "Restart to update". Installed, it works |
| 11-02 | Mullvad Browser: same | Updates itself |
| 11-03 | Firefox ESR / Brave | Updated by `sudo apt upgrade` |

---

## Known gaps in this beta — no need to report these

- GRT Settings shows permissions and changes only the microphone; network settings are changed by
  reopening the installer.
- OCR in GRT Read fails ("Recognise text failed: NetworkError"). Fixed in the GRT programs'
  next release.
- The GRT programs are drawn in their own palettes, not yet in yellow and black.
- GRT Graphs says nothing when a save is refused (a folder other than Documents or Downloads):
  the drawing stays unsaved without a message. The other GRT programs say "Save failed". Fixed
  in the GRT programs' next release.
- No printing, by design: the print service is removed from both systems.
- The four browsers are not confined by AppArmor; they rely on their own sandboxes.
- Tor bridges and Snowflake are blocked by the firewall.
- Encrypted DNS and hotel/train sign-in pages do not mix.
- Bluetooth is in neither image yet (on Chik it never will be).
- Proprietary GPU drivers are never installed by the installer.
- (Chik) `journalctl -p err` shows one line at every boot, "bpf-restrict-fs: Failed to load BPF
  object": systemd trying a feature that Chik's locked-down kernel refuses. Harmless.
- In a virtual machine with QEMU's standard graphics card, the live system's persistence
  passphrase prompt is not drawn: the screen stays black or garbled. Type the passphrase and
  press Enter anyway, or give the machine virtio-gpu. Real hardware and the installed system
  are not affected.
- Both systems have the same desktop wallpaper, the snake flag; Chik does not have its own yet.
- Menus, buttons and dialogs are in ordinary lettering on purpose (test K-08): blackletter is for
  "GRT" and window titles.

## What was already tested, in virtual machines

- **This whole list, by hand, on both systems**, before publishing: every test that a virtual
  machine can do, through the screen and the keyboard as a tester would, plus the automated
  tests. Wi-Fi, battery, suspend on a real lid, real VPN providers and real printers excepted.

So you know where to look hardest. All of this was measured on these two images, in a booted
virtual machine, not read off a configuration file:

- Every program the installer offers installs from the stick with no network: 18 on Snek, 17 on
  Chik. Firefox, Tor Browser, Mullvad Browser and Brave each render a page; KeePassXC, ClamTk and
  Metadata Cleaner each open and stay up; the ten GRT programs run under their AppArmor profiles
  in enforce mode with no denial at all.
- Tor Browser unpacks into the user's home and its tor reaches "Bootstrapped 100%" through the
  firewall's HTTPS exception, with nothing refused.
- With Brave installed beside Firefox, links still open in Firefox.
- (Snek) Flathub is configured, Flatseal is reachable on it through the firewall, and Steam's
  restrictions (`!home`, `!host`, the GPU and no other device) are in force.
- ClamAV's signatures download through the firewall; clamscan finds EICAR and passes a clean file.
- DNS: after choosing Quad9, a packet capture taken outside the machine shows not one packet to
  port 53 and DNS over TLS to Quad9 alone. An ordinary program that tries to send DNS itself, on
  53 or on 853, is refused, measured by a firewall counter (the log is rate limited and can skip
  lines). A resolver given the right address and the
  wrong certificate name resolves nothing. Chik, before a resolver is chosen, sends no DNS at all.
- VPN with a WireGuard server of our own: the tunnel carries traffic, and with it down neither
  that server nor the internet can be reached, on both systems — the kill switch, measured. The
  private key is in NetworkManager's 0600 file and nowhere else.
- The self test passes with everything installed, on both.
- Encrypted persistence made by the installer, on both: from a stick holding only the image, the
  partition goes right after it and opens at the next boot; the home survives, system files do
  not; the resolver chosen comes back, written again from the image; ClamAV's signatures are
  kept and put back. The installer's window did the same on Chik, page by page.
- The ten GRT programs run in a real desktop session, each on the session's bus, under their
  profiles in enforce mode, with no denial at all (beta 5 had 44, measured once the test ran in a
  real session: the theme and a GPU buffer device).
- (Chik) Before a resolver is chosen, a lookup fails in milliseconds and the firewall has
  nothing to refuse (beta 5: 40 seconds and 43 refused packets).
- (Chik) Two builds of the same commit give the same image, byte for byte. (Snek) Not this
  image: one file differed between two builds, the record wget leaves of the hosts it reached
  while a firmware package downloaded its firmware. Removed from every build after beta 6.
- The look, on both: icons drawn as vectors in yellow and black, every window title in
  blackletter (the installer's included), the GTK 3 and GTK 4 themes loading without a single
  error, and an installed system's login screen in the same theme.
- Disk installation (encrypted and plain) boots under Secure Boot.

**Never tested, and what we need from you:** any real hardware at all — Wi-Fi, sound, suspend,
screens, docks — and any real VPN provider.
