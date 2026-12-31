#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Are the ten GRT programs confined, and do they still work confined?

Until this test existed, nobody had ever run a GRT program under its AppArmor
profile. Not by omission: the packages the images carried did not load their
profiles at all — no postinst — so the question could not even arise. Now that
they do, it can, and the answer is only worth anything if it comes from the
kernel of a booted image.

The guest installs all ten from the pool on the medium, then launches each one
on the live desktop as the live user and asks three things of the running
process:

  - is it still running after 25 seconds — a profile that is too tight kills a
    WebKit process quietly, a few seconds in
  - what does the kernel say its label is (/proc/PID/attr/current): the
    profile's name and "(enforce)" is the only proof of confinement there is
  - did it create its data directory — a profile that names the wrong one
    leaves a program that runs, saves nothing and reports no error, which is
    the defect that started all of this

and finally prints every apparmor="DENIED" line the kernel logged, because a
program that runs is not the same as a program that runs without being denied
something it will need the moment someone uses it.

It also starts the installer's window as root, the way the menu entry does,
because the image is GTK 3 and the installer is GTK 4, and the only real test
of a runtime dependency is running it.
"""

import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

APPS = ["grt-read", "grt-graphs", "grt-slides", "grt-paper", "grt-notes",
        "grt-dates", "grt-grid", "grt-tables", "grt-bible", "grt-sentry"]
TIMEOUT = 1500


def extract(iso: Path, out: Path) -> str:
    subprocess.run(
        ["podman", "run", "--rm", "-v", f"{iso}:/iso:ro,Z", "-v", f"{out}:/o:Z",
         "grt-os-build:trixie", "sh", "-c",
         "xorriso -osirrox on -indev /iso -extract /live/vmlinuz /o/vmlinuz "
         "-extract /live/initrd.img /o/initrd.img "
         "-extract /boot/grub/grub.cfg /o/grub.cfg 2>/dev/null; chmod 0644 /o/*"],
        capture_output=True, check=True)
    cfg = (out / "grub.cfg").read_text(errors="replace")
    m = re.search(r"(boot=live[^\n]*)", cfg)
    if not m:
        raise SystemExit("no command line in the ISO")
    return re.sub(r"findiso=\S*", "", m.group(1)).strip()


def screendump(qmp_path: str, png: Path):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(20)
    s.connect(qmp_path)
    f = s.makefile("rw", encoding="utf-8", newline="\n")
    f.readline()

    def cmd(o):
        f.write(json.dumps(o) + "\n")
        f.flush()
        while True:
            msg = json.loads(f.readline())
            if "event" not in msg:
                return msg

    cmd({"execute": "qmp_capabilities"})
    return cmd({"execute": "screendump",
                "arguments": {"filename": str(png), "format": "png"}})


# The guest script. It reaches the guest on a virtio disk, read by a bootstrap
# on the kernel command line — see main() for why it no longer rides on the
# command line itself.
GUEST = r"""
S=/dev/ttyS0
systemctl start live-config.service >/dev/null 2>&1
# The whole of a normal boot first, as test-catalog does. Without it lightdm's
# autologin opened no session, the live user's systemd never started, and with
# it the session bus: from October to beta 5 the programs ran with no D-Bus at
# all, so nothing they would ask of it could be refused, or seen refused.
systemctl start multi-user.target >/dev/null 2>&1
systemctl start display-manager.service >/dev/null 2>&1
for i in $(seq 1 40); do id grt >/dev/null 2>&1 && break; sleep 3; done
for i in $(seq 1 100); do [ -S /tmp/.X11-unix/X0 ] && break; sleep 3; done
XA=""
for i in $(seq 1 40); do for c in /var/run/lightdm/grt/xauthority /home/grt/.Xauthority; do [ -s $c ] && XA=$c && break 2; done; sleep 3; done
if [ -z "$XA" ]; then XA=/home/grt/.Xauthority; cp /var/run/lightdm/root/:0 $XA; chown grt:grt $XA; echo GRT-X copied >$S; else echo "GRT-X session $XA" >$S; fi
# The session's own bus, at the address the session's programs have. On these
# images that is not systemd's /run/user/UID/bus but one Xsession starts with
# dbus-launch, and its address is only in the environment of the session's
# processes: read it from xfce4-session, which every program started from the
# menu inherits it from. systemd's socket is the fallback.
BA=""
for i in $(seq 1 40); do
  SP=$(pgrep -u grt -x xfce4-session | head -1)
  [ -n "$SP" ] && BA=$(tr '\0' '\n' </proc/$SP/environ | sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p')
  [ -n "$BA" ] && break
  [ -S /run/user/$(id -u grt)/bus ] && BA=unix:path=/run/user/$(id -u grt)/bus && break
  sleep 3
done
[ -n "$BA" ] && echo "GRT-BUS yes $BA" >$S || echo GRT-BUS no >$S
# Whether the kernel mediates D-Bus at all. Debian's does not, as far as is
# known: then the profiles' dbus rules are not enforced, and the bus matters
# for what the programs do, not for what AppArmor refuses. Said, not assumed.
[ -e /sys/kernel/security/apparmor/features/dbus ] && echo GRT-AA-DBUS yes >$S || echo GRT-AA-DBUS no >$S
apt-get update -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/grt-local.list -o Dir::Etc::sourceparts=/dev/null -o APT::Get::List-Cleanup=0 >/dev/null 2>&1
A="@APPS@"
apt-get install --no-install-recommends -y $A >/dev/null 2>&1
echo "GRT-INSTALL-RC=$?" >$S
if tar -tf /dev/vda | grep -q '^packages/'; then tar -C /tmp -xf /dev/vda packages && dpkg -i /tmp/packages/*.deb >/tmp/dpkg.log 2>&1; r=$?; echo "GRT-PACKAGES-RC=$r" >$S; [ $r = 0 ] || tail -5 /tmp/dpkg.log | sed 's/^/GRT-PACKAGES-ERR /' >$S; fi
if tar -tf /dev/vda | grep -q '^profiles/'; then tar -C /tmp -xf /dev/vda profiles && cp /tmp/profiles/usr.bin.grt-* /etc/apparmor.d/ && for f in /etc/apparmor.d/usr.bin.grt-*; do apparmor_parser -r -W $f; done && echo GRT-INJECTED >$S; fi
grep '^grt-' /sys/kernel/security/apparmor/profiles | sed 's/^/GRT-AA /' >$S
echo "GRT-AUDIT-VISIBLE $(dmesg | grep -c 'apparmor=')" >$S
dmesg -C
n=0
for a in $A; do
  su grt -c "cd; DISPLAY=:0 XAUTHORITY=$XA DBUS_SESSION_BUS_ADDRESS=$BA setsid $a" >/tmp/$a.err 2>&1 &
  sleep 25
  [ $n = 0 ] && echo GRT-SHOT >$S && sleep 6
  n=1
  p=$(pgrep -x $a | head -1)
  if [ -n "$p" ]; then st=up; l=$(cat /proc/$p/attr/apparmor/current 2>/dev/null || cat /proc/$p/attr/current 2>/dev/null); else st=DIED; l=-; fi
  d=/home/grt/.local/share/org.grt.${a#grt-}
  [ -d "$d" ] && dd=yes || dd=no
  # Proof the program is on the session's bus, not just told where it is: the
  # bus is asked which process owns each connection, and one of them must be
  # the program. Not by a well-known name: the GRT programs register none,
  # and are on the bus with an anonymous :1.N name only.
  ds() { su grt -c "DBUS_SESSION_BUS_ADDRESS=$BA dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.$1" 2>/dev/null; }
  conn=none
  if [ -n "$p" ]; then
    for c in $(ds ListNames | grep -o '":1\.[0-9]*"' | tr -d '"'); do
      cp=$(ds "GetConnectionUnixProcessID string:$c" | awk '/uint32/ {print $2}')
      # The program itself or one of its own processes (WebKit runs several).
      { [ "$cp" = "$p" ] || [ "$(ps -o ppid= -p "$cp" 2>/dev/null | tr -d ' ')" = "$p" ]; } && conn=$c && break
    done
  fi
  echo "GRT-APP $a $st data=$dd label=$l" >$S
  echo "GRT-APP-BUS $a $conn" >$S
  [ $st = DIED ] && grep -v '^$' /tmp/$a.err | tail -3 | sed "s/^/GRT-ERR $a /" >$S
  pkill -x $a; sleep 3
done
dmesg | grep 'apparmor="DENIED"' | sed -E -e 's/.*operation="([^"]*)".*profile="([^"]*)" name=("([^"]*)"|([0-9A-F]+)) .*/\2 \1 \4\5/' -e 's/.*operation="([^"]*)".*profile="([^"]*)".*requested_mask="([^"]*)".*peer="([^"]*)".*/\2 \1 \3:\4/' | sort | uniq -c | sed 's/^ */GRT-DENIED /' >$S
echo "GRT-DENIED-TOTAL $(dmesg | grep -c 'apparmor="DENIED"')" >$S
apt-get install --no-install-recommends -y firefox-esr >/dev/null 2>&1; echo "GRT-FF-INSTALL=$?" >$S
su grt -c "cd; timeout 90 firefox-esr --headless --screenshot /tmp/ff.png about:blank" >/tmp/ff.err 2>&1
[ -s /tmp/ff.png ] && echo GRT-FF-RAN >$S || { echo GRT-FF-DIED >$S; grep -v '^$' /tmp/ff.err | tail -3 | sed 's/^/GRT-FF-ERR /' >$S; }
DISPLAY=:0 XAUTHORITY=/var/run/lightdm/root/:0 GSK_RENDERER=cairo setsid /usr/bin/grt-software --gui >/tmp/gs.log 2>&1 &
sleep 15
pgrep -f 'grt-software --gui' >/dev/null && echo GRT-INSTALLER-UP >$S || { echo GRT-INSTALLER-DIED >$S; grep -v '^$' /tmp/gs.log | tail -4 | sed 's/^/GRT-INSTALLER-ERR /' >$S; }
echo GRT-DONE >$S
"""


def main():
    # --profiles DIR tests replacement AppArmor profiles without releasing
    # anything: DIR's usr.bin.grt-* files go into a tar on a virtio disk, and
    # the guest loads them over the packaged ones after the install. That is
    # how a profile fix is proven before it is published, rather than after.
    args = sys.argv[1:]
    profiles = None
    if "--profiles" in args:
        i = args.index("--profiles")
        profiles = Path(args[i + 1]).resolve()
        del args[i:i + 2]
    # --packages DIR installs DIR's .deb files over the medium's own, so that
    # programs not released yet are tested on both systems first.
    packages = None
    if "--packages" in args:
        i = args.index("--packages")
        packages = Path(args[i + 1]).resolve()
        del args[i:i + 2]
    if not args:
        raise SystemExit("usage: test-confinement.py [--profiles DIR] [--packages DIR] <iso>")
    iso = Path(args[0]).resolve()
    root = Path(__file__).resolve().parent.parent
    out = root / "out" / "test"
    out.mkdir(parents=True, exist_ok=True)
    # On disk, under out/, and removed at the end. /tmp is a tmpfs on most
    # machines, and this filled one: a kernel and an initrd per run, and for the
    # install test a 20 GiB disk image that the installation itself fills with
    # gigabytes. Only the logs and screenshots in out/test are kept.
    (out / "work").mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="grt-confine-", dir=out / "work"))
    import atexit
    atexit.register(shutil.rmtree, work, True)
    name = iso.stem

    append = extract(iso, work)
    guest = GUEST.replace("@APPS@", " ".join(APPS))

    # The script travels on a virtio disk, not on the kernel command line.
    #
    # It used to be gzipped and base64'd into systemd.run, and the command line
    # is 2048 bytes on x86_64, truncated past that without a word. This script
    # reached 2051 the moment it learned to use the session bus, and the two
    # earlier tests in this directory each lost a run to the same limit. A disk
    # has no such limit: the command line now carries only the few dozen bytes
    # that read the script off it.
    payload = work / "payload"
    payload.mkdir()
    (payload / "guest.sh").write_text(guest)
    members = ["guest.sh"]
    if profiles:
        files = sorted(p.name for p in profiles.glob("usr.bin.grt-*"))
        if not files:
            raise SystemExit(f"no usr.bin.grt-* profiles in {profiles}")
        (payload / "profiles").mkdir()
        for f in files:
            (payload / "profiles" / f).write_bytes((profiles / f).read_bytes())
        members.append("profiles")
        print(f"   injecting {len(files)} replacement profile(s) from {profiles}")
    if packages:
        debs = sorted(packages.glob("*.deb"))
        if not debs:
            raise SystemExit(f"no .deb packages in {packages}")
        (payload / "packages").mkdir()
        for deb in debs:
            shutil.copy(deb, payload / "packages" / deb.name.replace(" ", "-"))
        members.append("packages")
        print(f"   installing {len(debs)} package(s) from {packages} over the medium's")
    tar = work / "payload.tar"
    subprocess.run(["tar", "-C", str(payload), "-cf", str(tar), *members], check=True)
    extra = ["-drive", f"file={tar},format=raw,if=virtio,readonly=on"]

    # udev may not have created /dev/vda by the time systemd.run fires.
    boot = ("for i in 1 2 3 4 5 6 7 8 9 10; do [ -b /dev/vda ] && break; sleep 1; done; "
            "tar -xOf /dev/vda guest.sh | sh")
    run_value = f'systemd.run="/bin/sh -c \'{boot}\'"'
    print(f"   kernel command line: {len(append) + len(run_value) + 40} bytes of 2048")

    # KVM where this user can use it. The older tests ran without it and spent
    # three minutes reaching a desktop; a timeout misread as a hang is an
    # afternoon spent looking for a bug that is not there.
    accel = (["-accel", "kvm", "-cpu", "host"]
             if os.access("/dev/kvm", os.R_OK | os.W_OK) else [])

    qmp = f"/tmp/grt-qmp-{os.getpid()}"
    ser = work / "serial.log"
    if os.path.exists(qmp):
        os.unlink(qmp)
    cmd = ["qemu-system-x86_64", "-machine", "q35", "-m", "3072", "-smp", "2", *accel,
           "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
           "-append", f"{append} console=ttyS0,115200 {run_value}",
           "-drive", f"file={iso},media=cdrom,readonly=on", *extra,
           "-display", "none", "-vga", "std",
           "-serial", f"file:{ser}",
           "-qmp", f"unix:{qmp},server,nowait", "-no-reboot"]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(f"booting {name}{' with KVM' if accel else ''}; installing and running ten programs")

    png = out / f"confinement-{name}.png"
    shot = False
    start = time.time()
    text = ""
    while time.time() - start < TIMEOUT:
        time.sleep(5)
        text = ser.read_text(errors="replace") if ser.exists() else ""
        if not shot and "GRT-SHOT" in text:
            try:
                screendump(qmp, png)
            except Exception as e:
                print(f"   screendump failed: {e}")
            shot = True
        if "GRT-DONE" in text or proc.poll() is not None:
            break
    proc.terminate()
    try:
        proc.wait(timeout=20)
    except subprocess.TimeoutExpired:
        proc.kill()
    if os.path.exists(qmp):
        os.unlink(qmp)
    (out / f"confinement-{name}.log").write_text(text)

    ok = True
    bus = re.search(r"GRT-BUS (\S+)", text)
    xs = re.search(r"GRT-X (.+)", text)
    print(f"   X authority: {xs.group(1).strip() if xs else 'unknown'}; "
          f"session bus: {bus.group(1) if bus else 'unknown'}"
          + ("" if bus and bus.group(1) == "yes" else
             "  (without it the programs never talk D-Bus, and D-Bus denials go unseen)"))
    # A run without the bus measures a desktop nobody has. It used to pass.
    ok &= bool(bus and bus.group(1) == "yes")
    aad = re.search(r"GRT-AA-DBUS (\S+)", text)
    print(f"   the kernel mediates D-Bus for AppArmor: {aad.group(1) if aad else 'unknown'}"
          + ("" if aad and aad.group(1) == "yes" else
             "  (so the profiles' dbus rules are not enforced, and no D-Bus denial can appear)"))

    if profiles:
        injected = "GRT-INJECTED" in text
        print(f"   replacement profiles loaded in the guest: {'yes' if injected else 'NO'}")
        ok &= injected

    if packages:
        placed = re.search(r"GRT-PACKAGES-RC=0\b", text)
        print(f"   packages installed over the medium's: {'yes' if placed else 'NO'}")
        for line in re.findall(r"GRT-PACKAGES-ERR (.*)", text):
            print(f"      {line[:160]}")
        ok &= bool(placed)

    rc = re.search(r"GRT-INSTALL-RC=(\d+)", text)
    print(f"   install of all ten from the pool: {'ok' if rc and rc.group(1) == '0' else 'FAILED'}")
    ok &= bool(rc and rc.group(1) == "0")

    loaded = {m.group(1): m.group(2) for m in re.finditer(r"GRT-AA (\S+) \((\w+)\)", text)}
    print(f"   profiles loaded by the kernel: {len(loaded)} of {len(APPS)}")
    for a in APPS:
        mode = loaded.get(a)
        if mode != "enforce":
            ok = False
            print(f"      {a}: {mode or 'NOT LOADED'}")

    print("   each program, running, as the kernel sees it:")
    for m in re.finditer(r"GRT-APP (\S+) (\S+) data=(\S+) label=(.*)", text):
        a, st, data, label = m.group(1), m.group(2), m.group(3), m.group(4).strip()
        confined = label.startswith(a) and "enforce" in label
        good = st == "up" and data == "yes" and confined
        ok &= good
        print(f"      {'ok ' if good else 'BAD'} {a:<11} {st:<5} data dir: {data:<4} label: {label}")

    on_bus = {m.group(1): m.group(2).strip() for m in re.finditer(r"GRT-APP-BUS (\S+) (.*)", text)}
    seen_on_bus = [a for a, n in on_bus.items() if n != "none"]
    print(f"   programs seen on the session bus while they ran: {len(seen_on_bus)} of {len(APPS)}"
          + (f"  ({', '.join(sorted(set(n for n in on_bus.values() if n != 'none')))[:200]})" if seen_on_bus else ""))
    # Every one: a program off the bus is not running the way a person runs it.
    ok &= len(seen_on_bus) == len(APPS)

    errs = [l[len("GRT-ERR "):] for l in text.splitlines() if l.startswith("GRT-ERR ")]
    if errs:
        print("   why the ones that died, died (their own last lines):")
        for e in errs:
            print(f"      {e[:160]}")

    # Zero denials only means something if denials could have been seen at all.
    # The profile loads during the install log apparmor="STATUS" lines through
    # the same path a denial would take; if there are none, the zero below is
    # silence, not an answer.
    vis = re.search(r"GRT-AUDIT-VISIBLE (\d+)", text)
    seen = int(vis.group(1)) if vis else 0
    print(f"   apparmor messages visible in the kernel log before the run: {seen}"
          + ("" if seen else "  (so a count of zero denials below would prove nothing)"))
    if not seen:
        ok = False

    # Denials the harness causes and a real session would not. Each one says
    # why, so the list cannot quietly grow into a place to hide things.
    # dbus-launch used to be here: GLib found no session bus and tried to
    # start one. The programs now have the session's bus, so it is not.
    expected = {}
    total = re.search(r"GRT-DENIED-TOTAL (\d+)", text)
    print(f"   apparmor denials while they ran: {total.group(1) if total else 'unknown'}")
    unexpected = 0
    for line in text.splitlines():
        if not line.startswith("GRT-DENIED "):
            continue
        parts = line[len("GRT-DENIED "):].split(None, 3)
        if len(parts) < 4:
            unexpected += 1
            print(f"      ?   {line}")
            continue
        # `target`, not `name`: `name` is the image's, and the files reported
        # at the end are named after it. Reusing it here printed the log's
        # path as the last denied file.
        count, prof, op, target = parts
        # The kernel writes a name containing a space or anything unusual as
        # bare hex — "GRT Notes" arrives as 475254204E6F746573 — so it is decoded
        # here, or the report shows a number where a folder name should be.
        if re.fullmatch(r"(?:[0-9A-F]{2})+", target):
            try:
                target = bytes.fromhex(target).decode()
            except ValueError:
                pass
        why = expected.get((op, target))
        if why:
            print(f"      {count:>3}x {prof}: {op} {target}  (expected: {why})")
        else:
            unexpected += 1
            print(f"      {count:>3}x {prof}: {op} {target}  <- UNEXPECTED")
    if unexpected:
        ok = False
        print(f"   {unexpected} unexpected kind(s) of denial: the profiles are not finished")

    # The browser, from the same pool and just as offline: installed, then run
    # headless long enough to render a page, which is the least that "it works"
    # can mean without someone looking at it.
    ff = re.search(r"GRT-FF-INSTALL=(\d+)", text)
    ff_ok = bool(ff and ff.group(1) == "0" and "GRT-FF-RAN" in text)
    print(f"   Firefox ESR from the pool: installed {'yes' if ff and ff.group(1) == '0' else 'NO'}, "
          f"rendered a page {'yes' if 'GRT-FF-RAN' in text else 'NO'}")
    for l in text.splitlines():
        if l.startswith("GRT-FF-ERR "):
            print(f"      {l[len('GRT-FF-ERR '):][:150]}")
    ok &= ff_ok

    if "GRT-INSTALLER-UP" in text:
        print("   installer window (GTK 4 on a GTK 3 desktop): started and stayed up")
    else:
        ok = False
        print("   installer window: DID NOT STAY UP")
        for l in text.splitlines():
            if l.startswith("GRT-INSTALLER-ERR"):
                print(f"      {l[len('GRT-INSTALLER-ERR '):]}")

    if "GRT-DONE" not in text:
        ok = False
        print("   the guest did not finish (timeout, or the boot stopped early)")
    print(f"   screenshot: {png if shot else 'none'}")
    print(f"   serial log: {out / f'confinement-{name}.log'}")
    print("CONFINEMENT: " + ("PASS" if ok else "FAIL"))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
