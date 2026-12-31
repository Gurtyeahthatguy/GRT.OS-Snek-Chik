# Security

GRT Snek OS and GRT Chik OS are built to be trusted with a laptop that may be lost, stolen or
inspected. A flaw in them is reported privately, answered within 72 hours, and fixed in a
rebuilt image before it is described in public.

## Reporting a vulnerability

Use the repository's private vulnerability reporting: on its GitHub page, **Security →
Report a vulnerability**. The report is seen only by the project's maintainers and by you,
and stays private until a fixed image is out. Before the repository is public, a beta tester
reports to whoever gave them the image, and says that it is a security report.

Please include the image's file name and its sha256, what you did, what happened, and what
you expected. A report needs no proof of concept: "this file is world-readable and should
not be" is enough.

Do not open a public issue for a vulnerability, and do not post it in a group chat.

## What counts

In scope, because this project wrote it or chose it:

- the hardening: the firewall rules, the kernel and sysctl settings, the module lock, the
  services removed or masked, AppArmor's mode, the boot options
- the installer: anything it writes, anything it runs as root, anything it records, and every
  refusal it is supposed to make (a disk it should not erase, a secret it should not keep)
- encrypted persistence: what it keeps, what it must not keep, and what comes back at boot
- the DNS and VPN setup: a query or a packet that leaves by a way the firewall should refuse
- the AppArmor profiles of the GRT programs as these images load them
- the third-party wrappers (Tor Browser, Mullvad Browser, Brave): how they are fetched,
  checked and installed

Out of scope here, and reported where they are fixed:

- a flaw in a Debian package: to Debian's security team, team@security.debian.org
- a flaw in a GRT program itself: to that program's own project
- a flaw in Tor Browser, Mullvad Browser or Brave: to their makers

When unsure, report it here: forwarding a report is cheap, losing one is not.

## What these systems do not promise

They do not make anyone anonymous, they do not protect a machine that is running and unlocked
in someone else's hands, and they are not built to withstand an adversary with a state's
resources. Reports that they fall short of that are welcome, but are not vulnerabilities:
the README and the installer's first page say so. For that threat, use Tails or Qubes OS.

## Supported versions

Only the newest image of each system. A fix is a new image, not a patch to an old one: these
are live systems rebuilt from Debian with every release.

| Version | Supported |
|---|---|
| 0.1.0 | yes |
| 0.1.0 betas and Full Beta | no: install 0.1.0 |

## Checking a download

Every image is listed with its sha256 in `SHA256SUMS`, next to it.

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

Each image you have must say `OK`. Anything else, including a missing line, means the file is
not the one published: do not use it.

`SHA256SUMS` is not signed yet. Until it is, a checksum proves the download is intact, not who
made it: get the file and its checksum from the same person you trust to give you the image.
The signing key, who holds it and how to check its signature will be written here when
signing begins.
