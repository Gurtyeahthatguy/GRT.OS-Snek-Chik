# GRT Snek OS / GRT Chik OS — 0.1.0 beta 1: what to test

Thank you for testing. This is a **beta**, not a release. It boots, installs and has passed most
of its automated tests in virtual machines, but it has **never run on real hardware** — that is
exactly what we need you for.

| Image | sha256 |
|---|---|
| `grt-snek-os-0.1.0-beta1-amd64.iso` | `19665b2644653eb2823201b47af5315686898519d845bb1f76118e1d57e81cf8` |
| `grt-chik-os-0.1.0-beta1-amd64.iso` | `67d404ad8b00564640ed32b2fcf07f79938e67dd3164187dda763e129bd91b79` |

- **Snek**: daily driver with privacy defaults, gaming (Steam via Flatpak) allowed.
- **Chik**: hardened, no gaming, stricter kernel, no plaintext DNS, VPN kill switch mandatory.

## Before you start

- **Check the checksum** before writing the image: `sha256sum grt-*-beta1-amd64.iso`.
- Write it to a USB stick (`dd`, Balena Etcher, Ventoy). Everything on the stick is erased.
- **Installing to disk erases the whole target disk.** Only do it on a spare machine or a spare
  disk. Do not test the disk installation on a computer with data you care about.
- The live system logs in by itself as `grt`, with no password, and forgets everything at
  power-off.

## How to report

For every problem, send:

1. Which image (Snek or Chik), and the machine: make and model, CPU, GPU, Wi-Fi chip if you
   know it.
2. What you did, what you expected, what happened. A photo of the screen is welcome.
3. The output of the self test, run from a terminal:

       sudo /usr/libexec/grt/selftest > selftest.txt 2>&1

4. If it is about something you installed or configured with the installer:
   `/etc/grt-os/install.yaml` (it contains no passwords or keys — it is safe to share).

Also report what **works**. "Booted fine on a ThinkPad T480, Wi-Fi OK" is useful information.

---

## 1. Boot

- [ ] The stick boots with **UEFI and Secure Boot on** (most laptops since 2015). It must not
      ask you to disable Secure Boot.
- [ ] The stick boots in **legacy BIOS** mode too, if your machine has it.
- [ ] The boot menu shows the right name (GRT Snek OS / GRT Chik OS) and the yellow-on-black
      theme.
- [ ] The desktop appears (XFCE) at the right screen resolution.
- [ ] **Chik only:** the boot is a bit slower (all CPU mitigations, SMT off where needed). Tell us
      if it does not boot at all or freezes.

## 2. Hardware in the live session

- [ ] **Wi-Fi**: networks are listed and you can connect.
- [ ] **Wired network** connects by itself.
- [ ] **Sound** plays (any video, or the system sounds).
- [ ] **Screen**: brightness keys, external monitor, no tearing or black screen.
- [ ] **Touchpad / keyboard layout**.
- [ ] **Chik only:** the camera does not work and there is no Bluetooth — **this is intended**.
      USB devices that need a kernel module and are plugged in *after* boot (e.g. a USB Wi-Fi
      dongle) will not work on Chik — also intended. Plug them in before booting.
- [ ] Run the self test (see above) and send us the result even if everything looks fine.

## 3. The installer ("GRT Software" in the menu)

It opens by itself at first login, and can be opened again from the menu at any time. Nothing is
written until the last page.

- [ ] Every page is readable, nothing is cut off, the Back/Next buttons work.
- [ ] The **summary page** lists what will be done before anything happens.

### 3a. Programs (everything installs offline, from the stick)

Try installing with **the network unplugged**: it must still work.

Browsers:
- [ ] **Firefox ESR** installs and opens web pages.
- [ ] **Tor Browser** installs; the first start unpacks it (takes a moment, ~400 MB). Click
      *Connect*: it must connect to the Tor network.
      Known limitation: Tor bridges and Snowflake are blocked by the firewall.
- [ ] **Mullvad Browser** installs and opens web pages.
- [ ] **Brave** (Snek only) installs and opens web pages. Check that the crypto wallet, Rewards,
      Brave VPN, Leo AI and Brave News are **switched off** (`brave://policy` should list them).
- [ ] With Firefox and Brave both installed, **links still open in Firefox**.
- [ ] Tor Browser is **never** used to open links from other programs.

GRT suite (each module is a separate checkbox):
- [ ] GRT Read, Graphs, Slides, Paper, Notes, Dates, Grid, Tables, Bible: each installs and its
      window opens. Open, edit and save a file in each one you use.

Antivirus:
- [ ] **GRT Sentry** installs and scans a folder.
- [ ] **ClamAV / ClamTk**: after installing, connect to the internet and wait a few minutes for
      the signatures to download (~200 MB). Then scan a folder with ClamTk.
      Test file: the EICAR string from https://www.eicar.org must be detected.

