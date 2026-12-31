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
# podman reads a relative -v source as the name of a named volume, and fails with
# a message about naming rules that says nothing about paths.
ISO="$(readlink -f "$ISO")"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# Artefacts go somewhere that survives the run being interrupted. The first
# version wrote the serial log into $WORK, so a killed test left nothing at all
# to look at — the one situation where you most want the log.
OUT="$ROOT/out/test"
mkdir -p "$OUT"

# GRT_TEST_PASS=2 skips the Secure Boot pass and its 90 second wait, for when you
# are iterating on the runtime assertions.
PASSES="${GRT_TEST_PASS:-all}"
NAME="$(basename "$ISO" .iso)"
SB_FAILED=0

OVMF_CODE=/usr/share/OVMF/OVMF_CODE_4M.secboot.fd
OVMF_VARS=/usr/share/OVMF/OVMF_VARS_4M.ms.fd
for f in "$OVMF_CODE" "$OVMF_VARS"; do
	[ -f "$f" ] || { echo "missing $f — apt install ovmf" >&2; exit 1; }
done
cp "$OVMF_VARS" "$WORK/vars.fd"

ENGINE="$(command -v podman || command -v docker)"
IMAGE=grt-os-build:trixie

# KVM when this user can open it. Without it a boot to the desktop took three
# minutes and every wait in this file was sized for that; with it, the grub menu
# is on screen within seconds, which is what makes photographing it possible.
ACCEL=""
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
	ACCEL="-accel kvm -cpu host"
	echo "(using KVM)"
fi

# One QMP screenshot, as a function now that there are two of them.
screendump() {
	python3 - "$1" "$2" <<'PYEOF'
import json, socket, sys
sock_path, out_path = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX)
s.settimeout(20)
s.connect(sock_path)
f = s.makefile("rw", encoding="utf-8", newline="\n")
f.readline()
def cmd(obj):
    f.write(json.dumps(obj) + "\n")
    f.flush()
    while True:
        line = f.readline()
        if not line:
            raise SystemExit("qmp closed the connection")
        msg = json.loads(line)
        if "event" in msg:
            continue
        return msg
cmd({"execute": "qmp_capabilities"})
r = cmd({"execute": "screendump", "arguments": {"filename": out_path, "format": "png"}})
if "error" in r:
    raise SystemExit("screendump failed: %s" % r["error"])
PYEOF
}

if [ "$PASSES" = "2" ]; then
	echo "== pass 1: skipped (GRT_TEST_PASS=2) =="
else
echo "== pass 1: Secure Boot =="
qemu-system-x86_64 \
	-machine q35,smm=on -m 2048 -smp 2 $ACCEL \
	-global driver=cfi.pflash01,property=secure,value=on \
	-drive if=pflash,format=raw,unit=0,readonly=on,file="$OVMF_CODE" \
	-drive if=pflash,format=raw,unit=1,file="$WORK/vars.fd" \
	-cdrom "$ISO" -boot d \
	-display none -vga std \
	-qmp unix:"$WORK/qmp",server,nowait \
	-daemonize -pidfile "$WORK/qemu.pid"

# The boot menu, photographed while it is on screen. "The menu is yellow" was
# claimed for a day before anyone looked, and it was not: a grub theme had been
# overriding the colours the whole time. A claim about what a screen shows is
# checked by looking at the screen.
sleep "${GRT_MENU_WAIT:-$([ -n "$ACCEL" ] && echo 7 || echo 30)}"
MENU_PNG="$OUT/bootmenu-$NAME.png"
# Named after the image too, and for the same reason as the serial log below.
SB_PNG="$OUT/secureboot-$NAME.png"
screendump "$WORK/qmp" "$MENU_PNG" && echo "   boot menu: $MENU_PNG" \
	|| echo "   boot menu: screenshot failed"

# 90 seconds was not enough and produced a black screen that looked exactly like
# a broken graphical session. The desktop was simply still coming up: qemu here
# runs without KVM, so a live boot to XFCE takes around three minutes. Raised to
# 240, and configurable, because a timeout misread as a defect costs an
# afternoon of looking for a bug that is not there.
sleep "${GRT_BOOT_WAIT:-240}"

# QEMU 8+ can write the screenshot as PNG itself, so this needs no imagemagick,
# and QMP over a unix socket needs no socat. python3 is already a build-host
# requirement.
mkdir -p "$ROOT/out/test"
python3 - "$WORK/qmp" "$SB_PNG" <<'PYEOF'
import json, socket, sys
sock_path, out_path = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX)
s.settimeout(20)
s.connect(sock_path)
f = s.makefile("rw", encoding="utf-8", newline="\n")
f.readline()  # greeting

def cmd(obj):
    f.write(json.dumps(obj) + "\n")
    f.flush()
    while True:
        line = f.readline()
        if not line:
            raise SystemExit("qmp closed the connection")
        msg = json.loads(line)
        if "event" in msg:      # async, not our answer
            continue
        return msg

cmd({"execute": "qmp_capabilities"})
r = cmd({"execute": "screendump",
         "arguments": {"filename": out_path, "format": "png"}})
if "error" in r:
    raise SystemExit("screendump failed: %s" % r["error"])
PYEOF

kill "$(cat "$WORK/qemu.pid")" 2>/dev/null || true

