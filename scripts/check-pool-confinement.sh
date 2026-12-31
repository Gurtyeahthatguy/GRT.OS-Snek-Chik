#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/check-pool-confinement.sh <pool-dir>
#
# Looks inside every GRT .deb staged for the medium and checks that the
# confinement each release promises is actually in the package.
#
# This exists because of a defect that reached two ISOs. GRT 0.1.1 was
# published, found to be wrong, and published again under the same file names.
# vendor/grt kept the withdrawn packages — they had the right names — and the
# images were built from them. Those packages carried an AppArmor profile that
# named the wrong data directory and, worse, no postinst at all: dpkg installed
# a policy file that nothing ever loaded. Every check in the build passed,
# because every check looked at the manifest, the file names and the pool
# listing. None looked inside a package.
#
# So this looks inside. A profile that is present but never loaded confines
# nothing, and that is indistinguishable from confinement unless someone asks
# the package what it will do when it is installed.
set -euo pipefail

POOL="${1:?usage: check-pool-confinement.sh <pool-dir>}"
[ -d "$POOL" ] || { echo "E: no such directory: $POOL" >&2; exit 1; }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail=0
warn=0
checked=0

# The GRT programs, by the file names their releases publish. The packages GRT
# builds around third-party programs — the signed browser tarballs, Brave's
# policy — sit in the same pool under Debian's naming and are not GRT programs
# with a GRT profile to check: the browsers bring their own sandboxes, and
# docs/GRT-INTEGRATION.md says which of them AppArmor confines and which not.
for deb in "$POOL"/grt-*-linux-x86_64.deb; do
	[ -e "$deb" ] || { echo "E: no GRT release .deb in $POOL" >&2; exit 1; }
	name="$(basename "$deb")"
	pkg="${name%%-[0-9]*}"                   # grt-notes-0.1.1-linux-x86_64.deb -> grt-notes
	checked=$((checked + 1))

	# The last field of each line, with any leading ./ removed: dpkg-deb -c
	# prints paths one way on one version and the other way on another, and a
	# pattern that assumes either turns a present file into a missing one.
	contents="$tmp/contents"
	dpkg-deb -c "$deb" | awk '{print $NF}' | sed 's|^\./||' > "$contents"

	# 1. the profile has to be in the package
	profile="etc/apparmor.d/usr.bin.$pkg"
	if ! grep -Fxq "$profile" "$contents"; then
		echo "FAIL $name: does not ship /$profile"
		fail=1
		continue
	fi

	# 2. and the binary it is supposed to describe
	if ! grep -Fxq "usr/bin/$pkg" "$contents"; then
		echo "FAIL $name: ships no /usr/bin/$pkg"
		fail=1
		continue
	fi

	rm -rf "$tmp/ctrl" "$tmp/root"
	dpkg-deb -e "$deb" "$tmp/ctrl"
	dpkg-deb -x "$deb" "$tmp/root"

	# 3. a postinst that loads this profile, by name
	if [ ! -f "$tmp/ctrl/postinst" ]; then
		echo "FAIL $name: no postinst, so the profile is installed and never loaded"
		fail=1
	elif ! grep -q "apparmor_parser" "$tmp/ctrl/postinst" ||
	     ! grep -q "usr.bin.$pkg" "$tmp/ctrl/postinst"; then
		echo "FAIL $name: postinst does not load /$profile"
		fail=1
	fi

	# 4. and a postrm, so removing the package removes the policy with it
	if [ ! -f "$tmp/ctrl/postrm" ]; then
		echo "FAIL $name: no postrm, so the profile outlives the program"
		fail=1
	fi

	# 5. the profile must attach to the binary that is in the package
	attach="$(awk '/^profile /{print $3; exit}' "$tmp/root/$profile")"
	if [ "$attach" != "/usr/bin/$pkg" ]; then
		echo "FAIL $name: the profile attaches to '$attach'"
		fail=1
	fi

	# 6. The directory WebKitGTK uses is named after the Tauri identifier, and
	#    it needs rwk rather than w: sqlite wants the lock. This is a warning,
	#    not a failure — what a program needs is a judgement about the program,
	#    and this script is only reading its package. The wrong answer here is
	#    the quiet kind, though, so it is said out loud.
	ident="org.grt.${pkg#grt-}"
	if grep -aqF "$ident" "$tmp/root/usr/bin/$pkg"; then
		if ! grep -qE "\.local/share/$ident/\{?,?\*\*?\}? +[a-z]*k" "$tmp/root/$profile"; then
			echo "WARN $name: the binary uses $ident and the profile grants no rwk under ~/.local/share/$ident"
			warn=$((warn + 1))
		fi
	fi

	# 7. and it has to compile, where there is a parser to compile it
	if command -v apparmor_parser >/dev/null 2>&1; then
		abi=""
		[ -f /etc/apparmor.d/abi/4.0 ] && abi="-M /etc/apparmor.d/abi/4.0"
		# shellcheck disable=SC2086
		if ! apparmor_parser -Q $abi "$tmp/root/$profile" >/dev/null 2>&1; then
			echo "FAIL $name: the profile in the package does not compile"
			fail=1
		fi
	fi
done

echo "checked $checked package(s): $( [ $fail = 0 ] && echo "confinement present" || echo "see the failures above" ), $warn warning(s)"
exit $fail
