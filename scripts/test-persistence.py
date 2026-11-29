#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Proves encrypted persistence across reboots, or shows that it does not.

Three boots of the same image against the same virtual USB stick:

  1. create the LUKS volume
  2. boot with persistence, write a marker in the home and one in /etc
  3. boot with persistence again and check the home marker survived and the
     /etc one did not

The third boot is the whole point. Persistence that keeps the home is the
feature; persistence that also keeps /etc would mean the hardening is no longer
rebuilt from the ISO every time, which the design refuses.

The passphrase is typed over a bidirectional serial console, because that is
what a person does and there is no reason for the test to take an easier path
than the user.

    ./scripts/test-persistence.py [--via-installer [--installer PATH]] <iso>

--via-installer is the way the installer's persistence page does it: the stick
holds the image and free space and nothing else, and boot 1 runs
`grt-software --persistence`, which finds the stick, adds the partition and
makes the volume. Without it, the test adds the partition from outside and
calls persistence-setup, the way a person did with cfdisk before the page
existed. --installer replaces the image's installer for the run.
"""

import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

PASSPHRASE = "correct-horse-battery-staple"
# Above the installer's 1 GiB minimum, so both ways can use the same stick.
DISK_MB = 1200


def sh(cmd, **kw):
    return subprocess.run(cmd, shell=isinstance(cmd, str), check=True, **kw)


def extract_boot_files(iso: Path, out: Path) -> str:
    """kernel, initrd and the real command line, taken out of the ISO."""
    engine = "podman" if subprocess.run(["which", "podman"], capture_output=True).returncode == 0 else "docker"
    sh([engine, "run", "--rm",
        "-v", f"{iso}:/iso:ro,Z", "-v", f"{out}:/o:Z",
        "grt-os-build:trixie", "sh", "-c",
        "xorriso -osirrox on -indev /iso "
        "-extract /live/vmlinuz /o/vmlinuz "
        "-extract /live/initrd.img /o/initrd.img "
        "-extract /boot/grub/grub.cfg /o/grub.cfg 2>/dev/null; chmod 0644 /o/*"],
       capture_output=True)
    cfg = (out / "grub.cfg").read_text(errors="replace")
    m = re.search(r"(boot=live[^\n]*)", cfg)
    if not m:
        raise SystemExit("could not read a command line out of the ISO")
    # findiso is a GRUB variable; booting the kernel directly leaves it
    # unexpanded and live-boot then looks for a path that is a literal string.
    return re.sub(r"findiso=\S*", "", m.group(1)).strip()


class Serial:
    """Reads the guest's console and can answer it."""

    def __init__(self, path):
        self.path = path
        self.buf = ""
        self.lock = threading.Lock()
        self.sock = None
        self.stop = False

    def connect(self, timeout=60):
        end = time.time() + timeout
        while time.time() < end:
            try:
                s = socket.socket(socket.AF_UNIX)
                s.connect(self.path)
                s.settimeout(0.5)
                self.sock = s
                threading.Thread(target=self._pump, daemon=True).start()
                return
            except OSError:
                time.sleep(0.2)
        raise SystemExit("the guest never opened its serial console")

    def _pump(self):
        while not self.stop:
            try:
                data = self.sock.recv(4096)
                if not data:
                    return
                with self.lock:
                    self.buf += data.decode("utf-8", "replace")
            except socket.timeout:
                continue
            except OSError:
                return

    def text(self):
        with self.lock:
            return self.buf

    def wait_for(self, pattern, timeout):
        end = time.time() + timeout
        rx = re.compile(pattern)
        while time.time() < end:
            if rx.search(self.text()):
                return True
            time.sleep(0.3)
        return False

    def send(self, text):
        self.sock.sendall(text.encode())


