#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/check-reproducible.sh chik
#
# Builds the same profile twice and compares the two images.
#
# docs/ARCHITECTURE.md promises that anyone can verify a published ISO against
# the published source. That is only true if the same commit produces the same
# bytes, and the only way to know is to do it twice and look.
#
# Takes about half an hour. It is not part of the normal build for that reason,
# and it is the kind of claim that quietly stops being true, so run it before
# publishing anything.
set -euo pipefail

PROFILE="${1:?usage: check-reproducible.sh snek|chik}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

# The tree must be clean, and this is not pedantry — it is the defect that made
# the first run of this script lie.
#
# The images are built from the working tree. SOURCE_DATE_EPOCH is taken from
# the last commit. Edit a file without committing it and the two builds can
# straddle the edit: different content, identical recorded timestamps, nothing
# in either image saying they came from different sources. The first run of
# this script did exactly that and reported "NOT reproducible" about a
# comparison of two different trees.
#
# A published image is supposed to be checkable against a commit. If the tree
# is dirty there is no commit that describes what was built, so there is
# nothing to check against and nothing worth measuring.
dirty="$(git -C "$ROOT" status --porcelain)"
if [ -n "$dirty" ] && [ "${GRT_ALLOW_DIRTY:-0}" != "1" ]; then
	echo "E: the working tree is not clean, so there is no commit that describes" >&2
	echo "   what would be built, and a result either way would mean nothing:" >&2
	echo "$dirty" | sed 's/^/     /' >&2
	echo "   commit first, or set GRT_ALLOW_DIRTY=1 to measure anyway." >&2
	exit 1
fi

keep="$ROOT/out/repro-$PROFILE-first.iso"

# The guard above runs once, and the second build happens half an hour later.
# Anything edited in between lands in it, which is exactly how the first run of
# this script came to compare two different trees. So the state is recorded
# now and checked again before and after the second build.
state() { git -C "$ROOT" rev-parse HEAD; git -C "$ROOT" status --porcelain; }
before="$(state)"
unmoved() {
	if [ "$(state)" != "$before" ]; then
		echo "E: the tree changed during the run, so the two builds are not" >&2
		echo "   builds of the same thing and comparing them means nothing." >&2
		exit 1
	fi
}

echo "== first build =="
./build.sh "$PROFILE"
first=$(ls -t out/grt-"$PROFILE"-os-*.iso | head -1)
cp "$first" "$keep"
a=$(sha256sum "$keep" | cut -d' ' -f1)
echo "   $a"

echo
unmoved
echo "== second build =="
./build.sh "$PROFILE"
second=$(ls -t out/grt-"$PROFILE"-os-*.iso | head -1)
unmoved
b=$(sha256sum "$second" | cut -d' ' -f1)
echo "   $b"

echo
if [ "$a" = "$b" ]; then
	echo "reproducible: both builds of $(git log -1 --format=%h) produced the same image"
	rm -f "$keep"
	exit 0
fi

echo "NOT reproducible: the same commit produced two different images."
echo
# What differs, rather than only that something does. Without this the next
# person starts from nothing.
if command -v diffoscope >/dev/null 2>&1; then
	echo "running diffoscope (this is slow); summary follows"
	diffoscope --max-report-size 200000 --text - "$keep" "$second" 2>/dev/null | head -60 || true
else
	echo "install diffoscope for a full breakdown:  sudo apt install diffoscope"
	echo
	# Equal sizes and different hashes is where the first investigation
	# stopped, and stopping there is what let a broken comparison stand. cmp
	# and dd are always present and they say where and what, which is enough
	# to recognise the usual suspects: a timestamp, a UUID, or — as it turned
	# out — two different source trees.
	echo "sizes: $(stat -c%s "$keep") vs $(stat -c%s "$second")"
	echo
	echo "ISO volume creation timestamp (should be SOURCE_DATE_EPOCH in both):"
	for iso in "$keep" "$second"; do
		printf '  %s  %s\n' "$(dd if="$iso" bs=1 skip=33581 count=17 status=none)" "$iso"
	done
	echo
	echo "first differing byte ranges:"
	cmp -l "$keep" "$second" 2>/dev/null | awk '
		{o = $1 - 1
		 if (prev == "" || o > prev + 1) {
			if (prev != "") printf "  %d-%d (%d bytes)\n", start, prev, prev - start + 1
			if (++n > 10) exit
			start = o
		 }
		 prev = o}
		END {if (prev != "" && n <= 10) printf "  %d-%d (%d bytes)\n", start, prev, prev - start + 1}'
	first_diff=$(cmp "$keep" "$second" 2>/dev/null | sed 's/.*byte \([0-9]*\).*/\1/')
	if [ -n "$first_diff" ]; then
		at=$(( first_diff > 64 ? first_diff - 64 : 0 ))
		echo
		echo "around the first difference (offset $at):"
		for iso in "$keep" "$second"; do
			echo "  $iso"
			dd if="$iso" bs=1 skip="$at" count=128 status=none | xxd | sed 's/^/    /'
		done
	fi
fi
echo
echo "first build kept at $keep"
exit 1
