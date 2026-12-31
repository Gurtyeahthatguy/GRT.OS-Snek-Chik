#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/ci.sh
#
# The checks that need no image and no virtual machine, for every commit:
#
#   1. the installer's tests, in the container its binaries are built in
#   2. every shell script and hook parses; every Python test parses
#   3. every GRT package in vendor/grt carries the confinement it promises
#   4. the wrapper packages built here come out identical twice
#
# Building the two images and booting them (test-iso, test-install,
# test-confinement, test-catalog, test-persistence) is the release gate, run
# on an image that is going to be published: half an hour of build and
# several of KVM each, which this does not pretend to replace.
#
# Written for the continuous integration the public repository will have
# (.github/workflows/ci.yml calls it) and run by hand until then.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ENGINE="${ENGINE:-$(command -v podman || command -v docker)}"
fail=0
step() { printf '\n== %s ==\n' "$*"; }
bad() { echo "FAIL: $*"; fail=1; }

step "1. the installer's tests"
"$ENGINE" build -q -t grt-installer-build:trixie -f "$ROOT/installer/Containerfile" "$ROOT/installer" >/dev/null
out=$("$ENGINE" run --rm -v "$ROOT/installer:/src:Z" grt-installer-build:trixie \
	sh -c 'cargo test --release -q 2>&1') || true
echo "$out" | grep -E "test result|FAILED|panicked" || true
# Passed only when some suite ran tests and none failed.
echo "$out" | grep -q "test result: ok. [1-9]" && ! echo "$out" | grep -qE "test result: FAILED|panicked" \
	|| bad "the installer's tests"

step "2. scripts and hooks parse"
n=0
while IFS= read -r -d '' f; do
	n=$((n + 1))
	case "$(head -n 1 "$f")" in
		*bash*) bash -n "$f" || bad "$f" ;;
		*python*) python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read())' "$f" || bad "$f" ;;
		*sh*) sh -n "$f" || bad "$f" ;;
	esac
done < <(find "$ROOT/scripts" "$ROOT/common" "$ROOT/profiles" "$ROOT/build.sh" \
	-type f \( -name '*.sh' -o -name '*.py' -o -name '*.chroot' -o -name '*.binary' \
	-o -path '*/libexec/grt/*' -o -name build.sh \) -print0)
echo "$n files"

step "3. GRT packages carry their confinement"
"$ROOT/scripts/fetch-grt-packages.sh" --check || bad "GRT package pins"
"$ROOT/scripts/check-pool-confinement.sh" "$ROOT/vendor/grt" || bad "package confinement"

step "4. the wrapper packages are reproducible"
for p in snek chik; do
	a=$(mktemp -d) b=$(mktemp -d)
	"$ROOT/scripts/build-wrappers.sh" "$p" "$a" >/dev/null
	"$ROOT/scripts/build-wrappers.sh" "$p" "$b" >/dev/null
	if diff <(cd "$a" && sha256sum *.deb) <(cd "$b" && sha256sum *.deb) >/dev/null; then
		echo "$p: $(ls "$a" | wc -l) packages, identical twice"
	else
		bad "$p wrappers differ between two builds"
	fi
	rm -rf "$a" "$b"
done

echo
if [ "$fail" -ne 0 ]; then
	echo "CI: FAIL"
	exit 1
fi
echo "CI: PASS"
