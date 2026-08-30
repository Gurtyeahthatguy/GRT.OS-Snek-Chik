# Licensing

**GRT's own components are MIT.** That covers the build tree, the installer, the hardening
configuration, the Flatpak overrides, the hooks, the branding, and the documentation in this
repository.

## What MIT does not cover

An ISO is an aggregate of thousands of packages under their own licences — the Linux kernel and
most of Debian are GPL-2.0, and that does not change because our tree is MIT. Concretely:

- The **build tree** is MIT. Anyone may fork it, rebrand it, or ship a commercial derivative.
- The **ISO** is a mere aggregation: each package keeps its own licence, and GPL obligations
  (source availability for modified GPL components) apply to those packages, not to ours.
- If a proprietary GPU driver is installed, that is the **user's** choice at install time and
  the blob is fetched from Debian's non-free repository, not redistributed by us. This is why
  it is an installer question rather than a preinstalled package — the licensing follows the
  security reasoning rather than fighting it.
- **Trademarks are not licensed by MIT.** "GRT", "Snek" and "Chik" as names and marks are
  reserved; a fork may use the code and must use its own name. State this in the README, as
  Debian and Firefox both had to learn to.

## Practical consequences

MIT means a company can take this, harden nothing further, add telemetry, and ship it. That is
the accepted cost of MIT and it should be an explicit decision rather than a default. If that
outcome is unacceptable, the alternative is GPL-3.0 for the tree — but MIT maximises the chance
that Bazzite or Kicksecure simply adopt our hardening profile upstream, which
[the README](../README.md) names as a better outcome than maintaining two distributions.

`LICENSE` at the repository root is the MIT text. Every source file carries an SPDX header:

```
# SPDX-License-Identifier: MIT
```
