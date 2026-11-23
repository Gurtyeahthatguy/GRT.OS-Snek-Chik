#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/build-wrappers.sh snek|chik OUTDIR
#
# Turns what scripts/fetch-third-party.sh verified into the packages the pool on
# the medium carries for one system:
#
#   grt-tor-browser, grt-mullvad-browser   the signed tarball as published, a
#                                          launcher, a menu entry and its icon
#   grt-brave (Snek)                       Brave's own .deb and keyring, as
#                                          published, plus a policy and a source
#
# The upstream files go in unchanged. What is GRT's is the few lines around them,
# and those live in packages/, in version control, where they can be read.
#
# Built inside the same Debian container as the image, with SOURCE_DATE_EPOCH:
# dpkg-deb clamps every timestamp to it and --root-owner-group fixes the owners,
# so the same commit builds the same packages, byte for byte, and the image
# around them stays reproducible.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="${1:?usage: build-wrappers.sh snek|chik OUTDIR}"
OUT="${2:?usage: build-wrappers.sh snek|chik OUTDIR}"
LOCK="$ROOT/packages/third-party.lock"
UP="$ROOT/vendor/third-party/upstream"

if [ "${GRT_IN_CONTAINER:-0}" != 1 ]; then
	ENGINE="${ENGINE:-$(command -v podman || command -v docker)}"
	: "${SOURCE_DATE_EPOCH:=$(git -C "$ROOT" log -1 --format=%ct)}"
	mkdir -p "$OUT"
	exec "$ENGINE" run --rm \
		-v "$ROOT:/src:ro,Z" -v "$(cd "$OUT" && pwd):/out:Z" \
		-e GRT_IN_CONTAINER=1 -e SOURCE_DATE_EPOCH="$SOURCE_DATE_EPOCH" \
		grt-os-build:trixie bash /src/scripts/build-wrappers.sh "$PROFILE" /out
fi

umask 022
export SOURCE_DATE_EPOCH
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# name|systems|version|url|sha256|how, for one name.
lock() { awk -F'|' -v n="$1" '$1 == n' "$LOCK"; }
for_this_system() { case " $(lock "$1" | cut -d'|' -f2) " in *" $PROFILE "*) true ;; *) false ;; esac; }
upstream_file() {
	local f
	f="$UP/$(basename "$(lock "$1" | cut -d'|' -f4)")"
	[ -f "$f" ] || { echo "E: $f is missing — run ./scripts/fetch-third-party.sh" >&2; exit 1; }
	# Checked again here: this is the last moment before it enters the image,
	# and vendor/ is a directory anything on this machine can write to.
	[ "$(sha256sum "$f" | cut -d' ' -f1)" = "$(lock "$1" | cut -d'|' -f5)" ] ||
		{ echo "E: $f is not the file the lock pins" >&2; exit 1; }
	printf '%s\n' "$f"
}

finish() {
	local tree="$1" version="$2" arch="$3" pkg="$4"
	local size
	# The bytes of the files and links, nothing the filesystem decides. du
	# counted blocks, which depend on how this disk allocated the files: two
	# builds of beta 5 gave Tor Browser an Installed-Size of 146944 and 146940,
	# the only difference between them. A directory's own size varies the same
	# way from one filesystem to the next, so directories are not counted.
	size="$(find "$tree" -path "$tree/DEBIAN" -prune -o \( -type f -o -type l \) -printf '%s\n' |
		awk '{ s += $1 } END { printf "%d\n", (s + 1023) / 1024 }')"
	sed -e "s/@VERSION@/$version/g" -e "s/@SIZE@/$size/" \
		"$ROOT/packages/$pkg/control" > "$tree/DEBIAN/control"
	find "$tree" -type d -exec chmod 0755 {} +
	dpkg-deb --root-owner-group -Znone --build "$tree" \
		"$OUT/${pkg}_${version}-1_${arch}.deb" >/dev/null
	echo "built ${pkg}_${version}-1_${arch}.deb ($(du -h "$OUT/${pkg}_${version}-1_${arch}.deb" | cut -f1))"
}

# Tor Browser and Mullvad Browser: the same shape, a tarball and a launcher.
tarball_wrapper() {
	local name="$1" pkg="grt-$1" version tarball tree s
	for_this_system "$name" || return 0
	version="$(lock "$name" | cut -d'|' -f3)"
	tarball="$(upstream_file "$name")"
	tree="$tmp/$pkg"
	install -d "$tree/DEBIAN" "$tree/usr/bin" "$tree/usr/share/$pkg" \
		"$tree/usr/share/applications" "$tree/usr/share/doc/$pkg"
	install -m 0755 "$ROOT/packages/$pkg/launcher" "$tree/usr/bin/$pkg"
	install -m 0644 "$ROOT/packages/$pkg/desktop" "$tree/usr/share/applications/$pkg.desktop"
	install -m 0644 "$tarball" "$tarball.asc" "$tree/usr/share/$pkg/"

	# The icon is the browser's own, taken out of the verified tarball rather
	# than kept in this repository as a second copy that could drift.
	mkdir -p "$tmp/icons-$name"
	tar -C "$tmp/icons-$name" -xJf "$tarball" --wildcards '*/Browser/browser/chrome/icons/default/default*.png'
	for s in 16 32 48 64 128; do
		install -D -m 0644 "$tmp/icons-$name"/*/Browser/browser/chrome/icons/default/default$s.png \
			"$tree/usr/share/icons/hicolor/${s}x${s}/apps/$pkg.png"
	done

	cat > "$tree/usr/share/doc/$pkg/README" <<EOF
$(basename "$tarball") is the Tor Project's file, unchanged, and
$(basename "$tarball").asc is its signature. To check it yourself:

    gpg --auto-key-locate nodefault,wkd --locate-keys torbrowser@torproject.org
    gpg --verify /usr/share/$pkg/$(basename "$tarball").asc

The key's fingerprint is $(lock "$name" | cut -d'|' -f6 | sed 's/^pgp://').

The licences of everything inside it are in the unpacked browser, under
Browser/*/Docs/Licenses. The launcher and the menu entry are GRT's, MIT.
EOF
	finish "$tree" "$version" amd64 "$pkg"
}

tarball_wrapper tor-browser
tarball_wrapper mullvad-browser

# Brave: Brave's packages as Brave publishes them, and grt-brave beside them.
if for_this_system brave-browser; then
	cp "$(upstream_file brave-browser)" "$(upstream_file brave-keyring)" "$OUT/"
	echo "staged $(basename "$(upstream_file brave-browser)") and $(basename "$(upstream_file brave-keyring)") unchanged"
	version="$(lock brave-browser | cut -d'|' -f3)"
	tree="$tmp/grt-brave"
	install -d "$tree/DEBIAN" "$tree/usr/share/doc/grt-brave"
	install -D -m 0644 "$ROOT/packages/grt-brave/grt.json" "$tree/etc/brave/policies/managed/grt.json"
	install -D -m 0644 "$ROOT/packages/grt-brave/brave-browser-release.sources" \
		"$tree/etc/apt/sources.list.d/brave-browser-release.sources"
	install -m 0644 "$ROOT/packages/grt-brave/conffiles" "$tree/DEBIAN/conffiles"
	install -m 0755 "$ROOT/packages/grt-brave/postinst" "$tree/DEBIAN/postinst"
	printf 'The policy and the source are GRT'"'"'s, MIT. Brave is Brave'"'"'s.\n' \
		> "$tree/usr/share/doc/grt-brave/README"
	finish "$tree" "$version" all grt-brave
fi
