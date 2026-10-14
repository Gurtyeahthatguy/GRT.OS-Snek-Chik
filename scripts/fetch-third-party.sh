#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/fetch-third-party.sh
#
# Downloads the programs in packages/third-party.lock — Tor Browser, Mullvad
# Browser and Brave — into vendor/third-party/upstream, and refuses any whose
# bytes are not the ones pinned there.
#
# The pin alone would make the build reproducible. It would not say whether the
# pinned bytes were ever the publisher's, so each one is also checked, every
# time, the way its publisher signs it: Tor Browser and Mullvad Browser by the
# Tor Browser Developers' detached signature, Brave through its signed apt
# repository. A pin that stops matching its signature is a pin somebody got
# wrong, and the build stops there rather than after the image is made.
#
# Like vendor/grt, none of this is in version control: binaries do not belong in
# the repository, and the lock file states exactly which ones the build uses.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCK="$ROOT/packages/third-party.lock"
DEST="$ROOT/vendor/third-party/upstream"
mkdir -p "$DEST"

# The keys, by fingerprint. Fetched by fingerprint and then checked against it,
# so a key server handing out a different key with the same name gets nowhere.
#
#   Tor Browser Developers (signing key) <torbrowser@torproject.org>
#   Brave Linux Release — three keys, all of which Brave's keyring carries; the
#   repository is signed by one of them at a time.
BRAVE_KEYRING_URL="https://brave-browser-apt-release.s3.brave.com/brave-browser-archive-keyring.gpg"
BRAVE_REPO="https://brave-browser-apt-release.s3.brave.com"
BRAVE_FPRS="DBF1A116C220B8C7164F98230686B78420038257 47D32A74E9A9E013A4B4926C68D513D36A73CD96 B2A3DCA350E67256740DF904DE4EC67BE4B0DCA0"

command -v gpg >/dev/null || { echo "E: gpg is needed to check the signatures" >&2; exit 1; }
command -v gpgv >/dev/null || { echo "E: gpgv is needed to check the signatures" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export GNUPGHOME="$work/gnupg"
mkdir -m 0700 "$GNUPGHOME"
export LC_ALL=C

sha() { sha256sum "$1" | cut -d' ' -f1; }

# The primary-key fingerprint a detached signature was made with, or nothing.
# VALIDSIG's last field is the primary key's fingerprint even when a subkey
# signed, which is the one the pin names.
signer() {
	local keyring="$1" sig="$2" data="${3:-}"
	gpgv --status-fd 1 --keyring "$keyring" "$sig" ${data:+"$data"} 2>/dev/null |
		awk '$2 == "VALIDSIG" { print $NF }'
}

pgp_key() {
	local fpr="$1" ring="$work/key-$1.gpg"
	if [ ! -s "$ring" ]; then
		curl -sSfL --max-time 60 -o "$work/key-$fpr.asc" \
			"https://keys.openpgp.org/vks/v1/by-fingerprint/$fpr"
		gpg --batch --quiet --no-default-keyring --keyring "$ring" \
			--import "$work/key-$fpr.asc" 2>/dev/null
		gpg --batch --no-default-keyring --keyring "$ring" --with-colons \
			--list-keys 2>/dev/null | awk -F: '$1 == "fpr" { print $10; exit }' |
			grep -qx "$fpr" || { echo "E: the key fetched for $fpr is not that key" >&2; exit 1; }
	fi
	printf '%s\n' "$ring"
}

brave_index() {
	[ -s "$work/brave-Packages" ] && return 0
	curl -sSfL --max-time 60 -o "$work/brave.gpg" "$BRAVE_KEYRING_URL"
	curl -sSfL --max-time 60 -o "$work/InRelease" "$BRAVE_REPO/dists/stable/InRelease"
	local by
	by="$(signer "$work/brave.gpg" "$work/InRelease")"
	case " $BRAVE_FPRS " in
		*" $by "*) [ -n "$by" ] ;;
		*) false ;;
	esac || { echo "E: Brave's InRelease is not signed by a pinned Brave key (got '${by:-nothing}')" >&2; exit 1; }
	curl -sSfL --max-time 60 -o "$work/Packages.gz" "$BRAVE_REPO/dists/stable/main/binary-amd64/Packages.gz"
	# The sha256 line for this file inside the signed InRelease.
	local want
	want="$(awk '/^SHA256:/ { s = 1; next } /^[^ ]/ { s = 0 }
	             s && $3 == "main/binary-amd64/Packages.gz" { print $1 }' "$work/InRelease")"
	[ -n "$want" ] && [ "$(sha "$work/Packages.gz")" = "$want" ] ||
		{ echo "E: Brave's Packages.gz does not match its signed InRelease" >&2; exit 1; }
	gunzip -c "$work/Packages.gz" > "$work/brave-Packages"
	echo "  Brave's repository: InRelease signed by $by, index matches it"
}

n=0
while IFS='|' read -r name systems version url pin how; do
	case "$name" in ''|\#*) continue ;; esac
	file="$DEST/$(basename "$url")"

	if [ -f "$file" ] && [ "$(sha "$file")" = "$pin" ]; then
		echo "have $name $version"
	else
		echo "get  $name $version"
		curl -sSfL --max-time 900 -o "$file.part" "$url"
		mv "$file.part" "$file"
	fi
	got="$(sha "$file")"
	if [ "$got" != "$pin" ]; then
		echo "E: $name: $file is $got, the lock pins $pin" >&2
		rm -f "$file"
		exit 1
	fi

	case "$how" in
		pgp:*)
			fpr="${how#pgp:}"
			curl -sSfL --max-time 60 -o "$file.asc" "$url.asc"
			by="$(signer "$(pgp_key "$fpr")" "$file.asc" "$file")"
			[ "$by" = "$fpr" ] ||
				{ echo "E: $name: signature not made by $fpr (got '${by:-nothing}')" >&2; exit 1; }
			echo "  signed by $fpr"
			;;
		apt:brave)
			brave_index
			path="${url#"$BRAVE_REPO"/}"
			indexed="$(awk -v f="$path" '
				/^Filename: / { fn = $2 } /^SHA256: / { s = $2 }
				/^$/ { if (fn == f) print s; fn = ""; s = "" }
				END { if (fn == f) print s }' "$work/brave-Packages")"
			[ "$indexed" = "$pin" ] ||
				{ echo "E: $name: Brave's signed index says '${indexed:-not listed}', the lock pins $pin" >&2; exit 1; }
			echo "  listed in Brave's signed index with this sha256"
			;;
		*)
			echo "E: $name: no way to check '$how'" >&2
			exit 1
			;;
	esac
	n=$((n + 1))
done < "$LOCK"

echo "ok: $n third-party file(s) in vendor/third-party/upstream ($(du -sh "$DEST" | cut -f1))"
