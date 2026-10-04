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
WAIT = 330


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

    # Install from the pool, then start the application as the live user on the
    # display that is already there. Output goes to the serial console, which is
    # where a WebKit complaint about its sandbox would appear.
    script = (
        # The same scoped refresh the installer does. The image ships no apt
        # lists, so without this apt says "Unable to locate package" — and a
        # test that skips the step the product performs is testing a path
        # nobody takes.
        "apt-get update -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/grt-local.list "
        "-o Dir::Etc::sourceparts=- -o APT::Get::List-Cleanup=0 > /dev/ttyS0 2>&1; "
        f"apt-get install --no-install-recommends -y {MODULE} > /dev/ttyS0 2>&1; "
        f"echo GRT-INSTALL-RC=$? > /dev/ttyS0; "
        "for i in 1 2 3 4 5 6 7 8 9 10; do [ -S /tmp/.X11-unix/X0 ] && break; sleep 3; done; "
        f"su grt -c 'DISPLAY=:0 setsid {MODULE}' > /dev/ttyS0 2>&1 & "
        "echo GRT-LAUNCHED > /dev/ttyS0")

    qmp = f"/tmp/grt-qmp-{os.getpid()}"
    ser = work / "serial.log"
    for p in (qmp,):
        if os.path.exists(p):
            os.unlink(p)

    cmd = [
        "qemu-system-x86_64", "-machine", "q35", "-m", "3072", "-smp", "2",
        "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
        "-append", f'{append} console=ttyS0,115200 systemd.run="/bin/sh -c \'{script}\'"',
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
