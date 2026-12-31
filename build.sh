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
# rootfs/ holds the squashfs exclude list, which is the only hook-proof place
# to drop a file: see common/rootfs/excludes for what that means and why.
# bootloaders/ holds splash.svg, which live-build rasterises into the two boot
# screens — 640x480 for isolinux and 800x600 for grub — substituting
# @LB_ISO_APPLICATION@ with this profile's name as it goes.
for d in package-lists includes.chroot hooks rootfs bootloaders; do
	if [ -d "$ROOT/common/$d" ]; then
		cp -a "$ROOT/common/$d" "$BUILD/config/$d"
	fi
done
for d in package-lists includes.chroot hooks bootloaders; do
	src="$ROOT/profiles/$PROFILE/$d"
	if [ -d "$src" ]; then
		mkdir -p "$BUILD/config/$d"
		cp -a "$src/." "$BUILD/config/$d/"
	fi
done
# Flatpak's system-wide overrides, where Flatpak reads them. They used to be
# copied to config/flatpak-overrides, a directory live-build has never heard
# of, so Steam's restrictions — no home, no host, the GPU and nothing else —
# were described in the design, kept in this repository, and absent from every
# image built.
if [ -d "$ROOT/profiles/$PROFILE/flatpak-overrides" ]; then
	mkdir -p "$BUILD/config/includes.chroot/var/lib/flatpak/overrides"
	cp -a "$ROOT/profiles/$PROFILE/flatpak-overrides/." "$BUILD/config/includes.chroot/var/lib/flatpak/overrides/"
fi

# The selftest and anything else that needs to know which system it is running on
# reads this file. Written here rather than in a hook so it cannot disagree with
# the profile that was actually built.
mkdir -p "$BUILD/config/includes.chroot/etc/grt-os"
printf '%s\n' "$PROFILE" > "$BUILD/config/includes.chroot/etc/grt-os/profile"
# The version, from the one file that states it. os-release is written from
# this inside the image, so the system's own name for itself and the tag a
# release is cut from cannot say different things.
tr -d '[:space:]' < "$ROOT/VERSION" > "$BUILD/config/includes.chroot/etc/grt-os/version"
grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' "$BUILD/config/includes.chroot/etc/grt-os/version" \
	|| { echo "VERSION must be x.y.z, not '$(cat "$ROOT/VERSION")'" >&2; exit 1; }

# The build container, first: the installer, the browser packages and the image
# are all made inside it.
"$ENGINE" build -q -t "$IMAGE" -f "$ROOT/Containerfile" "$ROOT" >/dev/null

# ---- build and stage this profile's installer -------------------------------
# Compiled inside Debian trixie against the same GTK and glibc the image has.
# Only this profile's binary is staged: Snek's ISO carries grt-installer-snek
# and Chik's carries grt-installer-chik, and neither contains the other.
if [ "${GRT_SKIP_INSTALLER:-0}" = "1" ]; then
	echo "GRT_SKIP_INSTALLER=1: building without the installer"
else
	"$ENGINE" build -q -t grt-installer-build:trixie -f "$ROOT/installer/Containerfile" "$ROOT/installer" >/dev/null
	"$ENGINE" run --rm -v "$ROOT/installer:/src:Z" grt-installer-build:trixie \
		cargo build --release --bin "grt-installer-$PROFILE" --bin grt-settings >/dev/null 2>&1 || {
			echo "the installer did not build; fix that before shipping an image without it" >&2
			exit 1
		}
	BIN="$ROOT/installer/target/release/grt-installer-$PROFILE"
	[ -x "$BIN" ] || { echo "no installer binary at $BIN" >&2; exit 1; }

	mkdir -p "$BUILD/config/includes.chroot/usr/bin" \
	         "$BUILD/config/includes.chroot/usr/share/grt/installer"
	cp "$BIN" "$BUILD/config/includes.chroot/usr/bin/grt-installer-$PROFILE"
	# A stable name for the menu entry and the first-run hook, so neither has to
	# know which system it is on.
	ln -sf "grt-installer-$PROFILE" "$BUILD/config/includes.chroot/usr/bin/grt-software"
	cp "$ROOT/installer/manifests/software.yaml" \
	   "$BUILD/config/includes.chroot/usr/share/grt/installer/software.yaml"
	echo "staged grt-installer-$PROFILE ($(du -h "$BIN" | cut -f1))"
	# GRT Settings: one binary for both systems, which reads /etc/grt-os/profile.
	SET="$ROOT/installer/target/release/grt-settings"
	[ -x "$SET" ] || { echo "no grt-settings binary at $SET" >&2; exit 1; }
	cp "$SET" "$BUILD/config/includes.chroot/usr/bin/grt-settings"
	echo "staged grt-settings ($(du -h "$SET" | cut -f1))"
