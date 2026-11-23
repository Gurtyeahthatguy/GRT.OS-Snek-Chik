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
	"GRT.Office|v0.5.0|grt-dates grt-graphs grt-grid grt-notes grt-paper grt-read grt-slides grt-tables"
	"GRT.Sentry|v0.5.0|grt-sentry"
	"GRT.Bible|v0.5.0|grt-bible"
)

total=0
for entry in "${SOURCES[@]}"; do
	IFS='|' read -r repo version names <<<"$entry"
	base="https://github.com/Gurtyeahthatguy/$repo/releases/download/$version"
	sums="$DEST/.sums-$repo"

	echo "$repo $version"
	curl -sSfL --max-time 60 -o "$sums" "$base/SHA256SUMS"

	# Kept files are kept by checksum, never by name, and this is the defect
	# that made it matter: 0.1.1 was published, found to be wrong, and
	# published again under the same file names. A cache keyed on the name
	# would have gone on handing out the withdrawn packages for as long as
	# the file sat on disk — and it did, into an ISO.
	for n in $names; do
		f="$n-${version#v}-linux-x86_64.deb"
		want=$(awk -v f="$f" '$2 == f {print $1}' "$sums")
		if [ -z "$want" ]; then
			echo "  E: $f is not listed in $repo's SHA256SUMS" >&2
			exit 1
		fi
		if [ -f "$DEST/$f" ] && [ "$(sha256sum "$DEST/$f" | cut -d' ' -f1)" = "$want" ]; then
			echo "  have $f"
		elif [ -f "$DEST/$f" ]; then
			echo "  stale $f — the release no longer publishes these bytes"
			curl -sSfL --max-time 300 -o "$DEST/$f" "$base/$f"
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

# Written from SOURCES rather than restated beside it: the line this replaces
# named the versions a second time, and a list stated twice is a list that
# disagrees with itself the first time only one copy is edited.
for entry in "${SOURCES[@]}"; do
	IFS='|' read -r repo version _ <<<"$entry"
	printf '%s=%s ' "$repo" "$version"
done | sed 's/ $/\n/' > "$DEST/.versions"
echo "ok: $total package(s) in vendor/grt ($(du -sh "$DEST" | cut -f1))"
