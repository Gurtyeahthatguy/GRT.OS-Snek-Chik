#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
#   ./scripts/test-iso.sh out/grt-chik-os-*.iso
#
# Two passes, because they answer two different questions.
#
#   Pass 1  Does the signed boot chain work? Boots the ISO through OVMF with
#           Microsoft's keys enrolled — the same firmware state as a retail
#           laptop — and screenshots the result. If Debian's shim or grub are
#           not properly signed, this is where it stops.
#
#   Pass 2  Are the security claims true at runtime? Boots the kernel directly
#           with the command line *extracted from the ISO's own grub.cfg*, so
#           the boot-parameter assertions test what the bootloader will really
#           pass rather than what this script invents, and runs the in-image
#           selftest with its output on the serial console.
set -euo pipefail

ISO="${1:?usage: test-iso.sh <path to .iso>}"
[ -f "$ISO" ] || { echo "no such ISO: $ISO" >&2; exit 2; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

OVMF_CODE=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd
OVMF_VARS=/usr/share/OVMF/OVMF_VARS_4M.ms.fd
for f in "$OVMF_CODE" "$OVMF_VARS"; do
	[ -f "$f" ] || { echo "missing $f — apt install ovmf" >&2; exit 1; }
done
cp "$OVMF_VARS" "$WORK/vars.fd"

ENGINE="$(command -v podman || command -v docker)"
IMAGE=grt-os-build:trixie

echo "== pass 1: Secure Boot =="
qemu-system-x86_64 \
	-machine q35,smm=on -m 2048 -smp 2 \
	-global driver=cfi.pflash01,property=secure,value=on \
	-drive if=pflash,format=raw,unit=0,readonly=on,file="$OVMF_CODE" \
	-drive if=pflash,format=raw,unit=1,file="$WORK/vars.fd" \
	-cdrom "$ISO" -boot d \
	-display none -vga std \
	-monitor unix:"$WORK/mon",server,nowait \
	-daemonize -pidfile "$WORK/qemu.pid"

# 90s is generous for a live ISO on a cold page cache. Shorter, and a slow host
# reports a boot failure that is really a timeout.
for i in $(seq 90); do sleep 1; done
printf 'screendump %s\n' "$WORK/boot.ppm" | socat - unix-connect:"$WORK/mon" >/dev/null 2>&1 || \
	echo "screendump failed (install socat to capture the screen)"
kill "$(cat "$WORK/qemu.pid")" 2>/dev/null || true

if [ -s "$WORK/boot.ppm" ]; then
	mkdir -p "$ROOT/out/test"
	if command -v convert >/dev/null 2>&1; then
		convert "$WORK/boot.ppm" "$ROOT/out/test/secureboot.png"
	else
		cp "$WORK/boot.ppm" "$ROOT/out/test/secureboot.ppm"
	fi
	echo "   screenshot: out/test/secureboot.*"
	echo "   Look at it: a desktop or a login greeter means the signed chain held."
	echo "   A shim error, a grub rescue prompt or a blank screen means it did not."
else
	echo "   no screenshot captured"
fi

echo
echo "== pass 2: runtime assertions =="
# Pull kernel, initrd and the real command line out of the image.
"$ENGINE" run --rm -v "$ISO:/iso:ro,Z" -v "$WORK:/out:Z" "$IMAGE" sh -c '
	set -e
	osirrox() { xorriso -osirrox on -indev /iso -extract "$1" "$2" 2>/dev/null; }
	osirrox /live/vmlinuz /out/vmlinuz
	osirrox /live/initrd.img /out/initrd.img
	osirrox /boot/grub/grub.cfg /out/grub.cfg || osirrox /isolinux/live.cfg /out/grub.cfg
	chmod 0644 /out/vmlinuz /out/initrd.img /out/grub.cfg
'
CMDLINE=$(grep -m1 -o 'boot=live[^"]*' "$WORK/grub.cfg" | head -1 | sed 's/[[:space:]]*$//')
[ -n "$CMDLINE" ] || { echo "could not read the command line from the ISO" >&2; exit 1; }
echo "   command line from the ISO: $CMDLINE"

qemu-system-x86_64 \
	-machine q35 -m 2048 -smp 2 \
	-kernel "$WORK/vmlinuz" -initrd "$WORK/initrd.img" \
	-append "$CMDLINE console=ttyS0,115200 systemd.run=/usr/libexec/grt/selftest systemd.run_success_action=poweroff systemd.run_failure_action=poweroff" \
	-drive file="$ISO",media=cdrom,readonly=on \
	-display none -serial file:"$WORK/serial.log" \
	-no-reboot

mkdir -p "$ROOT/out/test"
cp "$WORK/serial.log" "$ROOT/out/test/selftest.log" 2>/dev/null || true
sed -n '/GRT OS self test/,$p' "$WORK/serial.log" 2>/dev/null || true

if grep -q 'GRT-SELFTEST-RESULT: PASS' "$WORK/serial.log" 2>/dev/null; then
	echo
	echo "selftest PASSED"
elif grep -q 'GRT-SELFTEST-RESULT: FAIL' "$WORK/serial.log" 2>/dev/null; then
	echo
	echo "selftest FAILED — see out/test/selftest.log"
	exit 1
else
	echo
	echo "selftest did not report — the system may not have reached it."
	echo "Full serial output: out/test/selftest.log"
	exit 1
fi
