#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/fetch-grt-packages.sh
#
# Downloads every GRT application from its own release and verifies each one
# against the SHA256SUMS published beside it. They land in vendor/grt/, which is
# not in version control: binaries do not belong in this repository, and the
# releases are the single source of truth for what a version contains.
#
# The build refuses to proceed if a checksum does not match. These packages go
# inside an operating system image that claims to be verifiable; taking them on
# trust would make that claim false at the first step.
#
# Each program is its own repository and its own release, so each has its own
# SHA256SUMS and each is verified separately. A single combined check would pass
# as long as one file matched.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT/vendor/grt"
mkdir -p "$DEST"

# repo|version|space-separated package basenames (without the version and suffix)
SOURCES=(
	"GRT.Office|v0.1.1|grt-dates grt-graphs grt-grid grt-notes grt-paper grt-read grt-slides grt-tables"
	"GRT.Sentry|v0.1.1|grt-sentry"
	"GRT.Bible|v0.1.1|grt-bible"
)

total=0
for entry in "${SOURCES[@]}"; do
	IFS='|' read -r repo version names <<<"$entry"
	base="https://github.com/Gurtyeahthatguy/$repo/releases/download/$version"
	sums="$DEST/.sums-$repo"

	echo "$repo $version"
	curl -sSfL --max-time 60 -o "$sums" "$base/SHA256SUMS"

	for n in $names; do
		f="$n-${version#v}-linux-x86_64.deb"
		if [ -f "$DEST/$f" ]; then
			echo "  have $f"
		else
			echo "  get  $f"
			curl -sSfL --max-time 300 -o "$DEST/$f" "$base/$f"
		fi
		total=$((total + 1))
	done

	# Verified per repository, against that repository's own sums.
	( cd "$DEST" && grep -F "linux-x86_64.deb" "$sums" | sha256sum -c - )
	rm -f "$sums"
done

printf '%s\n' "office=v0.1.1 sentry=v0.1.1 bible=v0.1.1" > "$DEST/.versions"
echo "ok: $total package(s) in vendor/grt ($(du -sh "$DEST" | cut -f1))"