def boot(work: Path, disk: Path, append: str, label: str,
         timeout=420, answer_passphrase=False, payload: Path = None):
    sock = f"/tmp/grt-ser-{os.getpid()}-{label}"
    if os.path.exists(sock):
        os.unlink(sock)

    qemu = [
        "qemu-system-x86_64", "-machine", "q35", "-m", "2048", "-smp", "2",
        "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
        "-append", append,
        # No CD. The stick carries the image and the persistence partition, as
        # it does on a real machine.
        # A USB stick, not a virtio disk. The design requires
        # persistence-media=removable-usb so that a persistence volume on an
        # internal disk cannot be picked up, and the first version of this test
        # attached virtio — live-boot correctly ignored it, never asked for the
        # passphrase, and the run produced three green checks on a feature that
        # had not happened. The test now presents what the product requires.
        "-device", "qemu-xhci,id=xhci",
        "-drive", f"file={disk},format=raw,if=none,id=stick",
        "-device", "usb-storage,bus=xhci.0,drive=stick,removable=on",
        *(["-drive", f"file={payload},format=raw,if=virtio,readonly=on"] if payload else []),
        "-display", "none",
        "-serial", f"unix:{sock},server,nowait",
        "-no-reboot",
    ]
    proc = subprocess.Popen(qemu, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ser = Serial(sock)
    try:
        ser.connect()
        if answer_passphrase:
            # live-boot asks once per volume. The prompt wording varies with the
            # cryptsetup version, so match on the part that does not.
            # live-boot asks "Please unlock disk /dev/sda1:". The first version
            # looked for "passphrase" or "password" and matched neither.
            if ser.wait_for(r"(?i)(unlock disk|passphrase|password)[^\n]*:", timeout=240):
                time.sleep(1)
                ser.send(PASSPHRASE + "\n")
            else:
                print(f"   [{label}] no passphrase prompt appeared")
        ok = ser.wait_for(r"GRT-TEST-DONE", timeout=timeout)
        # Give the guest a moment to finish writing before it powers off.
        time.sleep(3)
        return ok, ser.text()
    finally:
        ser.stop = True
        proc.terminate()
        try:
            proc.wait(timeout=20)
        except subprocess.TimeoutExpired:
            proc.kill()
        if os.path.exists(sock):
            os.unlink(sock)


def run_cmd(script: str) -> str:
    """A systemd.run value that runs `script` with its output on the console."""
    inner = script.replace('"', '\\"')
    return (f'systemd.run="/bin/sh -c \'{inner}\'" '
            "systemd.run_success_action=poweroff "
            "systemd.run_failure_action=poweroff")


def main():
    args = sys.argv[1:]
    via_installer = "--via-installer" in args
    if via_installer:
        args.remove("--via-installer")
    injected = None
    if "--installer" in args:
        i = args.index("--installer")
        injected = Path(args[i + 1]).resolve()
        del args[i:i + 2]
    if len(args) != 1:
        raise SystemExit("usage: test-persistence.py [--via-installer [--installer PATH]] <iso>")
    iso = Path(args[0]).resolve()
    if not iso.is_file():
        raise SystemExit(f"no such ISO: {iso}")

    root = Path(__file__).resolve().parent.parent
    out = root / "out" / "test"
    out.mkdir(parents=True, exist_ok=True)
    # On disk under out/, and removed at the end, as test-install does. It was
    # a directory in /tmp, a tmpfs, kept after every run: four runs filled a
    # 7.5 GB /tmp with 1.7 GB sticks and stopped the fifth with "disk quota
    # exceeded".
    (out / "work").mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="grt-persist-", dir=out / "work"))
    import atexit
    atexit.register(shutil.rmtree, work, True)

    print(f"work: {work}")
    append_base = extract_boot_files(iso, work)
    print(f"   command line from the ISO: {append_base[:90]}...")

    # A USB stick made the way a person makes one: the ISO written to it, then a
    # second partition added after it for persistence.
    #
    # The first version of this test put the ISO on a virtual CD and persistence
    # on a separate disk. live-boot then took the stick for the live medium,
    # found no squashfs on it and died in the initramfs with "overlay needs at
    # least one lower filesystem". That was the test being unlike reality, not
    # the product being broken — on a real stick both live on one device.
    disk = work / "stick.img"
    iso_bytes = iso.stat().st_size
    start = ((iso_bytes + 2048 * 512 - 1) // (2048 * 512)) * 2048  # aligned, in sectors
    # Every path here is quoted: this project lives in a directory whose name
    # contains a space, and an unquoted one made dd read "Snek-Chik" as an
    # operand.
    q_disk, q_iso = shlex.quote(str(disk)), shlex.quote(str(iso))
    sh(f"truncate -s {start * 512 + DISK_MB * 1024 * 1024} {q_disk}")
    sh(f"dd if={q_iso} of={q_disk} bs=4M conv=notrunc status=none")
    if via_installer:
        print(f"   stick: the image and {DISK_MB} MiB free after it; the installer adds the partition")
    else:
        sh(f"printf '{start},,L\\n' | sfdisk -q --append {q_disk}", capture_output=True)

    def find_part():
        # Which partition number did that become? A hybrid Debian ISO already has
        # two of its own — the ISO9660 filesystem and a small EFI system partition —
        # so the new one is the third. Hardcoding 2 pointed persistence-setup at the
        # ESP, and only cryptsetup refusing a 3 MiB device stopped it from
        # reformatting the thing that boots the stick. Read it back instead.
        listing = subprocess.run(["sfdisk", "-l", "-o", "Device,Start", str(disk)],
                                 capture_output=True, text=True).stdout
        part_no = None
        for line in listing.splitlines():
            # From the right: the device is the image's path, and the repository's
            # path has a space in it.
            fields = line.rsplit(None, 1)
            if len(fields) == 2 and fields[1].isdigit() and int(fields[1]) == start:
                m = re.search(r"(\d+)$", fields[0])
                if m:
                    part_no = int(m.group(1))
        if part_no is None:
            raise SystemExit(f"could not find the partition starting at sector {start}:\n{listing}")
        part = f"/dev/sda{part_no}"
        print(f"   stick: ISO + a {DISK_MB} MiB partition at sector {start} -> {part}")
        return part, part_no

    if not via_installer:
        part, part_no = find_part()

    console = "console=ttyS0,115200"
    persist = ("persistence persistence-encryption=luks "
               "persistence-media=removable-usb persistence-label=grt-persistence")

    results = []

    # ---- boot 1: create the volume -----------------------------------------
    print("\n== boot 1: create the encrypted volume ==")
    payload = None
    if via_installer:
        # The installer's own way: --persistence finds the stick it booted
        # from and the free space, as the window's page does.
        if injected:
            pdir = work / "payload"
            pdir.mkdir()
            shutil.copy(injected, pdir / "installer")
            os.chmod(pdir / "installer", 0o755)
            payload = work / "payload.tar"
            sh(["tar", "-C", str(pdir), "-cf", str(payload), "installer"])
            print(f"   injecting the installer from {injected}")
        setup = (f"printf %s {PASSPHRASE} > /run/pp; I=/usr/bin/grt-software; "
                 "if [ -b /dev/vda ]; then mkdir -p /tmp/p && tar -C /tmp/p -xf /dev/vda installer && I=/tmp/p/installer; fi; "
                 "$I --persistence --passphrase-file /run/pp --execute > /dev/ttyS0 2>&1; "
                 "echo GRT-TEST-DONE rc=$? > /dev/ttyS0")
    else:
        setup = (f"printf %s {PASSPHRASE} > /run/pp; "
                 "/usr/libexec/grt/persistence-setup --batch --yes "
                 f"--passphrase-file /run/pp {part} > /dev/ttyS0 2>&1; "
                 "echo GRT-TEST-DONE rc=$? > /dev/ttyS0")
    ok, text = boot(work, disk, f"{append_base} {console} {run_cmd(setup)}", "setup", payload=payload)
    (out / "persistence-boot1.log").write_text(text)
    created = "rc=0" in text
    print("   volume created" if created else "   FAILED to create the volume")
    results.append(("create the LUKS volume", created))
    if not created:
        print(text[-1500:])
        raise SystemExit(1)
    if via_installer:
        # Read back what the installer did to the stick, from outside it.
        part, part_no = find_part()
        print(f"   the installer added {part} at sector {start}, the first free mebibyte after the image")
        results.append(("the installer put the partition right after the image", True))

    # ---- boot 2: write markers ---------------------------------------------
    print("\n== boot 2: boot with persistence and write markers ==")
    # Reports whether persistence is actually mounted before writing anything.
    # Without this the run can pass while the feature never happened: nothing
    # persists, so "system files do not persist" is true for the wrong reason.
    mark = ("if mount | grep -q /run/live/persistence; then "
            "echo PERSIST=mounted > /dev/ttyS0; else "
            "echo PERSIST=absent > /dev/ttyS0; fi; "
            # /home, not /home/grt: the account does not exist yet at this
            # point in the boot — live-config creates it later — and the first
            # version of this wrote into a directory that was not there. /home
            # is what the volume persists anyway.
            "echo persisted > /home/grt-home-marker 2>/dev/ttyS0; "
            "echo ephemeral > /etc/grt-etc-marker 2>/dev/ttyS0; "
            # A resolver chosen through the installer, as a person would: the
            # files it writes are in /etc and go at the reboot; the choice is
            # recorded in /home/.grt and must come back.
            "systemctl start NetworkManager systemd-resolved nftables >/dev/null 2>&1; "
            "/usr/bin/grt-software --dns quad9 --execute > /dev/ttyS0 2>&1; "
            "echo GRT-NET-RECORD $(stat -c %u:%a /home/.grt/network 2>/dev/null || echo missing) "
            "$(sed -n s/^dns=//p /home/.grt/network 2>/dev/null) > /dev/ttyS0; "
            # A signature file where freshclam leaves them; the unit that
            # keeps them saves at shutdown, which is the next thing to happen.
            "mkdir -p /var/lib/clamav && echo grt-test > /var/lib/clamav/grt-test.cvd; "
            "systemctl start grt-clamav-signatures.service; "
            "echo GRT-TEST-DONE > /dev/ttyS0")
    ok, text = boot(work, disk,
                    f"{append_base} {persist} {console} {run_cmd(mark)}",
                    "write", answer_passphrase=True)
    (out / "persistence-boot2.log").write_text(text)
    mounted = "PERSIST=mounted" in text
    print("   persistence mounted" if mounted else "   persistence NOT mounted — the rest proves nothing")
    results.append(("persistence is actually mounted", mounted))
    results.append(("boot with persistence and write", ok))
    if not mounted:
        print()
        print("Stopping: with no persistence volume mounted, every later check")
        print("passes for the wrong reason. Last lines of the boot log:")
        print("\n".join(text.strip().splitlines()[-15:]))
        return 1

    # ---- boot 3: the proof --------------------------------------------------
    print("\n== boot 3: check what survived ==")
    check = ("if [ -f /home/grt-home-marker ]; then echo HOME=kept > /dev/ttyS0; "
             "else echo HOME=lost > /dev/ttyS0; fi; "
             "if [ -f /etc/grt-etc-marker ]; then echo ETC=kept > /dev/ttyS0; "
             "else echo ETC=gone > /dev/ttyS0; fi; "
             # The resolver file is gone with the rest of /etc; a normal boot
             # starts grt-restore-network, which writes it again.
             "echo GRT-DNS-FILE-AT-START $(test -f /etc/systemd/resolved.conf.d/50-grt-dns.conf && echo present || echo absent) > /dev/ttyS0; "
             "echo GRT-CVD-KEPT $(test -f /home/.grt/clamav/grt-test.cvd && echo yes || echo no) > /dev/ttyS0; "
             "mkdir -p /var/lib/clamav; "
             "systemctl start multi-user.target >/dev/null 2>&1; "
             "echo GRT-CVD-BACK $(test -f /var/lib/clamav/grt-test.cvd && echo yes || echo no) > /dev/ttyS0; "
             "echo GRT-RESTORE-NET $(systemctl is-active grt-restore-network.service) > /dev/ttyS0; "
             "echo GRT-DNS-RESTORED $(sed -n s/^DNS=//p /etc/systemd/resolved.conf.d/50-grt-dns.conf 2>/dev/null) > /dev/ttyS0; "
             "echo GRT-TEST-DONE > /dev/ttyS0")
    ok, text = boot(work, disk,
                    f"{append_base} {persist} {console} {run_cmd(check)}",
                    "check", answer_passphrase=True)
    (out / "persistence-boot3.log").write_text(text)

    home_kept = "HOME=kept" in text
    etc_gone = "ETC=gone" in text
    results.append(("the home survives a reboot", home_kept))
    results.append(("system files do not persist", etc_gone))
    rec = re.search(r"GRT-NET-RECORD (\S+) (\S*)", (out / "persistence-boot2.log").read_text(errors="replace"))
    results.append((f"the network choice was recorded, root's alone: {rec.group(1) + ' ' + rec.group(2) if rec else 'no line'}",
                    bool(rec and rec.group(1) == "0:600" and rec.group(2) == "quad9")))
    kept = re.search(r"GRT-CVD-KEPT (\S+)", text)
    back = re.search(r"GRT-CVD-BACK (\S+)", text)
    results.append(("ClamAV's signatures were kept at shutdown", bool(kept and kept.group(1) == "yes")))
    results.append(("and put back at the next boot", bool(back and back.group(1) == "yes")))
    at_start = re.search(r"GRT-DNS-FILE-AT-START (\S+)", text)
    restored = re.search(r"GRT-DNS-RESTORED (\S*)", text)
    service = re.search(r"GRT-RESTORE-NET (\S+)", text)
    results.append(("the resolver's file did not survive in /etc", bool(at_start and at_start.group(1) == "absent")))
    results.append((f"and a normal boot wrote it again from the record: {service.group(1) if service else '?'}, "
                    f"DNS={restored.group(1) if restored else '?'}",
                    bool(restored and restored.group(1).startswith("9.9.9.9#dns.quad9.net"))))

    print()
    failed = 0
    for name, good in results:
        print(f"  {'ok  ' if good else 'FAIL'}  {name}")
        failed += 0 if good else 1

    print(f"\nlogs in {out}/persistence-boot*.log")
    if failed:
        print(f"{failed} check(s) failed")
        return 1
    print("encrypted persistence works, and keeps only what it should")
    return 0


if __name__ == "__main__":
    sys.exit(main())