fi

# ---- stage the GRT suite packages ------------------------------------------
# They are staged as files, not as packages.chroot: anything in packages.chroot
# is installed into the image, and this system starts with no GRT programs. The
# chroot hook turns these into a local apt repository the installer uses later.
VENDOR="$ROOT/vendor/grt"
if [ -d "$VENDOR" ] && [ -n "$(find "$VENDOR" -maxdepth 1 -name '*.deb' -print -quit)" ]; then
	"$ROOT/scripts/fetch-grt-packages.sh" --check || {
		echo "vendor/grt is not what packages/grt.lock pins; run ./scripts/fetch-grt-packages.sh" >&2
		exit 1
	}
	mkdir -p "$BUILD/config/includes.chroot/usr/share/grt/pool"
	cp "$VENDOR"/*.deb "$BUILD/config/includes.chroot/usr/share/grt/pool/"
	echo "staged $(find "$VENDOR" -maxdepth 1 -name '*.deb' | wc -l) GRT package(s) from vendor/grt"
elif [ "${GRT_SKIP_SUITE:-0}" = "1" ]; then
	# The pool hook fails loudly on a missing pool rather than skipping, which is
	# the right behaviour when the suite is expected. When it is deliberately not,
	# the hook has no work to do and is removed instead of taught to be quiet.
	rm -f "$BUILD/config/hooks/normal/0500-grt-pool.hook.chroot"
	echo "GRT_SKIP_SUITE=1: building without the suite pool"
else
	cat >&2 <<'EOF'
No GRT packages in vendor/grt.

    ./scripts/fetch-grt-packages.sh

downloads them from their releases and checks each against packages/grt.lock.
Set GRT_SKIP_SUITE=1 to build an image without the suite.
EOF
	exit 1
fi

mkdir -p "$BUILD/config/packages.chroot"
POOL_DIR="$BUILD/config/includes.chroot/usr/share/grt/pool"
mkdir -p "$POOL_DIR"

# ---- stage the third-party browsers ----------------------------------------
# Tor Browser, Mullvad Browser and, on Snek, Brave: verified against
# packages/third-party.lock by scripts/fetch-third-party.sh, and wrapped into
# packages by scripts/build-wrappers.sh — again checked against the lock, in the
# build container, with this build's SOURCE_DATE_EPOCH.
if [ -d "$ROOT/vendor/third-party/upstream" ]; then
	export SOURCE_DATE_EPOCH="${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct)}"
	"$ROOT/scripts/build-wrappers.sh" "$PROFILE" "$POOL_DIR"
elif [ "${GRT_SKIP_THIRD_PARTY:-0}" != "1" ]; then
	cat >&2 <<'EOF'
No third-party browsers in vendor/third-party.

    ./scripts/fetch-third-party.sh

downloads Tor Browser, Mullvad Browser and Brave and checks each against its
publisher's signature and the pin in packages/third-party.lock.
Set GRT_SKIP_THIRD_PARTY=1 to build without them (the manifest check will then
fail for any of them still marked available).
EOF
	exit 1
fi

# The installer must never offer something the medium does not carry. Checked
# against the staged pool, which is what actually ends up on the ISO.
"$ROOT/scripts/check-manifest.sh" "$ROOT/installer/manifests/software.yaml" "$POOL_DIR" "$PROFILE" || {
	echo
	echo "Set GRT_SKIP_MANIFEST=1 to build anyway."
	[ "${GRT_SKIP_MANIFEST:-0}" = "1" ] || exit 1
}

# And inside them. The manifest check reads names; this one opens each package
# and asks whether the AppArmor profile it ships will actually be loaded when
# dpkg installs it. Two ISOs shipped packages whose profile was a file nothing
# read, and every name-level check passed the whole way.
"$ROOT/scripts/check-pool-confinement.sh" "$POOL_DIR" || {
	echo
	echo "Set GRT_SKIP_CONFINEMENT=1 to build an image whose programs are not confined."
	[ "${GRT_SKIP_CONFINEMENT:-0}" = "1" ] || exit 1
}

# ---- reproducibility -------------------------------------------------------
# SOURCE_DATE_EPOCH is the commit's own timestamp, so two builds of the same
# commit see the same "now" and stamp the same times into the squashfs, the
# ISO and anything else that reaches for the clock.
#
# docs/ARCHITECTURE.md has promised reproducible builds since the first week.
# Until now that was untrue in the dullest possible way: the image recorded
# when it was made, so the same source produced a different ISO every time and
# nobody could check a published image against it.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
	SOURCE_DATE_EPOCH="$(git -C "$ROOT" log -1 --format=%ct 2>/dev/null || date +%s)"
fi
export SOURCE_DATE_EPOCH
echo "SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH ($(date -u -d "@$SOURCE_DATE_EPOCH" '+%Y-%m-%d %H:%M:%S UTC'))"

# shellcheck source=/dev/null
. "$ROOT/profiles/$PROFILE/profile.env"

# Everything a profile may set has to cross into the container explicitly. The
# first version of this script sourced profile.env and then forwarded only two of
# the three variables, so Chik's entire boot-time hardening was missing from the
# ISO and nothing said so. If you add a GRT_* knob to a profile, add it below.
for v in GRT_ARCHIVE_AREAS GRT_BOOTAPPEND_EXTRA; do
	eval "val=\${$v-__unset__}"
	if [ "$val" = "__unset__" ]; then
		echo "profiles/$PROFILE/profile.env does not set $v." >&2
		echo "Set it, even to the empty string: a profile that adds nothing should" >&2
		echo "say so, not leave the reader guessing whether it was forgotten." >&2
		exit 1
	fi
done

# ---- build ----------------------------------------------------------------

"$ENGINE" run --rm --privileged \
	-v "$BUILD:/build:Z" \
	-e GRT_PROFILE="$PROFILE" \
	-e GRT_ARCHIVE_AREAS="$GRT_ARCHIVE_AREAS" \
	-e GRT_BOOTAPPEND_EXTRA="${GRT_BOOTAPPEND_EXTRA:-}" \
	-e SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
	"$IMAGE" \
	bash -c 'set -e; cd /build; lb clean --purge >/dev/null 2>&1 || true; lb config; lb build'

mkdir -p "$ROOT/out"

# Older images of this profile go, so that out/grt-<profile>-os-*.iso can only
# ever match one file. A glob that quietly matched three of them sent two test
# runs against a fortnight-old ISO, and both times the results looked plausible.
for old in "$ROOT/out/grt-$PROFILE-os-"*.iso; do
	[ -e "$old" ] || continue
	echo "removing previous image $(basename "$old")"
	rm -f "$old" "$old.sha256"
done

ISO="$ROOT/out/grt-$PROFILE-os-$(date +%Y%m%d)-amd64.iso"
mv "$BUILD"/live-image-amd64.hybrid.iso "$ISO"

# ---- does the ISO carry the parameters this profile asked for? -------------
# Reads the command line back out of the image rather than trusting that the
# build used what it was given. The first build of Chik shipped with none of its
# hardening parameters and looked completely successful.
CFG="$(mktemp -d)"
trap 'rm -rf "$CFG"' EXIT
"$ENGINE" run --rm -v "$ISO:/iso:ro,Z" -v "$CFG:/out:Z" "$IMAGE" \
	sh -c 'xorriso -osirrox on -indev /iso -extract /boot/grub/grub.cfg /out/grub.cfg 2>/dev/null; chmod 0644 /out/grub.cfg'
# grub.cfg holds the menu entries. config.cfg next to it is fonts and theme, and
# reading that one instead produces an empty command line and a confident,
# completely wrong failure.
ISO_CMDLINE="$(grep -m1 -o 'boot=live.*' "$CFG/grub.cfg" || true)"
if [ -z "$ISO_CMDLINE" ]; then
	echo "ERROR: could not read a command line out of the ISO — check the extraction" >&2
	exit 1
fi

missing=""
for p in $GRT_BOOTAPPEND_EXTRA; do
	case " $ISO_CMDLINE " in *" $p "*) ;; *) missing="$missing $p" ;; esac
done
if [ -n "$missing" ]; then
	echo "ERROR: the ISO does not carry these parameters from profiles/$PROFILE:" >&2
	echo "  $missing" >&2
	echo "  ISO command line: $ISO_CMDLINE" >&2
	exit 1
fi
echo "boot parameters verified against the ISO"
( cd "$ROOT/out" && sha256sum "$(basename "$ISO")" > "$(basename "$ISO").sha256" )

echo
echo "built: $ISO"
echo "sha256: $(cut -d' ' -f1 < "$ISO.sha256")"
