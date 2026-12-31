#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/fetch-grt-packages.sh [--from DIR]...   put the pinned packages in vendor/grt
#   ./scripts/fetch-grt-packages.sh --check           only check what is there
#
# Every GRT package pinned in packages/grt.lock, from its release on GitHub or,
# with --from, from a folder on this machine that has it. Each is checked against
# the pin before it is kept. They land in vendor/grt/, which is not in version
# control: binaries do not belong in this repository.
#
# These packages go inside an operating system image that claims to be
# verifiable; taking them on trust would make that claim false at the first step.
# Files are known by checksum, never by name: 0.1.1 was published, found to be
# wrong, and published again under the same file names, and a cache keyed on the
# name put the withdrawn packages into an ISO.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="$ROOT/vendor/grt"
LOCK="$ROOT/packages/grt.lock"

check=0
from=()
while [ $# -gt 0 ]; do
	case "$1" in
		--check) check=1; shift ;;
		--from) from+=("${2:?--from needs a folder}"); shift 2 ;;
		*) echo "usage: $0 [--check | --from DIR ...]" >&2; exit 2 ;;
	esac
done
mkdir -p "$DEST"

is() { [ -f "$1" ] && [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]; }

bad=0
total=0
declare -A pinned
while IFS='|' read -r repo version _commit file sum; do
	case "$repo" in ''|'#'*) continue ;; esac
	pinned["$file"]=1
	total=$((total + 1))
	if is "$DEST/$file" "$sum"; then
		continue
	elif [ "$check" = 1 ]; then
		echo "E: vendor/grt/$file is missing or is not the pinned file" >&2
		bad=1
		continue
	fi
	got=""
	for dir in ${from[@]+"${from[@]}"}; do
		is "$dir/$file" "$sum" && { cp "$dir/$file" "$DEST/$file"; got=1; echo "  copied $file"; break; }
	done
	[ -n "$got" ] && continue
	tmp="$DEST/.part"
	url="https://github.com/Gurtyeahthatguy/$repo/releases/download/$version/$file"
	if ! curl -sSfL --max-time 300 -o "$tmp" "$url"; then
		echo "E: cannot get $file from the $repo $version release" >&2
		bad=1
	elif is "$tmp" "$sum"; then
		mv "$tmp" "$DEST/$file"
		echo "  got $file"
	else
		echo "E: $file in the $repo $version release is not the pinned file" >&2
		bad=1
	fi
	rm -f "$tmp"
done < "$LOCK"

# The build copies every package in the folder, so one left from an older
# version would go on the medium beside the new one.
for f in "$DEST"/*.deb; do
	[ -f "$f" ] || continue
	[ -n "${pinned[$(basename "$f")]:-}" ] || { echo "E: vendor/grt/$(basename "$f") is not in packages/grt.lock: move it away" >&2; bad=1; }
done
[ "$total" -gt 0 ] || { echo "E: packages/grt.lock pins nothing" >&2; exit 1; }
[ "$bad" = 0 ] || exit 1
echo "ok: $total GRT package(s), each the pinned file"
