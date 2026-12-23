# Maintenance

Maintenance is owned by the GRT Project. This document turns that into a mechanism,
because "the group maintains it" is not a plan — it is diffusion of responsibility, and it is
the specific way hobbyist distributions die.

## The rule

**Every week, exactly one named person is on duty.** Not the group. One name, on a rota, posted
where everyone can see it. On-duty means: watch the Debian security announce list, rebuild if
needed, publish or explicitly decide not to, and say in the channel that the week was handled —
including when the answer is "nothing to do".

A silent week is a failure even if nothing was wrong, because silence is indistinguishable from
absence.

## Roles

| Role | Who | Responsibility |
|---|---|---|
| Release owner | GRT Project | Final call on what ships. Breaks ties. Cannot be on the rota every week |
| On-duty maintainer | rota | The week's CVEs, rebuilds, and the status message |
| Security contact | one named person + one backup | Answers GitHub's private vulnerability reports (`SECURITY.md`), which must be switched on in the repository's settings at the first push. Must answer within 72h |
| Installer owner | one person | The installer is the largest and most fragile component; it needs a specific owner |

## Bus factor

**Minimum two people can build and publish a signed ISO end to end.** If only one can, the
project is one person's availability away from dead, regardless of how many people are in the
group.

Test this by having the *other* person do a release, not by assuming they could.

## What the work actually is

- Debian point release: rebuild both ISOs, smoke test, publish — a few hours, ~4×/year
- Kernel or userspace CVE affecting the base: rebuild and publish — unpredictable, assume monthly
- Broken proprietary driver after a kernel bump (Snek only): the most common recurring failure
- Flatpak runtime updates breaking the gaming overrides (Snek only)
- Installer bugs, which arrive as data-loss reports and must be treated as such
- The browsers in `packages/third-party.lock`: Tor Browser and Mullvad Browser release
  roughly monthly, Brave every few weeks. A copy on the medium updates itself the first time
  it is online — Tor Browser and Mullvad Browser by their own updaters, Brave through apt
  from Brave's repository — but every release with an older pin hands its users a browser
  with published holes until then. Each image release moves the pins: new version, URL and
  sha256 in the lock, then `./scripts/fetch-third-party.sh`, which refuses a pin that its
  publisher's signature does not vouch for

The profile split keeps this at roughly 1.2× a single distribution rather than 2× — see
[ARCHITECTURE.md](ARCHITECTURE.md). That ratio only holds if nobody adds a profile-specific
change that cannot be expressed as an overlay.

## The honest checkpoint

Set a date twelve months after the first public ISO. On that date, answer in writing:

1. Did every week have a named on-duty person, and did they report?
2. Can two people still build and sign a release?
3. Is anyone using it besides us?

If the answer to any of these is no, the correct move is to stop publishing ISOs and contribute
the hardening profile and the GRT suite integration upstream to Kicksecure or Bazzite. That is
a success condition, not a failure — the MIT licence exists to make it possible. See
[LICENSING.md](LICENSING.md).

Deciding this in advance, while nobody is tired or defensive, is much cheaper than deciding it
at month fourteen.
