#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Build a GRT OS image.
#
#   ./build.sh snek
#   ./build.sh chik
#
# The build runs inside a pinned Debian container, never on the host: this machine
# is Ubuntu, whose live-build carries different patches, and an ISO that depends on
# which laptop built it is not a reproducible ISO.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROFILE="${1:-}"
IMAGE="grt-os-build:trixie"

case "$PROFILE" in
	snek|chik) ;;
	*) echo "usage: $0 snek|chik" >&2; exit 2 ;;
esac

ENGINE="$(command -v podman || command -v docker || true)"
export ENGINE
if [ -z "$ENGINE" ]; then
	cat >&2 <<'EOF'
No podman or docker found. Install podman:

    sudo apt install podman

The build cannot run on this host directly: it is Ubuntu, and Ubuntu's live-build
is patched differently from Debian's. See docs/ARCHITECTURE.md.
EOF
	exit 1
fi

# ---- assemble the build tree: common, then the profile overlay -------------
# A profile may add files and tighten settings. It may never loosen something
# from common/ — if it needs to, that setting belongs in both profiles
# explicitly, not in common. See docs/ARCHITECTURE.md.
BUILD="$ROOT/.build/$PROFILE"
# Under rootless podman, files the build created as root-in-container belong to a
# subuid on the host, and a plain rm cannot touch them. `podman unshare` re-enters
# that user namespace so the cleanup runs as the same uid that made them.
if [ -d "$BUILD" ]; then
	rm -rf "$BUILD" 2>/dev/null \
		|| "$ENGINE" unshare rm -rf "$BUILD" 2>/dev/null \
		|| { echo "cannot remove $BUILD — try: $ENGINE unshare rm -rf '$BUILD'" >&2; exit 1; }
fi
mkdir -p "$BUILD/config"

cp -a "$ROOT/common/auto" "$BUILD/auto"
for d in package-lists includes.chroot hooks; do
	if [ -d "$ROOT/common/$d" ]; then
		cp -a "$ROOT/common/$d" "$BUILD/config/$d"
	fi
done
for d in package-lists includes.chroot hooks flatpak-overrides; do
	src="$ROOT/profiles/$PROFILE/$d"
	if [ -d "$src" ]; then
		mkdir -p "$BUILD/config/$d"
		cp -a "$src/." "$BUILD/config/$d/"
	fi
done

mkdir -p "$BUILD/config/packages.chroot"
"$ROOT/scripts/check-manifest.sh" \
	"$ROOT/installer/manifests/software.yaml" \
	"$BUILD/config/packages.chroot" || {
		echo
		echo "Phase 1 note: the GRT .deb packages are not built yet, so this is expected"
		echo "until the Tauri bundler output is wired in. Set GRT_SKIP_MANIFEST=1 to go on."
		[ "${GRT_SKIP_MANIFEST:-0}" = "1" ] || exit 1
	}

# shellcheck source=/dev/null
. "$ROOT/profiles/$PROFILE/profile.env"

# ---- build ----------------------------------------------------------------
"$ENGINE" build -t "$IMAGE" -f "$ROOT/Containerfile" "$ROOT"

"$ENGINE" run --rm --privileged \
	-v "$BUILD:/build:Z" \
	-e GRT_PROFILE="$PROFILE" \
	-e GRT_ARCHIVE_AREAS="$GRT_ARCHIVE_AREAS" \
	"$IMAGE" \
	bash -c 'set -e; cd /build; lb clean --purge >/dev/null 2>&1 || true; lb config; lb build'

mkdir -p "$ROOT/out"
ISO="$ROOT/out/grt-$PROFILE-os-$(date +%Y%m%d)-amd64.iso"
mv "$BUILD"/live-image-amd64.hybrid.iso "$ISO"
( cd "$ROOT/out" && sha256sum "$(basename "$ISO")" > "$(basename "$ISO").sha256" )

echo
echo "built: $ISO"
echo "sha256: $(cut -d' ' -f1 < "$ISO.sha256")"
