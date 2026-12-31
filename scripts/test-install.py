#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Does the installer put a system on a disk, and does that disk then boot?

Two boots, because those are two questions.

Boot 1 starts the live image under UEFI firmware, with an empty 20 GiB disk
attached, and runs the installer unattended against it with --execute: the same
engine the window uses, writing for real. UEFI rather than a plain direct kernel
boot because grub-install writes a firmware boot entry, and a system booted
without EFI has no variables to write it to.

Boot 2 throws the first firmware away and starts the installed disk alone, under
fresh firmware with Microsoft's keys enrolled and Secure Boot enforcing — the
state of a retail laptop. Nothing of boot 1 remains but the disk, so the only
way in is the removable path grub-install writes, through Debian's signed shim.
The initramfs asks for the disk passphrase on the serial console; the test types
it. Then it logs in as the account the installer created and asks the system
what it is: its name, whether Secure Boot is on, what the root filesystem sits
on, whether the live session's passwordless administrator came along.

The engine had never written to a disk before this test existed.

    ./scripts/test-install.py [--plain] [--installer PATH] out/grt-chik-os-*.iso

--installer replaces the image's installer with another binary for the run,
which is how an engine change is tested before an image is rebuilt around it.
"""

import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

OVMF_CODE = "/usr/share/OVMF/OVMF_CODE_4M.fd"
OVMF_VARS = "/usr/share/OVMF/OVMF_VARS_4M.fd"
OVMF_CODE_SB = "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd"
OVMF_VARS_MS = "/usr/share/OVMF/OVMF_VARS_4M.ms.fd"

USER = "tester"
PASSWORD = "prova-di-installazione"
PASSPHRASE = "frase di prova per il disco"
HOST = "grt-installed"
# Not UTC, which is what an installation with no choice gets: a zone that has to
# be written for the installed system to show it.
ZONE = "Europe/Rome"

GUEST = r"""
S=/dev/ttyS0
systemctl start live-config.service >/dev/null 2>&1
for i in $(seq 1 40); do id grt >/dev/null 2>&1 && break; sleep 3; done
echo "GRT-LIVE-USER-BEFORE=$(id grt >/dev/null 2>&1 && echo present || echo absent) sudoers=$(test -e /etc/sudoers.d/live && echo present || echo absent) polkit=$(test -e /usr/share/polkit-1/rules.d/sudo_on_live.rules && echo present || echo absent) autologin=$(grep -q '^autologin-user=grt' /etc/lightdm/lightdm.conf && echo present || echo absent)" >$S
mkdir -p /tmp/p && tar -C /tmp/p -xf /dev/vda
I=/usr/bin/grt-software
[ -x /tmp/p/installer ] && I=/tmp/p/installer && echo GRT-USING-INJECTED-INSTALLER >$S
# The window is opened from a desktop, after Chik has closed module loading;
# this boot never reaches that point by itself, so it is closed here. Without
# it the test installed with every module still loadable and passed while the
# window's installation failed at the device mapper. The service's own sysctl,
# not the service: it wants multi-user.target, which starts a login on this
# serial line and cuts the installer's output off.
if [ -e /usr/lib/systemd/system/grt-lock-modules.service ]; then
  sysctl -q kernel.modules_disabled=1
  echo "GRT-MODULES-LOCKED=$(cat /proc/sys/kernel/modules_disabled)" >$S
