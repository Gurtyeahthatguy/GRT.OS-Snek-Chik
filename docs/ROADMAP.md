# Roadmap

Phases 1–4 produce a single hardened base with no profile split. The fork happens at phase 5,
deliberately late: the shared base must be real before anything diverges, or the two systems
drift into two projects.

| Phase | Work | Applies to | Estimate |
|---|---|---|---|
| 1 | live-build produces a bootable XFCE ISO | common | one weekend |
| 2 | Curated package list, services removed, `ss -tulpn` comes back empty | common | 1–2 weeks |
| 3 | Hardening: firewall, MAC randomization, kernel params, AppArmor, sysctl | common | 2–4 weeks |
| 4 | LUKS persistence | common | 1–2 weeks |
| 5 | **Profile split**: `build.sh snek|chik`, per-profile overlays | both | 1 week |
| 6 | Chik hardening delta: userns off, lockdown, module lockdown, IOMMU, RAM wipe, no swap, VPN kill switch | chik | 2–3 weeks |
| 7 | Flatpak gaming context with preconfigured overrides | snek | 1–2 weeks |
| 8 | Custom installer: core, GTK frontend, both manifests | both | 4–8 weeks |
| 9 | GRT suite integration, GRT Settings panel, branding | both | 1 week |
| 10 | Reproducible builds in CI, both ISOs from one commit | both | 1–2 weeks |

Zero to "two ISOs I actually use": roughly **four to five months part-time** — about one month
more than a single distribution, which is the price of the profile split and the second
hardening pass. Building them separately would have cost twice.

The installer is the largest single item and the one most likely to overrun. It is also the
thing that makes this project worth doing, so it does not get cut.

## The real cost

Building the ISOs is not the hard part. Maintaining them is.

Every Debian CVE, every point release, every broken driver becomes yours. Hobbyist
distributions do not die at the first ISO; they die at month fourteen.

Before starting, the question is not "can we build this" but **"are we willing to rebuild it
every month for the next five years?"** With a group this is more feasible than solo — but it
requires someone who owns maintenance, not just the launch.

That is settled: the GRT Project, with GRT Project as release owner and a weekly on-duty
rota. What is not settled is the rest of the names — the security contact and the installer
owner — and those are a harder prerequisite than any phase above. See
[MAINTENANCE.md](MAINTENANCE.md).
