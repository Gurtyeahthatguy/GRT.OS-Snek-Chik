#!/bin/sh
# SPDX-License-Identifier: MIT
# The installer must never offer something the ISO does not carry.
# Every entry marked `state: available` with a `package:` glob must resolve to a
# real .deb in config/packages.chroot/. Fails the build if it does not.
set -eu

MANIFEST="${1:?usage: check-manifest.sh <software.yaml> <packages.chroot dir>}"
PKGDIR="${2:?usage: check-manifest.sh <software.yaml> <packages.chroot dir>}"

missing=0
state=""
name=""

# Deliberately no YAML parser: this runs inside a minimal build container where
# adding python3-yaml would mean adding python3. The manifest format is ours, and
# these three fields are line-oriented by design.
while IFS= read -r line; do
	# Comments first. A comment reading "not a Debian package: as a .deb it
	# drags in WebKitGTK" was parsed as a package field and reported a missing
	# file that had never been claimed.
	case "$line" in
		\#*|[[:space:]]*\#*) continue ;;
	esac

	case "$line" in
		*"name:"*)    name=${line#*name: } ;;
		*"state:"*)   state=${line#*state: } ;;
		*"package:"*)
			pkg=${line#*package: }
			[ "$state" = "available" ] || continue
			# shellcheck disable=SC2086
			set -- $(find "$PKGDIR" -maxdepth 1 -name "$pkg" 2>/dev/null)
			if [ "$#" -eq 0 ]; then
				echo "  MISSING  ${name} -> ${pkg}" >&2
				missing=$((missing + 1))
			fi
			;;
	esac
done < "$MANIFEST"

if [ "$missing" -gt 0 ]; then
	cat >&2 <<EOF

${missing} package(s) marked 'available' in the manifest are not in ${PKGDIR}.

Either build the .deb and drop it there, or set 'state: not_ready' so the
installer shows it in red instead of offering something that cannot install.
EOF
	exit 1
fi

# Entries that name a Debian package are fetched into the pool by the pool
# hook during the build, not staged beforehand, so they cannot be checked here.
# Said out loud, so it is never mistaken for checked: the hook fails the build
# if one does not arrive.
debs=$(grep -E '^[[:space:]]*debian:' "$MANIFEST" | sed 's/.*debian:[[:space:]]*//' | tr '\n' ' ')
[ -n "$debs" ] && echo "not checked here, fetched by the pool hook: $debs"
echo "manifest ok: every 'available' entry has a package"
