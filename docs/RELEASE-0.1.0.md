# GRT Snek OS and GRT Chik OS 0.1.0

The first release of both systems: Debian 13 on a USB stick, started live or installed to disk.

- **Snek**: a daily driver with privacy defaults. Gaming, through Flatpak, is allowed.
- **Chik**: a hardened workstation. No gaming, a locked-down kernel, no plaintext DNS, and a VPN
  only with a kill switch.

## Before you use it

- **It has been tested in virtual machines, not yet on many real computers.** Wi-Fi, sound,
  suspend and screens may misbehave on yours; please report what does.
- **It does not make you anonymous.** If you need protection from an adversary with a state's
  resources, use Tails or Qubes OS.
- **Coming from a beta or a Full Beta: install again.** Full Beta images built before 31 December
  2026 left the live session's root access on the installed disk.

## Check the download, then write it to a stick

In the folder with the image and `SHA256SUMS`:

```bash
sha256sum --check --ignore-missing SHA256SUMS
```

It has to say `OK`. `SHA256SUMS` is not signed yet: it tells you that the download is whole, not
who made it. Then write the image to a USB stick of 4 GB or more, which **erases the stick**, with a
tool that writes it unchanged (balenaEtcher, GNOME Disks, Rufus in DD mode).

Start from the stick with Secure Boot on or off. The live session needs no password; its own is
`live`. Programs, DNS, VPN, persistence and the installation to disk are all in **GRT Software**,
which opens by itself.

## What is in it

- The ten GRT programs at 1.0.0: Paper, Grid, Slides, Graphs, Notes, Dates, Tables, Read, Bible and
  Sentry. Each is installed only if you choose it, without a network, and runs confined by AppArmor.
- Firefox ESR, Tor Browser, Mullvad Browser, ClamAV, ClamTk, KeePassXC and Metadata Cleaner; on
  Snek also Brave and, from Flathub, Steam and Flatseal.
- A firewall closed in both directions, DNS over TLS, WireGuard from any provider's file.
- Encrypted persistence on the stick, and encrypted installation to disk.
- GRT Settings: what each GRT program may do, and what the firewall lets through.
- On Snek, the proprietary NVIDIA driver with the Secure Boot key it needs, if you ask for it.

## Changed since the Full Beta of 23 December

- An installed system keeps nothing of the live session's root access and automatic login.
- The installer no longer offers a disk that is in use through LUKS or LVM, and it stops when a
  program fails to install instead of going on to the disk.
- The fail-safe entry of the boot menu has the same protections as the normal one.
- The addresses GRT Sentry blocks stay blocked after a restart, and after a change of DNS or VPN.
- The GRT programs are the 1.0.0 releases.

## Known limits

- The NVIDIA driver has never been tried on a real card.
- The VPN has never been tried with a real provider.
- The four browsers are not confined by AppArmor; they rely on their own sandboxes.
- Tor bridges and Snowflake are blocked by the firewall.
- GRT Read finds the words of a scan only after you save the file, close it and open it again.
- On Chik a USB stick plugged in after the start may not be seen: plug it in before.
- Encrypted DNS and the sign-in pages of hotels and trains do not mix.
- No printing, by design. No Bluetooth: not yet on Snek, never on Chik.

## Reporting

A bug: an issue in this repository, with the name of the image and what you did. A vulnerability:
privately, as [SECURITY.md](../SECURITY.md) says.

The images are built from commit dd38222, the one the tag `v0.1.0` names, and two builds of it gave
the same bytes. The GRT packages inside are pinned in `packages/grt.lock`.
