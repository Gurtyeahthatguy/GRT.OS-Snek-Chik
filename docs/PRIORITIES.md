# Priorities

When goals conflict, higher wins. This list is the tie-breaker for every design argument.

## GRT Snek OS

1. Security / Privacy
2. OpSec
3. Gaming
4. Ease of use
5. Lightweightness

## GRT Chik OS

1. Security / Privacy
2. OpSec
3. Ease of use
4. Lightweightness

Chik is not "Snek with Steam uninstalled". Removing gaming removes the one thing Snek had to
concede to, which lets a whole class of restrictions become defaults — see
[ARCHITECTURE.md](ARCHITECTURE.md).

## Agreed trade-offs

| Sacrificed | For | Boundary | Applies to |
|---|---|---|---|
| Some OpSec | Gaming | Only inside the isolated gaming context | Snek |
| Some lightweightness | Security | AppArmor everywhere, XFCE instead of a bare WM | Both |
| Some ease of use | Privacy | The installer asks instead of picking silently | Both |
| Hardware compatibility | Security | Open drivers only, no proprietary blobs | Chik |
| Application compatibility | Security | No unprivileged user namespaces, no Flatpak | Chik |

## What "sacrificing some OpSec" actually means

OpSec does not degrade gradually. Either two activities are linkable or they are not. A single
shared identifier — same account, same MAC, same session — links everything on that side.

So the trade-off is not "the whole system is slightly less anonymous". It is:

> Gaming lives in a separate, explicitly non-anonymous context. Outside it, OpSec remains full
> and non-negotiable.

The user is told this in plain words. It is not hidden behind a setting.

Chik does not make this trade at all, which is the entire reason it exists as a separate
profile rather than a checkbox.
