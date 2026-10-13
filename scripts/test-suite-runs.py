#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Does the GRT suite actually run on this image?

Installs one module from the on-medium pool and launches it on the live
desktop, then screenshots the result. Two questions at once:

  - can a module be installed offline, from the pool, on a booted system
    (and not only in a chroot, which is where it had been tested until now)
  - does a Tauri application start at all

The second matters most on Chik. WebKitGTK confines its web process with
bubblewrap, which needs unprivileged user namespaces, and Chik sets
kernel.unprivileged_userns_clone=0 and user.max_user_namespaces=0. If that
combination stops the suite from starting, writing AppArmor profiles for it
would be confining something that never runs.
"""

import json
import os
import re
import shlex
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

MODULE = "grt-read"
WAIT = 620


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


def main():
    if len(sys.argv) < 2:
        raise SystemExit("usage: test-suite-runs.py <iso>")
    iso = Path(sys.argv[1]).resolve()
    root = Path(__file__).resolve().parent.parent
    work = Path(tempfile.mkdtemp(prefix="grt-suite-"))
    out = root / "out" / "test"
    out.mkdir(parents=True, exist_ok=True)
    name = iso.stem

    append = extract(iso, work)

    # The guest script, passed as base64.
    #
    # systemd.run takes one quoted value, the script needs /bin/sh -c '...',
    # and su needs -c '...' inside that. Three levels of quoting on a kernel
    # command line mangled the launch silently: the install ran, the
    # application never started, and nothing said so. base64 has no quotes in
    # it, so there is nothing left to nest.
    guest = f"""
# systemd.run boots into kernel-command-line.target, not graphical.target, so
# the display manager is never started and /tmp/.X11-unix stays empty. The test
# was asking a boot that does not start a desktop whether the desktop was up.
# Neither live-config nor the display manager runs in this target, so the
# account does not exist and there is no screen. Both are started here. The
# first attempt at this reported the application as DIED when what had actually
# happened was "su: user grt does not exist".
systemctl start live-config.service > /dev/null 2>&1
systemctl start display-manager.service > /dev/null 2>&1

for i in $(seq 1 40); do
  id grt > /dev/null 2>&1 && break
  sleep 3
done

for i in $(seq 1 100); do
  [ -S /tmp/.X11-unix/X0 ] && break
  sleep 3
done
if [ -S /tmp/.X11-unix/X0 ]; then
  echo GRT-X-READY > /dev/ttyS0
else
  echo GRT-X-MISSING > /dev/ttyS0
  pgrep -a Xorg > /dev/ttyS0 2>&1
  ls -la /tmp/.X11-unix/ > /dev/ttyS0 2>&1
fi

apt-get update -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/grt-local.list \
  -o Dir::Etc::sourceparts=/dev/null -o APT::Get::List-Cleanup=0 > /dev/null 2>&1
apt-get install --no-install-recommends -y {MODULE} > /dev/null 2>&1
echo GRT-INSTALL-RC=$? > /dev/ttyS0

# Unprivileged user namespaces, which is what WebKitGTK wants for its own
# sandbox and what Chik sets to zero. Reported either way, because it is the
# thing the whole test exists to find out about.
echo GRT-USERNS=$(sysctl -n kernel.unprivileged_userns_clone 2>/dev/null)/$(sysctl -n user.max_user_namespaces 2>/dev/null) > /dev/ttyS0

# The X cookie. Without it GTK cannot open the display at all and the
# application dies with "Authorization required, but no authorization protocol
# specified" long before WebKit is reached — which is what the previous run
# reported as DIED.
XA=""
for i in $(seq 1 30); do
  for c in /home/grt/.Xauthority /var/run/lightdm/root/:0; do
    [ -r "$c" ] && XA="$c" && break 2
  done
  sleep 3
done
echo GRT-XAUTH=${{XA:-none}} > /dev/ttyS0

if id grt > /dev/null 2>&1; then
  echo GRT-AS=grt > /dev/ttyS0
  su grt -c "DISPLAY=:0 XAUTHORITY=$XA setsid {MODULE}" > /dev/ttyS0 2>&1 &
else
  # Still answers the question: with user.max_user_namespaces=0 nobody can
  # create one, root included, so WebKit's sandbox fails the same way.
  echo GRT-AS=root > /dev/ttyS0
  HOME=/root DISPLAY=:0 XAUTHORITY=$XA setsid {MODULE} > /dev/ttyS0 2>&1 &
