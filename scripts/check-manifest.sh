#!/bin/sh
# SPDX-License-Identifier: MIT
# The installer must never offer something the ISO does not carry.
#
#   check-manifest.sh <software.yaml> <staged pool dir> <snek|chik>
#
# Every entry this system offers with `state: available` and a `package:` glob
# must resolve to a real .deb in the staged pool. Fails the build if one does
# not. Entries marked for the other system are not this image's business: Brave
# is Snek's, and a Chik build that demanded it would fail for carrying exactly
# what it is meant not to carry.
set -eu

MANIFEST="${1:?usage: check-manifest.sh <software.yaml> <pool dir> <snek|chik>}"
PKGDIR="${2:?usage: check-manifest.sh <software.yaml> <pool dir> <snek|chik>}"
PROFILE="${3:?usage: check-manifest.sh <software.yaml> <pool dir> <snek|chik>}"

# Deliberately no YAML parser: this runs on the build host and inside a minimal
# container, where python3-yaml would mean python3. The format is ours, and an
# entry is everything from its "  - id:" line to the next entry or category,
# its fields indented four spaces under it — the same reading the pool hook and
# the selftest make. Comments first: a comment reading "not a Debian package: as
# a .deb it drags in WebKitGTK" was once parsed as a package field.
entries=$(awk -v prof="$PROFILE" '
	function flush() {
		if (id != "" && (p == "" || p == prof)) print id "|" st "|" pkg "|" deb
		id = ""; st = ""; p = ""; pkg = ""; deb = ""
	}
	/^[[:space:]]*#/ { next }
	/^  - id:/ { flush(); id = $3; next }
	/^[a-z_]+:/ { flush(); next }
	/^    state:/ { st = $2 }
	/^    profile:/ { p = $2 }
	/^    package:/ { pkg = $2 }
	/^    debian:/ { sub(/^    debian:[[:space:]]*/, ""); deb = $0 }
	END { flush() }
' "$MANIFEST")

echo "$entries" | {
	missing=0
	debs=""
	while IFS='|' read -r id st pkg deb; do
		[ -n "$id" ] || continue
		[ "$st" = available ] || continue
		if [ -n "$pkg" ]; then
			# shellcheck disable=SC2086
			set -- $(find "$PKGDIR" -maxdepth 1 -name "$pkg" 2>/dev/null)
			if [ "$#" -eq 0 ]; then
				echo "  MISSING  $id -> $pkg" >&2
				missing=$((missing + 1))
			fi
		fi
		[ -n "$deb" ] && debs="$debs $deb"
	done
	if [ "$missing" -gt 0 ]; then
		cat >&2 <<MSG

$missing package(s) this system offers as 'available' are not in $PKGDIR.

Either put the .deb there — scripts/fetch-grt-packages.sh for the GRT programs,
scripts/fetch-third-party.sh for the browsers — or set 'state: not_ready' so the
installer shows it in red instead of offering something that cannot install.
MSG
		exit 1
	fi
	# Debian packages are fetched into the pool by the pool hook during the
	# build, not staged beforehand, so they cannot be checked here. Said out
	# loud, so it is never mistaken for checked: the hook fails the build if
	# one does not arrive.
	debs=$(printf '%s\n' $debs | sort -u | tr '\n' ' ')
	[ -n "$debs" ] && echo "not checked here, fetched by the pool hook: $debs"
	echo "manifest ok for $PROFILE: every 'available' entry has a package"
}