Tools:
- [ ] **KeePassXC**: create a database, save it, reopen it.
- [ ] **Metadata Cleaner**: clean a photo taken with a phone; check that the GPS position is gone.

### 3b. DNS (who answers your name lookups)

- [ ] **Chik:** before choosing a resolver, **no website opens at all** — this is intended.
      Choose Quad9 (or Mullvad, Cloudflare) in the installer: websites must then work.
- [ ] **Snek:** websites work out of the box. Choose Quad9: they must keep working.
- [ ] After choosing an encrypted resolver, in a terminal:
      `resolvectl status | grep -E 'Protocols|Current DNS'` must show `+DNSOverTLS` and the
      server you picked.
- [ ] Try "Your own DNS-over-TLS resolver" with a wrong name (e.g. `9.9.9.9#wrong.example`):
      nothing must resolve. Then set it back.
- [ ] Known limitation: hotel/train Wi-Fi with a sign-in page will not work with an encrypted
      resolver. On Snek you can switch back to "the network's own resolver" to sign in.

### 3c. VPN — **we especially need this tested**, it has not been tested with a real provider

You need a WireGuard configuration file from your VPN provider (Mullvad: Account → WireGuard
configuration; Proton VPN: Downloads → WireGuard configuration; any other WireGuard provider).

- [ ] Pick the provider, choose the file. The page must show the server address, or a clear
      reason why the file was refused.
- [ ] After *Start*, the VPN connects: `ip link show grt-vpn` exists and
      https://mullvad.net/check (or your provider's check page) says you are connected.
- [ ] The VPN reconnects by itself after a reboot of an **installed** system.
- [ ] **Kill switch** (always on in Chik, on by default in Snek): disconnect the VPN
      (`sudo nmcli connection down grt-vpn`). **No website must open** until you reconnect it.
      If anything still loads with the VPN down, that is a serious bug — report it.
- [ ] Snek: untick the kill switch and repeat: websites now open with the VPN down (that is what
      "off" means).
- [ ] Choose "No VPN" in the installer: the VPN is removed and normal browsing works.
- [ ] The file's private key must not appear in `/etc/grt-os/install.yaml`.

### 3d. Installing to a disk (spare machine or spare disk only!)

- [ ] The disk page lists your disks and refuses the USB stick you booted from.
- [ ] Install **with encryption** (default on Chik): at boot the passphrase is asked, the system
      starts, you log in with the account and password you chose.
- [ ] Install **without encryption** (Snek): it boots and logs in.
- [ ] The installed system boots with **Secure Boot on**.
- [ ] On the installed system, `sudo` asks for your password (the live user's passwordless sudo
      must not be there).
- [ ] The DNS choice, the VPN and the programs you installed in the live session are still there
      after installing to disk and rebooting.
- [ ] Machines with **NVMe** disks and with **two disks**: tell us which disk you chose and that
      the other one was left untouched.

## 4. Gaming (Snek only)

- [ ] Flatpak works: installing Steam from Flathub, and Flatseal from the installer.
- [ ] A game starts. Note your GPU and whether you use the open-source or the proprietary driver.

## 5. Privacy checks anyone can do

- [ ] `sudo ss -tulpn` shows nothing listening except on 127.0.0.x.
- [ ] The MAC address changes on every connection (`ip link` before and after reconnecting).
- [ ] In the live session, after a reboot, nothing you did is remembered (unless you set up
      persistence).

## Known gaps in this beta (no need to report these)

- No "GRT Settings" panel yet; settings are changed by reopening the installer.
- Persistence is not a page in the installer yet; it is a command
  (`sudo /usr/libexec/grt/persistence-setup /dev/sdX2`), see `docs/INSTALLER.md`.
- With persistence, the DNS/VPN choices of the live session are not kept across reboots; the
  installed programs are.
- None of the four browsers is confined by AppArmor; they rely on their own sandboxes.
- Tor bridges and Snowflake are blocked by the firewall.
- Proprietary NVIDIA/AMD drivers are not installed by the installer (Snek: `sudo apt install
  nvidia-driver` with the non-free archive enabled; Chik: never).

## What has already been tested (in virtual machines)

So you know where to look hardest:

- All programs install offline from the stick; Firefox, Tor Browser, Mullvad Browser and Brave
  start; Tor Browser's tor reaches 100% through the firewall; ClamAV downloads its signatures
  and detects EICAR; KeePassXC, ClamTk and Metadata Cleaner start.
- Encrypted DNS to Quad9, measured with a packet capture: no plaintext DNS leaves after the
  switch; a resolver with the wrong certificate name resolves nothing; ordinary programs cannot
  send DNS themselves.
- Disk installation (encrypted and plain) boots under Secure Boot — tested on the previous
  build, **not yet repeated on these two images**.
- **Not yet tested at all:** the VPN with a real provider, the kill switch on real hardware, any
  real hardware.
