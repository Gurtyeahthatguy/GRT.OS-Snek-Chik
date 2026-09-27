#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/fetch-grt-packages.sh
#
# Downloads the GRT suite .deb packages from their release and verifies them
# against the published SHA256SUMS. They land in vendor/grt/, which is not in
# version control: binaries do not belong in this repository, and the release is
# the single source of truth for what a given version contains.
#
# The build refuses to proceed if a file here does not match its checksum. These
# packages go inside an operating system image that claims to be verifiable;
# taking them on trust would make that claim false at the first step.
set -euo pipefail

REPO="Gurtyeahthatguy/GRT.Office"
VERSION="${GRT_SUITE_VERSION:-v0.1.0}"
MODULES="dates graphs grid notes paper read slides tables"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT/vendor/grt"
BASE="https://github.com/$REPO/releases/download/$VERSION"

mkdir -p "$DEST"
cd "$DEST"

echo "fetching GRT suite $VERSION from $REPO"
curl -sSLO --max-time 60 "$BASE/SHA256SUMS"

for m in $MODULES; do
	f="grt-$m-${VERSION#v}-linux-x86_64.deb"
	if [ -f "$f" ]; then
		echo "  have $f"
	else
		echo "  get  $f"
		curl -sSLO --max-time 180 "$BASE/$f"
	fi
done

echo "verifying"
grep "linux-x86_64.deb" SHA256SUMS | sha256sum -c -

printf '%s\n' "$VERSION" > .version
echo "ok: $(ls -1 ./*.deb | wc -l) packages in vendor/grt ($(du -sh . | cut -f1))"