if [ -s "$SB_PNG" ]; then
	echo "   screenshot: $SB_PNG"
	# Asserted, not left for a human to squint at. The last time this produced a
	# black frame it was read as a broken graphical session; it was a screenshot
	# taken too early. A number decides it now, and the number is printed either
	# way so a wrong threshold is visible rather than silent.
	python3 - "$SB_PNG" <<'PYEOF' || SB_FAILED=1
import sys
from PIL import Image

im = Image.open(sys.argv[1]).convert("L")
# im.histogram() rather than getdata(): no per-pixel Python list, and getdata()
# is deprecated for removal in Pillow 14.
hist = im.histogram()
total = sum(hist)
lit = sum(hist[25:])
frac = lit / total
print("   lit pixels: %.1f%% of %dx%d" % (frac * 100, im.size[0], im.size[1]))
# Calibrated against what these images actually produce: a blank frame is
# under 1%, the GRUB menu about 3%, a LightDM greeter on black about 7%, and
# the desktop with the Gadsden wallpaper essentially the whole screen.
#
# The previous threshold was 0.5% and it passed a login prompt as "something
# is on screen" — the image was unusable, nobody had been told a password, and
# the test said ok. A check that cannot tell a greeter from a desktop is not
# checking the thing that matters.
import os
if frac < 0.005:
    print("   FAIL: the screen is blank. Either the boot failed, or the wait")
    print("         (GRT_BOOT_WAIT=%s) ended too early." % os.environ.get("GRT_BOOT_WAIT", "240"))
    sys.exit(1)
if frac < 0.30:
    print("   FAIL: something is drawn but it is not the desktop — most likely a")
    print("         boot menu or a login prompt. A live image that asks for a")
    print("         password nobody has is not usable. Look at the screenshot.")
    sys.exit(1)
print("   ok: the desktop is up")
PYEOF
	if [ "${SB_FAILED:-0}" = "1" ]; then
		echo "   Look at $SB_PNG: a shim error or a grub rescue"
		echo "   prompt is a real failure; a plain black frame is usually the wait."
	fi
else
	echo "   FAIL: no screenshot captured"
	SB_FAILED=1
fi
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
# findiso=${iso_path} is a GRUB variable. Booting the kernel directly leaves it
# unexpanded, and live-boot then looks for an ISO at a path that is the literal
# string. The medium is attached as a cdrom here, so live-boot finds it by
# scanning; drop the parameter rather than pass it a value that cannot work.
clean() { sed -e 's/findiso=[^ ]*//' -e 's/[[:space:]]*$//'; }
CMDLINE=$(grep -m1 -o 'boot=live[^"]*' "$WORK/grub.cfg" | clean)
FAILSAFE=$(grep -A4 'menuentry .*fail-safe' "$WORK/grub.cfg" | grep -m1 -o 'boot=live[^"]*' | clean || true)
[ -n "$CMDLINE" ] || { echo "could not read the command line from the ISO" >&2; exit 1; }
[ -n "$FAILSAFE" ] || { echo "could not read the fail-safe entry from the ISO" >&2; exit 1; }

# One boot with the command line of one menu entry, and the selftest's verdict.
selftest_boot() {
	local entry="$1" cmdline="$2" serial="$3"
	echo "   command line of the $entry entry: $cmdline"
	: > "$serial"
	# A boot that hangs must end by itself: without this the whole test waits
	# forever and reports nothing.
	timeout 420 qemu-system-x86_64 \
		-machine q35 -m 2048 -smp 2 $ACCEL \
		-kernel "$WORK/vmlinuz" -initrd "$WORK/initrd.img" \
		-append "$cmdline console=ttyS0,115200 systemd.run=/usr/libexec/grt/selftest systemd.run_success_action=poweroff systemd.run_failure_action=poweroff" \
		-drive file="$ISO",media=cdrom,readonly=on \
		-display none -serial file:"$serial" \
		-no-reboot || echo "   (qemu exited non-zero or timed out)"

	sed -n '/GRT OS self test/,$p' "$serial" 2>/dev/null || true
	echo
	if grep -q 'GRT-SELFTEST-RESULT: PASS' "$serial" 2>/dev/null; then
		echo "selftest PASSED ($entry entry)"
	elif grep -q 'GRT-SELFTEST-RESULT: FAIL' "$serial" 2>/dev/null; then
		echo "selftest FAILED ($entry entry): see $serial"
		return 1
	else
		echo "selftest did not report ($entry entry): the system may not have reached it."
		echo "Full serial output: $serial ($(wc -l < "$serial" 2>/dev/null || echo 0) lines)"
		return 1
	fi
}

# Named after the image. It used to be one fixed name for every run, so two
# runs at once wrote over each other's serial log, and the report for one
# system was then read out of the other system's boot. Found exactly that way.
ST_FAILED=0
selftest_boot default "$CMDLINE" "$OUT/selftest-$NAME.log" || ST_FAILED=1
echo
# The fail-safe entry had none of the protections through the Full Beta: it was
# the one entry no test started.
selftest_boot fail-safe "$FAILSAFE" "$OUT/selftest-failsafe-$NAME.log" || ST_FAILED=1

# Last, so that a failed first pass still reports the second one. It used to be
# printed and forgotten: a blank screen under Secure Boot passed the gate.
if [ "$SB_FAILED" = 1 ]; then
	echo "pass 1 (Secure Boot) FAILED: see above"
	exit 1
fi
[ "$ST_FAILED" = 0 ] || exit 1