fi
echo GRT-INSTALL-START >$S
$I --install-to /dev/vdb --user @USER@ --hostname @HOST@ --timezone @ZONE@ --password-file /tmp/p/pw --passphrase-file /tmp/p/pp --encrypt --execute >$S 2>&1
echo "GRT-INSTALL-RC=$?" >$S
if [ -e /dev/mapper/grt-root ]; then
  dmsetup info -c --noheadings -o name,open grt-root 2>/dev/null | sed 's/^/GRT-HOLD dm /' >$S
  for f in /proc/[0-9]*/mountinfo; do grep -q 'grt-root\|/target' $f 2>/dev/null && pid=${f#/proc/} && pid=${pid%/mountinfo} && echo "GRT-HOLD ns pid=$pid comm=$(cat /proc/$pid/comm) $(grep -m1 'grt-root\|/target' $f | cut -d' ' -f5)" >$S; done
  findmnt -rn -S /dev/mapper/grt-root | sed 's/^/GRT-HOLD mount /' >$S
fi
mkdir -p /mnt/esp && mount -o ro /dev/vdb1 /mnt/esp 2>/dev/null && find /mnt/esp -maxdepth 3 | sed 's/^/GRT-ESP /' >$S; umount /mnt/esp 2>/dev/null
sync
echo GRT-INSTALL-DONE >$S
systemctl poweroff -ff
"""


def brand_pixels(png: Path) -> int:
    """How much of the screenshot is the project's yellow, #ffcc00.

    The greeter's background is near-black with the logo on it, so a count in
    the thousands means the logo is being drawn and a count near zero means a
    black screen or a text console.
    """
    from PIL import Image
    im = Image.open(png).convert("RGB")
    n = 0
    for r, g, b in im.getdata():
        if r > 190 and 140 < g < 230 and b < 90:
            n += 1
    return n


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, **kw)


def extract(iso: Path, out: Path) -> str:
    run(["podman", "run", "--rm", "-v", f"{iso}:/iso:ro,Z", "-v", f"{out}:/o:Z",
         "grt-os-build:trixie", "sh", "-c",
         "xorriso -osirrox on -indev /iso -extract /live/vmlinuz /o/vmlinuz "
         "-extract /live/initrd.img /o/initrd.img "
         "-extract /boot/grub/grub.cfg /o/grub.cfg 2>/dev/null; chmod 0644 /o/*"])
    cfg = (out / "grub.cfg").read_text(errors="replace")
    m = re.search(r"(boot=live[^\n]*)", cfg)
    if not m:
        raise SystemExit("no command line in the ISO")
    return re.sub(r"findiso=\S*", "", m.group(1)).strip()


def screendump(qmp_path: str, png: Path):
    import json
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
    return cmd({"execute": "screendump", "arguments": {"filename": str(png), "format": "png"}})


def accel():
    return (["-accel", "kvm", "-cpu", "host"]
            if os.access("/dev/kvm", os.R_OK | os.W_OK) else [])


class Serial:
    """A two-way serial console: read what the guest prints, type into it."""

    def __init__(self, path: str):
        self.path = path
        self.sock = None
        self.buf = b""

    def connect(self, timeout=30):
        end = time.time() + timeout
        while time.time() < end:
            try:
                s = socket.socket(socket.AF_UNIX)
                s.connect(self.path)
                s.settimeout(0.5)
                self.sock = s
                return
            except OSError:
                time.sleep(0.5)
        raise SystemExit("could not attach to the serial console")

    def pump(self):
        try:
            while True:
                chunk = self.sock.recv(65536)
                if not chunk:
                    break
                self.buf += chunk
        except (socket.timeout, BlockingIOError):
            pass

    def wait_for(self, pattern: bytes, timeout: float) -> bool:
        end = time.time() + timeout
        while time.time() < end:
            self.pump()
            if re.search(pattern, self.buf):
                return True
        return False

    def send(self, text: str):
        self.sock.sendall(text.encode())

    @property
    def text(self):
        return self.buf.decode(errors="replace")


def main():
    args = sys.argv[1:]
    # --plain installs without encryption: Snek's default, and a different disk
    # entirely — no /boot partition, the root on partition two, no crypttab, no
    # passphrase at boot. A layout nobody has booted is a layout nobody knows works.
    plain = "--plain" in args
    if plain:
        args.remove("--plain")
    injected = None
    if "--installer" in args:
        i = args.index("--installer")
        injected = Path(args[i + 1]).resolve()
        del args[i:i + 2]
    if not args:
        raise SystemExit("usage: test-install.py [--plain] [--installer PATH] <iso>")
    iso = Path(args[0]).resolve()
    for f in (OVMF_CODE, OVMF_VARS, OVMF_CODE_SB, OVMF_VARS_MS):
        if not Path(f).exists():
            raise SystemExit(f"missing {f} — apt install ovmf")

    root = Path(__file__).resolve().parent.parent
    out = root / "out" / "test"
    out.mkdir(parents=True, exist_ok=True)
    # On disk, under out/, and removed at the end. /tmp is a tmpfs on most
    # machines, and this filled one: a kernel and an initrd per run, and for the
    # install test a 20 GiB disk image that the installation itself fills with
    # gigabytes. Only the logs and screenshots in out/test are kept.
    (out / "work").mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="grt-install-", dir=out / "work"))
    import atexit
    atexit.register(shutil.rmtree, work, True)
    name = iso.stem
    ok = True

    append = extract(iso, work)
    payload = work / "payload"
    payload.mkdir()
    (payload / "guest.sh").write_text(
        GUEST.replace("@USER@", USER).replace("@HOST@", HOST).replace("@ZONE@", ZONE)
        .replace("--encrypt --execute", "--no-encrypt --execute" if plain else "--encrypt --execute"))
    # The secrets travel in files, as they must: the installer refuses them as
    # arguments, and so would anything that took this test as an example.
    (payload / "pw").write_text(PASSWORD + "\n")
    (payload / "pp").write_text(PASSPHRASE + "\n")
    members = ["guest.sh", "pw", "pp"]
    if injected:
        shutil.copy(injected, payload / "installer")
        os.chmod(payload / "installer", 0o755)
        members.append("installer")
        print(f"   injecting the installer from {injected}")
    tar = work / "payload.tar"
    run(["tar", "-C", str(payload), "-cf", str(tar), *members])

    disk = work / "target.qcow2"
    run(["qemu-img", "create", "-f", "qcow2", str(disk), "20G"])
    vars1 = work / "vars1.fd"
    shutil.copy(OVMF_VARS, vars1)

    boot = ("for i in 1 2 3 4 5 6 7 8 9 10; do [ -b /dev/vda ] && break; sleep 1; done; "
            "tar -xOf /dev/vda guest.sh | sh")
    run_value = f'systemd.run="/bin/sh -c \'{boot}\'"'

    # ---- boot 1: install -----------------------------------------------------
    ser1 = work / "install.log"
    cmd1 = ["qemu-system-x86_64", "-machine", "q35", "-m", "3072", "-smp", "2", *accel(),
            "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={OVMF_CODE}",
            "-drive", f"if=pflash,format=raw,unit=1,file={vars1}",
            "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
            "-append", f"{append} console=ttyS0,115200 {run_value}",
            "-drive", f"file={iso},media=cdrom,readonly=on",
            "-drive", f"file={tar},format=raw,if=virtio,readonly=on",
            "-drive", f"file={disk},format=qcow2,if=virtio",
            "-display", "none", "-serial", f"file:{ser1}", "-no-reboot"]
    print(f"boot 1: installing {name} onto an empty 20 GiB disk")
    p1 = subprocess.Popen(cmd1, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        p1.wait(timeout=2400)
    except subprocess.TimeoutExpired:
        p1.kill()
        print("   boot 1 did not finish in 40 minutes")
        ok = False
    text1 = ser1.read_text(errors="replace") if ser1.exists() else ""
    (out / f"install-{name}.log").write_text(text1)

    before = re.search(r"GRT-LIVE-USER-BEFORE=(\S+) sudoers=(\S+) polkit=(\S+) autologin=(\S+)", text1)
    print(f"   live account before installing: {before.group(1) if before else '?'}, "
          f"its passwordless sudo rule: {before.group(2) if before else '?'}, "
          f"polkit rule: {before.group(3) if before else '?'}, "
          f"autologin: {before.group(4) if before else '?'}"
          "  (all must be present, or the check after the install proves nothing)")
    if not before or any(g != "present" for g in before.groups()):
        ok = False
    esp = [l[len("GRT-ESP "):] for l in text1.splitlines() if l.startswith("GRT-ESP ")]
    if esp:
        print("   what the ESP holds: " + "  ".join(e.replace("/mnt/esp", "") or "/" for e in esp if e.count("/") >= 3))

    locked = re.search(r"GRT-MODULES-LOCKED=(\d)", text1)
    if "chik" in name:
        print(f"   module loading closed before installing, as on a desktop: "
              f"{'yes' if locked and locked.group(1) == '1' else 'NO'}")
        if not locked or locked.group(1) != "1":
            ok = False
    rc = re.search(r"GRT-INSTALL-RC=(\d+)", text1)
    steps_ok = len(re.findall(r"^ok\s{9}", text1, re.M))
    failed = [l for l in text1.splitlines() if l.startswith(("FAILED", "           "))]
    print(f"   installer exit status: {rc.group(1) if rc else 'never reported'}"
          f"   steps completed: {steps_ok}")
    if failed:
        print("   what failed:")
        for l in failed[:14]:
            print(f"      {l.strip()[:160]}")
    holders = [l[len("GRT-HOLD "):] for l in text1.splitlines() if l.startswith("GRT-HOLD ")]
    if holders:
        print("   what still held the encrypted root after the install:")
        for h in holders[:12]:
            print(f"      {h.strip()[:150]}")
    # Only the last step failing — closing the container, after the unmount —
    # leaves a complete disk behind, and whether that disk boots is worth
    # learning in the same run rather than the next one.
    only_close = failed and all("cryptsetup close" in l for l in failed if l.startswith("FAILED"))
    if not rc or rc.group(1) != "0":
        ok = False
        if not (only_close and esp):
            print(f"   install log: {out / f'install-{name}.log'}")
            print("INSTALL: FAIL")
            sys.exit(1)
        print("   only the final close failed; booting the disk anyway to learn the rest")

    # ---- boot 2: the installed disk, alone, Secure Boot enforcing -----------
    vars2 = work / "vars2.fd"
    shutil.copy(OVMF_VARS_MS, vars2)
    sock = str(work / "serial.sock")
    cmd2 = ["qemu-system-x86_64", "-machine", "q35,smm=on", "-m", "3072", "-smp", "2", *accel(),
            "-global", "driver=cfi.pflash01,property=secure,value=on",
            "-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={OVMF_CODE_SB}",
            "-drive", f"if=pflash,format=raw,unit=1,file={vars2}",
            "-drive", f"file={disk},format=qcow2,if=virtio",
            "-display", "none", "-vga", "std", "-serial", f"unix:{sock},server,nowait",
            "-qmp", f"unix:{work / 'qmp.sock'},server,nowait", "-no-reboot"]
    print("boot 2: the installed disk alone, fresh firmware, Secure Boot enforcing")
    p2 = subprocess.Popen(cmd2, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    con = Serial(sock)
    con.connect()

    def check(label, good, detail=""):
        nonlocal ok
        ok &= good
        print(f"   {'ok ' if good else 'BAD'} {label}{(': ' + detail) if detail else ''}")

    if plain:
        asked = True
    else:
        asked = con.wait_for(rb"(?i)(please unlock disk|enter passphrase)", 240)
        check("the initramfs asked for the disk passphrase", asked)
    if not asked:
        # grub draws on the screen, not the serial console: if the boot stopped
        # there, this is the only way to see where.
        shot = out / f"installed-boot-{name}.png"
        try:
            screendump(str(work / "qmp.sock"), shot)
            print(f"   the screen at that moment: {shot}")
        except Exception as e:
            print(f"   screendump failed: {e}")
    if asked and not plain:
        con.send(PASSPHRASE + "\n")
    login = con.wait_for(rb"login: ?$", 300)
    check("the installed system reached a login prompt", login)
    if login:
        con.send(USER + "\n")
        con.wait_for(rb"(?i)password: ?$", 30)
        con.send(PASSWORD + "\n")
        con.wait_for(rb"\$ ?$", 60)
        probe = ("echo GRT-OS=$(sed -n 's/^PRETTY_NAME=//p' /etc/os-release); "
                 "echo GRT-SB=$(od -An -t u1 /sys/firmware/efi/efivars/SecureBoot-* 2>/dev/null | awk '{print $NF}'); "
                 "echo GRT-ROOT=$(findmnt -no SOURCE /); "
                 "echo GRT-LIVEUSER=$(getent passwd grt >/dev/null && echo present || echo absent); "
                 "echo GRT-LIVESUDO=$(test -e /etc/sudoers.d/live && echo present || echo absent); "
                 "echo GRT-LIVEPOLKIT=$(test -e /usr/share/polkit-1/rules.d/sudo_on_live.rules && echo present || echo absent); "
                 "echo GRT-AUTOLOGIN=$(grep -rqsE '^ *autologin-user *= *[^ ]' /etc/lightdm && echo present || echo absent); "
                 "echo GRT-HOST=$(hostname); "
                 "echo GRT-ZONE=$(readlink /etc/localtime | sed 's|.*/zoneinfo/||') $(cat /etc/timezone) $(date +%Z); "
                 "echo GRT-SUDO=$(sudo -n true 2>/dev/null && echo nopasswd || echo asks); "
                 "H=$(mktemp -d); HOME=$H /usr/libexec/grt/software-firstrun; "
                 "echo GRT-FIRSTRUN=$(test -e $H/.config/grt/.firstrun-done && echo opened || echo quiet); "
                 # grub.cfg is root's to read. Last, after GRT-SUDO: once sudo has
                 # the password it stops asking, and that check would read wrong.
                 f"G=$(printf '%s\\n' '{PASSWORD}' | sudo -S -p '' cat /boot/grub/grub.cfg 2>/dev/null); "
                 "echo GRT-GRUB=$(printf '%s\\n' \"$G\" | grep -c 'menu_color_normal=yellow/black') "
                 "$(printf '%s\\n' \"$G\" | grep -m1 -o \"menuentry '[^']*'\"); "
                 "echo GRT-PROBE-END\n")
        con.send(probe)
        con.wait_for(rb"GRT-PROBE-END\r?\n", 60)
        t = con.text

        def field(k):
            m = re.findall(rf"{k}=([^\r\n]*)", t)
            return m[-1].strip() if m else ""

        check("it calls itself", field("GRT-OS").startswith('"GRT'), field("GRT-OS"))
        check("Secure Boot is enforcing", field("GRT-SB") == "1", f"SecureBoot={field('GRT-SB') or '?'}")
        if plain:
            check("root is the second partition, unencrypted as asked", field("GRT-ROOT") == "/dev/vda2", field("GRT-ROOT"))
        else:
            check("root is on the encrypted container", "grt-root" in field("GRT-ROOT"), field("GRT-ROOT"))
        check("the live account did not come along", field("GRT-LIVEUSER") == "absent", field("GRT-LIVEUSER"))
        check("nor its passwordless sudo rule", field("GRT-LIVESUDO") == "absent", field("GRT-LIVESUDO"))
        check("nor its polkit rule", field("GRT-LIVEPOLKIT") == "absent", field("GRT-LIVEPOLKIT"))
        check("nor its autologin", field("GRT-AUTOLOGIN") == "absent", field("GRT-AUTOLOGIN"))
        check("the new account's sudo asks for a password", field("GRT-SUDO") == "asks", field("GRT-SUDO"))
        check("the host name is the one asked for", field("GRT-HOST") == HOST, field("GRT-HOST"))
        zone = field("GRT-ZONE").split()
        check("the time zone is the one asked for", zone[:2] == [ZONE, ZONE] and zone[2:3] in (["CET"], ["CEST"]),
              field("GRT-ZONE"))
        grub = field("GRT-GRUB")
        check("the boot menu is yellow on black and names the system",
              grub.startswith("1 ") and "GRT " in grub and " OS GNU/Linux" in grub, grub)
        # The first login on the installed system must not open the installer
        # again: in a virtual machine that looked like the install starting over.
        check("the first login does not reopen the installer", field("GRT-FIRSTRUN") == "quiet", field("GRT-FIRSTRUN"))
        # The login screen, photographed — while the machine is still running,
        # which the first version of this got wrong: it asked a powered-off
        # QEMU for a screenshot and reported "connection reset by peer".
        #
        # The installer takes the live session's autologin away, so an
        # installed system stops at the greeter, and the greeter is where this
        # system's logo is drawn — lightdm-gtk-greeter has no logo setting at
        # all, so it is drawn into the background. A file that exists proves
        # nothing about what is on the screen; this is the screen.
        login_png = out / f"installed-login-{name}.png"
        try:
            screendump(str(work / "qmp.sock"), login_png)
            yellow = brand_pixels(login_png)
            check("the login screen is drawn, with the system's logo on it",
                  yellow > 2000, f"{yellow} pixels of the brand yellow; {login_png}")
        except Exception as e:
            print(f"   screendump failed: {e}")

        con.send("sudo -S poweroff\n")
        con.wait_for(rb"(?i)password", 20)
        con.send(PASSWORD + "\n")
    try:
        p2.wait(timeout=90)
    except subprocess.TimeoutExpired:
        p2.kill()
    (out / f"installed-boot-{name}.log").write_text(con.text)
    print(f"   install log: {out / f'install-{name}.log'}")
    print(f"   boot log:    {out / f'installed-boot-{name}.log'}")
    print("INSTALL: " + ("PASS" if ok else "FAIL"))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