fi
echo GRT-LAUNCHED > /dev/ttyS0

# Starting is not staying up: a WebKit process that cannot build its sandbox
# dies seconds later.
sleep 75
if pgrep -f {MODULE} > /dev/null 2>&1; then
  echo GRT-STILL-RUNNING > /dev/ttyS0
else
  echo GRT-DIED > /dev/ttyS0
fi
"""
    # gzip, then base64.
    #
    # The kernel command line is 2048 bytes on x86_64 and is truncated past
    # that without a word. Plain base64 of this script came to 2444 and the
    # boot simply did nothing: no unit ran, no error, three fields reporting
    # "no". Compressed it is about a third of that.
    import base64 as _b64
    import gzip as _gz
    # Comments belong in the source above, where someone reads them, not in the
    # payload, where they are bytes of a command line with 2048 of them in
    # total. Stripping them is the difference between fitting and not.
    lean = "\n".join(
        l for l in guest.splitlines()
        if l.strip() and not l.lstrip().startswith("#")
    )
    packed = _b64.b64encode(_gz.compress(lean.encode(), 9)).decode()
    run_value = f'systemd.run="/bin/sh -c \'echo {packed} | base64 -d | gunzip | sh\'"'
    budget = len(append) + len(run_value) + 40
    print(f"   kernel command line: {budget} bytes of 2048")
    if budget > 2000:
        raise SystemExit("the command line would be truncated; shorten the guest script")

    qmp = f"/tmp/grt-qmp-{os.getpid()}"
    ser = work / "serial.log"
    for p in (qmp,):
        if os.path.exists(p):
            os.unlink(p)

    cmd = [
        "qemu-system-x86_64", "-machine", "q35", "-m", "3072", "-smp", "2",
        "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
        "-append", f"{append} console=ttyS0,115200 {run_value}",
        "-drive", f"file={iso},media=cdrom,readonly=on",
        "-display", "none", "-vga", "std",
        "-serial", f"file:{ser}",
        "-qmp", f"unix:{qmp},server,nowait",
        "-no-reboot",
    ]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(f"booting {name}; waiting {WAIT}s for the desktop and the application")
    time.sleep(WAIT)

    png = out / f"suite-{name}.png"
    try:
        screendump(qmp, png)
    except Exception as e:
        print(f"   screendump failed: {e}")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
        if os.path.exists(qmp):
            os.unlink(qmp)

    text = ser.read_text(errors="replace") if ser.exists() else ""
    (out / f"suite-{name}.log").write_text(text)

    rc = re.search(r"GRT-INSTALL-RC=(\d+)", text)
    print(f"   install from the pool: {'ok' if rc and rc.group(1) == '0' else 'FAILED'}")
    print(f"   X display:             {'ready' if 'GRT-X-READY' in text else 'MISSING'}")
    u = re.search(r"GRT-USERNS=(\S+)", text)
    if u:
        print(f"   user namespaces:       {u.group(1)}  (unprivileged_userns_clone/max_user_namespaces)")
    xa = re.search(r"GRT-XAUTH=(\S+)", text)
    if xa:
        print(f"   X authority:           {xa.group(1)}")
    who = re.search(r"GRT-AS=(\S+)", text)
    print(f"   launched:              {'yes' if 'GRT-LAUNCHED' in text else 'no'}"
          + (f" (as {who.group(1)})" if who else ""))
    if "GRT-STILL-RUNNING" in text:
        print(f"   {MODULE} after 75s:   still running")
    elif "GRT-DIED" in text:
        print(f"   {MODULE} after 75s:   DIED")
    else:
        print(f"   {MODULE} after 75s:   unknown (the boot did not get that far)")
    for pat, label in [
        (r"bwrap|bubblewrap", "bubblewrap"),
        (r"user namespace|userns|clone3|EPERM", "user namespaces"),
        (r"Failed to (start|create)|cannot open display|GLib-GIO.*ERROR", "startup errors"),
    ]:
        hits = [l for l in text.splitlines() if re.search(pat, l, re.I)]
        if hits:
            print(f"   {label}:")
            for h in hits[:4]:
                print(f"      {h.strip()[:140]}")
    print(f"   screenshot: {png}")
    print(f"   serial log: {out / f'suite-{name}.log'}")


if __name__ == "__main__":
    main()
