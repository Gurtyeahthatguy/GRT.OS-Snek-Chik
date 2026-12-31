#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Does everything the installer offers install, run, and do what it says?

One boot of a built image, with the network QEMU gives it — real, through the
host — and a capture of every frame the guest sends, taken on the host side of
the virtual network card where the guest cannot influence it. Then, in order:

  programs   every program this system offers, installed from the pool on the
             medium through `grt-software --install` before any resolver is
             set, so no download could have helped. Then each one is started:
             the browsers render a page headless, the windows stay up, ClamAV's
             freshclam fetches its signatures through the firewall and
             clamscan finds the EICAR test file, and Tor Browser's own tor
             bootstraps to 100% through the firewall's HTTPS exception alone.

  dns        only systemd-resolved may send DNS: a query an ordinary program
             sends itself is refused and logged. Then `--dns quad9`, and from
             the moment it took effect the capture must hold DNS over TLS to
             Quad9 and not one packet to port 53. A resolver whose certificate
             does not carry the name it was given must resolve nothing.

  vpn        a WireGuard server in a network namespace inside the guest, a
             provider file written for it, imported with `--vpn-import`. Through
             the tunnel a service answers; with the tunnel taken down, the same
             service outside the tunnel must not — that is the kill switch,
             measured, and on Snek the run with it switched off shows the same
             probe getting through, so the refusal is the kill switch's and
             not something else's.

    ./scripts/test-catalog.py out/grt-chik-os-*.iso
"""

import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

TIMEOUT = 3000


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


def offered(manifest: Path, profile: str) -> list:
    """The ids the software page offers this system, read the way the pool
    hook reads them: entry by entry, fields four spaces in."""
    ids, cur, cat = [], None, None

    def flush():
        if cur and cur.get("state") == "available" and cat not in ("vpn", "gaming") \
                and cur.get("profile") in (None, profile):
            ids.append(cur["id"])

    for line in manifest.read_text().splitlines():
        if line.lstrip().startswith("#"):
            continue
        m = re.match(r"^([a-z_]+):\s*$", line)
        if m:
            flush()
            cur, cat = None, m.group(1)
            continue
        m = re.match(r"^  - id:\s*(\S+)", line)
        if m:
            flush()
            cur = {"id": m.group(1)}
            continue
        m = re.match(r"^    (state|profile):\s*(\S+)", line)
        if m and cur is not None:
            cur[m.group(1)] = m.group(2)
    flush()
    return ids


# The guest. bash, for /dev/tcp and /dev/udp: they are the probes, because
# they are a plain connect() from an ordinary process and nothing more.
GUEST = r"""#!/bin/bash
S=/dev/ttyS0
say() { echo "$*" >$S; }
P=$(cat /etc/grt-os/profile)
# systemd.run boots into its own target, not multi-user.target, so nothing a
# normal boot starts has been started — NetworkManager included. The first run
# of this test measured an unplugged machine for its first ten minutes, until
# an nmcli call activated NetworkManager over D-Bus; the tests before this one
# needed no network and never noticed. Start the whole of it, as a real boot
# does: on Chik that includes closing module loading, which the VPN has to
# live with.
#
# veth is the test's own: the VPN server below lives in a network namespace at
# the end of a veth pair, and on Chik nothing can load a module once
# multi-user.target has closed module loading.
modprobe veth
systemctl start multi-user.target >/dev/null 2>&1
systemctl start display-manager.service >/dev/null 2>&1
for i in $(seq 1 40); do id grt >/dev/null 2>&1 && break; sleep 3; done
for i in $(seq 1 100); do [ -S /tmp/.X11-unix/X0 ] && break; sleep 3; done
XA=""
for i in $(seq 1 40); do for c in /var/run/lightdm/grt/xauthority /home/grt/.Xauthority; do [ -s $c ] && XA=$c && break 2; done; sleep 3; done
[ -n "$XA" ] || { XA=/home/grt/.Xauthority; cp /var/run/lightdm/root/:0 $XA; chown grt:grt $XA; }
B=/run/user/$(id -u grt)/bus
for i in $(seq 1 20); do [ -S $B ] && break; sleep 3; done
as_grt() { su grt -c "cd; DISPLAY=:0 XAUTHORITY=$XA DBUS_SESSION_BUS_ADDRESS=unix:path=$B $1"; }

# ---------------- the installer, opened the way a person meets it -------------
# Not the binary as root, and not su from outside the session either: the
# session lightdm logged grt into, running its own autostart. That starts the
# polkit agent and the first-run, which opens the installer through the same
# launcher the menu entry uses. polkit decides from the session the request
# comes from — live-config's rule grants the live user root without a prompt
# only in a local, active session — so a request from anywhere else measures
# a different system. The first beta's menu entry named pkexec, which was not
# installed, and every test until this one ran /usr/bin/grt-software as root,
# which worked and proved nothing about the one path anybody uses.
say "GRT-PKEXEC $(command -v pkexec || echo MISSING)"
say "GRT-AGENT $(grep -m1 '^Exec=' /etc/xdg/autostart/grt-polkit-agent.desktop 2>/dev/null | cut -d= -f2- || echo MISSING)"
say "GRT-LIVE-RULE $(grep -c 'polkit.Result.YES' /usr/share/polkit-1/rules.d/sudo_on_live.rules 2>/dev/null)"
# Up to three minutes. With the session bus a systemd user service, the first
# session of this boot starts the user's services before the desktop's, and on
# a loaded host the window came after the 90 seconds this used to allow — once
# in two runs of the Full Beta, on an image whose window opened every time it
# was booted by hand.
for i in $(seq 1 90); do pgrep -f 'grt-software --gui' >/dev/null && break; sleep 2; done
GP=$(pgrep -f 'grt-software --gui' | head -1)
if [ -n "$GP" ]; then
  say "GRT-FIRSTRUN-UP yes user=$(ps -o user= -p $GP | tr -d ' ') session=$(cat /proc/$GP/sessionid 2>/dev/null)"
  sleep 8
  say GRT-SHOT-INSTALLER
  sleep 6
else
  say "GRT-FIRSTRUN-UP no"
fi
say "GRT-AGENT-UP $(pgrep -u grt -x lxpolkit >/dev/null && echo yes || echo no)"
say "GRT-SESSION-LOG $(grep -aiE 'pkexec|polkit|launch-installer|grt-software' /home/grt/.xsession-errors 2>/dev/null | tail -3 | tr '\n' '|' | head -c 300)"
pkill -f 'grt-software --gui'

# The network, before anything that measures it. It came up well after the
# desktop the first time this ran — eighty seconds was not enough — and every
# DNS check before it then measured an unplugged cable.
for i in $(seq 1 150); do ip route | grep -q '^default' && break; sleep 2; done
sleep 5
say "GRT-NET $(ip -o -4 addr show scope global | awk '{print $2, $4}' | tr '\n' ' ')"
say "GRT-RESOLVED $(systemctl is-active systemd-resolved) $(readlink /etc/resolv.conf)"
# A marker in the capture: one SYN to an address nothing else talks to, on the
# one port both firewalls let out. The host side reads the DNS measurements
# between markers.
mark() { timeout 5 bash -c "exec 3<>/dev/tcp/192.0.2.$1/443" 2>/dev/null; true; }

# ---------------- dns, before anything is chosen ----------------------------
mark 1
dns_refused() { nft list counter inet grt dns-refused | awk '/packets/ {print $2}'; }
# How long the lookup takes, and what the firewall refused meanwhile. On Chik
# resolved must not even try: no server is known to it, so the lookup fails at
# once and nothing is refused. Beta 5 took 40 seconds and 43 refusals,
# because NetworkManager still handed resolved the network's resolver.
r0=$(dns_refused); t0=$(date +%s%N)
getent hosts deb.debian.org >/dev/null && say "GRT-DNS-BEFORE resolves" || say "GRT-DNS-BEFORE nothing"
say "GRT-DNS-BEFORE-MS $(( ($(date +%s%N) - t0) / 1000000 ))"
sleep 1
say "GRT-DNS-BEFORE-REFUSED $(( $(dns_refused) - r0 ))"
# One query from the live user, counted. Not by the log: it is rate limited
# (10 a minute, burst 5), and on Chik systemd-resolved's own refused retries to
# the network's resolver, dozens per lookup, spend it, which is why it was once
# silent here. Not by the system's dns-refused counter either, which counts
# resolved's packets too. A counter of the test's own, on the user's packets
# only, after every rule that decides; it changes no verdict.
# Added again after every reload: choosing a resolver runs nft -f, which
# flushes the ruleset and this rule with it.
user_counter() { nft add rule inet grt output meta skuid grt meta l4proto { tcp, udp } th dport { 53, 853 } counter comment \"grt-test-user-dns\"; }
user_counter
user_dns() { nft list chain inet grt output | awk '/grt-test-user-dns/ { for (i = 1; i <= NF; i++) if ($i == "packets") print $(i + 1) }'; }
dmesg -C
u0=$(user_dns); c0=$(dns_refused)
as_grt 'bash -c "exec 3<>/dev/udp/10.0.2.3/53; printf GRT >&3"' 2>/dev/null
sleep 2
say "GRT-ROGUE-53 $(( $(user_dns) - u0 ))"
say "GRT-ROGUE-53-SYSTEM $(( $(dns_refused) - c0 ))"
say "GRT-ROGUE-53-LOGGED $(dmesg | grep -c 'grt-egress-denied.*DPT=53 ')"

# ---------------- programs, offline -----------------------------------------
IDS="@IDS@"
say "GRT-OFFERED $IDS"
# As sudo would run it, so the selection lands in the live user's home.
SUDO_UID=$(id -u grt) grt-software --install "$(echo $IDS | tr ' ' ',')" --execute >/tmp/install.log 2>&1
say "GRT-INSTALL-RC=$?"
grep -E '^(ok|FAILED|note) ' /tmp/install.log | sed 's/^/GRT-INSTALL /' >$S
grep -A6 '^FAILED' /tmp/install.log | sed 's/^/GRT-INSTALL-ERR /' | head -20 >$S
for id in $IDS; do say "GRT-RECORDED $id $(grep -c "^  - $id\$" /etc/grt-os/install.yaml)"; done
say "GRT-LIST $(tr '\n' ' ' </home/grt/.config/grt/software.list 2>/dev/null) owner=$(stat -c %U /home/grt/.config/grt/software.list 2>/dev/null)"
# Still offline, and on Chik with no resolver yet: whatever the programs
# brought must not have failed. ClamAV's one-shot updater did, on both, and
# left the system "degraded" until the Full Beta's third pass.
sleep 20
say "GRT-FAILED-UNITS $(systemctl --failed --no-legend --plain 2>/dev/null | awk '{print $1}' | tr '\n' ' ')."

# An address GRT Sentry blocks stays blocked when the firewall is loaded again,
# by the installer's DNS step below and by a reload. 192.0.2.0/24 is nobody's.
blocked() { for i in 1 2 3 4 5; do nft list table inet grtsentry 2>/dev/null | grep -q 192.0.2.66 && { echo yes; return; }; sleep 1; done; echo no; }
grt-sentry --firewall +192.0.2.66 >/tmp/block.log 2>&1
say "GRT-BLOCK-SET $(blocked) $(tail -1 /tmp/block.log)"

# ---------------- dns: the switch -------------------------------------------
grt-software --dns quad9 --execute >/tmp/dns.log 2>&1
say "GRT-DNS-SET-RC=$?"
say "GRT-BLOCK-DNS $(blocked)"
systemctl reload nftables; sleep 1
say "GRT-BLOCK-RELOAD $(blocked)"
sleep 2
mark 2
ok=0; for n in deb.debian.org www.torproject.org mullvad.net database.clamav.net; do getent hosts $n >/dev/null && ok=$((ok+1)); done
say "GRT-DNS-AFTER $ok/4"
say "GRT-DNS-PROTO $(resolvectl status | grep -m1 'Protocols' | tr -s ' ')"
say "GRT-DNS-SERVER $(resolvectl status | grep -m1 'Current DNS Server' | tr -s ' ')"
dmesg -C
user_counter
u0=$(user_dns)
as_grt 'bash -c "exec 3<>/dev/tcp/9.9.9.9/853" 2>/dev/null' ; sleep 1
say "GRT-ROGUE-853 $(( $(user_dns) - u0 ))"
say "GRT-ROGUE-853-LOGGED $(dmesg | grep -c 'grt-egress-denied.*DPT=853 ')"
say "GRT-ANSWER-DNS $(sed -n '/^dns:/,/^$/p' /etc/grt-os/install.yaml | tr -s ' ' | tr '\n' ' ')"
grt-software --dns custom --dns-servers "9.9.9.9#wrong.example.org" --execute >/dev/null 2>&1
resolvectl flush-caches
getent hosts www.wikipedia.org >/dev/null && say "GRT-DNS-WRONGNAME resolved" || say "GRT-DNS-WRONGNAME refused"
grt-software --dns quad9 --execute >/dev/null 2>&1
resolvectl flush-caches
sleep 1
getent hosts www.wikipedia.org >/dev/null && say "GRT-DNS-RESTORED yes" || say "GRT-DNS-RESTORED no"
mark 3

# ---------------- the programs, running -------------------------------------
as_grt "timeout 120 firefox-esr --headless --screenshot /tmp/ff.png about:blank" >/tmp/ff.err 2>&1
[ -s /home/grt/ff.png ] || [ -s /tmp/ff.png ] && say "GRT-RUN firefox-esr rendered" || say "GRT-RUN firefox-esr FAILED $(tail -1 /tmp/ff.err)"
as_grt "timeout 180 grt-mullvad-browser --headless --screenshot /tmp/mb.png about:blank" >/tmp/mb.err 2>&1
[ -s /tmp/mb.png ] && say "GRT-RUN grt-mullvad-browser rendered" || say "GRT-RUN grt-mullvad-browser FAILED $(grep -v '^$' /tmp/mb.err | tail -2 | tr '\n' ' ')"
# Tor Browser: the launcher unpacks on first use; --help unpacks and exits.
as_grt "grt-tor-browser --help" >/dev/null 2>&1
TB=/home/grt/.local/share/grt/tor-browser/tor-browser/Browser
say "GRT-TOR-UNPACKED $([ -x $TB/firefox ] && echo yes || echo no) owner=$(stat -c %U $TB 2>/dev/null)"
say "GRT-TOR-TORRC $(grep ReachableAddresses $TB/TorBrowser/Data/Tor/torrc)"
dmesg -C
as_grt "cd $TB && LD_LIBRARY_PATH=./TorBrowser/Tor timeout 300 ./TorBrowser/Tor/tor --defaults-torrc TorBrowser/Data/Tor/torrc-defaults -f TorBrowser/Data/Tor/torrc DataDirectory /tmp/tordata GeoIPFile TorBrowser/Data/Tor/geoip GeoIPv6File TorBrowser/Data/Tor/geoip6 SocksPort 19050 ControlPort 0 CookieAuthentication 0" >/tmp/tor.log 2>&1 &
TP=$!
for i in $(seq 1 60); do grep -q 'Bootstrapped 100%' /tmp/tor.log && break; sleep 5; done
say "GRT-TOR-BOOTSTRAP $(grep -o 'Bootstrapped [0-9]*%[^)]*' /tmp/tor.log | tail -1)"
say "GRT-TOR-DENIED $(dmesg | grep -c grt-egress-denied) $(dmesg | grep -o 'DPT=[0-9]*' | sort | uniq -c | tr -s ' ' | tr '\n' ',')"
kill $TP 2>/dev/null; pkill -u grt -x tor 2>/dev/null
as_grt "timeout 120 grt-tor-browser --headless --screenshot /tmp/tb.png about:blank" >/tmp/tb.err 2>&1
[ -s /tmp/tb.png ] && say "GRT-RUN grt-tor-browser rendered" || say "GRT-RUN grt-tor-browser FAILED $(grep -v '^$' /tmp/tb.err | tail -2 | tr '\n' ' ')"
pkill -u grt -x tor 2>/dev/null
if command -v brave-browser >/dev/null; then
  as_grt "timeout 120 brave-browser --headless=new --no-first-run --screenshot=/tmp/brave.png about:blank" >/tmp/brave.err 2>&1
  [ -s /tmp/brave.png ] && say "GRT-RUN grt-brave rendered" || say "GRT-RUN grt-brave FAILED $(grep -v '^$' /tmp/brave.err | tail -2 | tr '\n' ' ')"
  as_grt "timeout 120 brave-browser --headless=new --no-first-run --dump-dom brave://policy/" >/tmp/brave-policy.html 2>/dev/null
  say "GRT-BRAVE-POLICY-PAGE $(grep -o 'BraveRewardsDisabled\|BraveWalletDisabled\|TorDisabled' /tmp/brave-policy.html | sort -u | tr '\n' ' ')"
  say "GRT-BRAVE-SOURCE $(ls /etc/apt/sources.list.d/ | tr '\n' ' ') trusted=$(ls /etc/apt/trusted.gpg.d/ 2>/dev/null | tr '\n' ' ')"
fi
say "GRT-DEFAULT-BROWSER $(as_grt 'xdg-mime query default x-scheme-handler/https' 2>/dev/null) alt=$(readlink -f /etc/alternatives/x-www-browser)"
if [ "$P" = snek ]; then
  say "GRT-FLATPAK-REMOTES $(flatpak remotes --system --columns=name 2>&1 | tr '\n' ' ')"
  say "GRT-FLATPAK-FLATSEAL $(timeout 120 flatpak remote-ls --system flathub --app --columns=application 2>&1 | grep -c '^com.github.tchx84.Flatseal$')"
  say "GRT-FLATPAK-STEAM $(flatpak override --system --show com.valvesoftware.Steam 2>&1 | grep -E 'filesystems|devices' | tr '\n' ' ')"
fi
for app in keepassxc clamtk metadata-cleaner; do
  command -v $app >/dev/null || { say "GRT-RUN $app MISSING"; continue; }
  as_grt "setsid $app" >/tmp/$app.err 2>&1 &
  sleep 20
  c=$(echo $app | cut -c1-15)
  pgrep -u grt -x "$c" >/dev/null && say "GRT-RUN $app up" || say "GRT-RUN $app FAILED $(grep -v '^$' /tmp/$app.err | tail -2 | tr '\n' ' ')"
  pkill -u grt -x "$c"; sleep 2
done
say "GRT-TB-DEFAULT $(grep -l 'grt-tor-browser' /usr/share/applications/mimeinfo.cache 2>/dev/null | wc -l)"

# ClamAV: freshclam is a service and was started by the install; it fetches
# the signatures through the firewall. Wait for them, then scan EICAR.
for i in $(seq 1 120); do ls /var/lib/clamav/daily.c[lv]d >/dev/null 2>&1 && ls /var/lib/clamav/main.c[lv]d >/dev/null 2>&1 && break; sleep 5; done
say "GRT-CLAM-DB $(ls /var/lib/clamav/ | tr '\n' ' ')"
fp=$(pgrep -x freshclam | head -1); say "GRT-CLAM-FRESHCLAM-LABEL $(cat /proc/$fp/attr/apparmor/current 2>/dev/null || cat /proc/$fp/attr/current 2>/dev/null)"
printf '%s' 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*' >/home/grt/eicar.com
say "GRT-CLAM-SCAN $(clamscan --no-summary /home/grt/eicar.com 2>&1 | tail -1)"
say "GRT-CLAM-CLEAN $(echo hello >/home/grt/clean.txt; clamscan --no-summary /home/grt/clean.txt 2>&1 | tail -1)"

# ---------------- vpn --------------------------------------------------------
# The server side needs wg to make its keys and its interface. The client side
# gets wireguard-tools from --vpn-import, which installs what the provider entry
# names; installed here first, it is the same package from the same pool.
apt-get install -y --no-install-recommends wireguard-tools >/dev/null 2>&1
say "GRT-VPN-WG $(command -v wg)"
ip netns add srv
ip link add vcli type veth peer name vsrv
ip link set vsrv netns srv
nmcli device set vcli managed no >/dev/null 2>&1
ip addr add 192.168.77.2/24 dev vcli; ip link set vcli up
ip -n srv addr add 192.168.77.1/24 dev vsrv; ip -n srv link set vsrv up; ip -n srv link set lo up
umask 077
wg genkey >/tmp/srv.key; wg pubkey </tmp/srv.key >/tmp/srv.pub
wg genkey >/tmp/cli.key; wg pubkey </tmp/cli.key >/tmp/cli.pub
ip -n srv link add wg0 type wireguard
ip netns exec srv wg set wg0 private-key /tmp/srv.key listen-port 51820 peer "$(cat /tmp/cli.pub)" allowed-ips 10.77.0.2/32
ip -n srv addr add 10.77.0.1/24 dev wg0; ip -n srv link set wg0 up
ip netns exec srv systemd-socket-activate -l 443 -a --inetd /bin/echo inside >/dev/null 2>&1 &
sleep 3
cat >/tmp/provider.conf <<EOF
[Interface]
PrivateKey = $(cat /tmp/cli.key)
Address = 10.77.0.2/32
DNS = 10.77.0.1

[Peer]
PublicKey = $(cat /tmp/srv.pub)
AllowedIPs = 0.0.0.0/0
Endpoint = 192.168.77.1:51820
EOF
# "connected" if the TCP connection was made at all, then whatever the server
# said. A connection that was made and then went quiet is still a connection:
# for a kill switch, connecting is the leak.
probe() { timeout 8 bash -c "exec 3<>/dev/tcp/$1/443 && printf connected: && timeout 3 head -c 6 <&3" 2>/dev/null; echo; }
say "GRT-VPN-BASELINE $(probe 192.168.77.1)"
KS=--kill-switch; [ "$P" = snek ] && [ "@SNEK_KS@" = off ] && KS=--no-kill-switch
grt-software --vpn-import /tmp/provider.conf --vpn-provider wireguard $KS --execute >/tmp/vpn.log 2>&1
say "GRT-VPN-IMPORT-RC=$?"
grep -E '^(ok|FAILED) ' /tmp/vpn.log | sed 's/^/GRT-VPN-STEP /' >$S
for i in $(seq 1 20); do ip link show grt-vpn >/dev/null 2>&1 && break; sleep 1; done
say "GRT-VPN-IFACE $(ip -br link show grt-vpn 2>/dev/null | tr -s ' ')"
say "GRT-VPN-TUNNEL $(probe 10.77.0.1)"
say "GRT-VPN-HANDSHAKE $(wg show grt-vpn latest-handshakes 2>/dev/null | awk '{print ($2>0)?"yes":"no"}')"
say "GRT-VPN-TABLES $(nft list tables | tr '\n' ' ')"
nmcli connection down grt-vpn >/dev/null 2>&1; sleep 2
dmesg -C
say "GRT-VPN-DOWN-OUTSIDE $(probe 192.168.77.1)"
say "GRT-VPN-DOWN-INTERNET $(probe 9.9.9.9)"
say "GRT-VPN-DOWN-LOG $(dmesg | grep -c grt-killswitch)"
nmcli connection up grt-vpn >/dev/null 2>&1; sleep 3
say "GRT-VPN-UP-AGAIN $(probe 10.77.0.1)"
K=$(cat /tmp/cli.key)
say "GRT-VPN-KEY-LEAKS $(grep -rlF "$K" /etc/grt-os /etc/nftables.d /etc/nftables.conf /run/grt 2>/dev/null | wc -l)"
say "GRT-VPN-KEYFILE $(stat -c '%a %U' /etc/NetworkManager/system-connections/grt-vpn.nmconnection 2>/dev/null)"
say "GRT-VPN-STAGING $(ls /run/grt/ 2>/dev/null | wc -l)"
say "GRT-ANSWER-VPN $(sed -n '/^vpn:/,/^$/p' /etc/grt-os/install.yaml | tr -s ' ' | tr '\n' ' ')"
/usr/libexec/grt/selftest >/tmp/selftest.log 2>&1
grep -E -A1 'FAIL' /tmp/selftest.log | sed 's/^/GRT-SELFTEST /' >$S
grep -E 'DNS|resolv|LLMNR|WireGuard|fallback|loopback' /tmp/selftest.log | sed 's/^/GRT-SELFTEST /' >$S
say "GRT-SELFTEST-SUM $(tail -3 /tmp/selftest.log | tr '\n' ' ')"
say GRT-DONE
"""


def screendump(qmp_path: str, png: Path):
    import json
    import socket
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


def read_pcap(path: Path):
    """(time, family, proto, src, dst, sport, dport, tcp_flags) per frame."""
    data = path.read_bytes() if path.exists() else b""
    out = []
    if len(data) < 24:
        return out
    off = 24
    while off + 16 <= len(data):
        ts, tus, incl, _ = struct.unpack("<IIII", data[off:off + 16])
        frame = data[off + 16: off + 16 + incl]
        off += 16 + incl
        if len(frame) < 14:
            continue
        etype = struct.unpack("!H", frame[12:14])[0]
        p = frame[14:]
        if etype == 0x0800 and len(p) >= 20:
            ihl = (p[0] & 15) * 4
            proto, src, dst, l4 = p[9], ".".join(map(str, p[12:16])), ".".join(map(str, p[16:20])), p[ihl:]
            fam = 4
        elif etype == 0x86DD and len(p) >= 40:
            proto, src, dst, l4 = p[6], p[8:24].hex(), p[24:40].hex(), p[40:]
            fam = 6
        else:
            continue
        if proto in (6, 17) and len(l4) >= 4:
            sport, dport = struct.unpack("!HH", l4[:4])
            flags = l4[13] if proto == 6 and len(l4) > 13 else 0
            out.append((ts + tus / 1e6, fam, proto, src, dst, sport, dport, flags))
    return out


def main():
    args = sys.argv[1:]
    snek_ks = "on"
    if "--snek-kill-switch-off" in args:
        args.remove("--snek-kill-switch-off")
        snek_ks = "off"
    if not args:
        raise SystemExit("usage: test-catalog.py [--snek-kill-switch-off] <iso>")
    iso = Path(args[0]).resolve()
    root = Path(__file__).resolve().parent.parent
    out = root / "out" / "test"
    out.mkdir(parents=True, exist_ok=True)
    (out / "work").mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="grt-catalog-", dir=out / "work"))
    import atexit
    atexit.register(shutil.rmtree, work, True)
    name = iso.stem

    append = extract(iso, work)
    # From the file name build.sh gives it. /etc/grt-os/profile is inside the
    # squashfs, not on the ISO's own filesystem.
    m = re.match(r"grt-(snek|chik)-os-", iso.name)
    if not m:
        raise SystemExit(f"{iso.name} is not named grt-snek-os-* or grt-chik-os-*")
    profile = m.group(1)
    ids = offered(root / "installer/manifests/software.yaml", profile)
    guest = GUEST.replace("@IDS@", " ".join(ids)).replace("@SNEK_KS@", snek_ks)

    payload = work / "payload"
    payload.mkdir()
    (payload / "guest.sh").write_text(guest)
    tar = work / "payload.tar"
    subprocess.run(["tar", "-C", str(payload), "-cf", str(tar), "guest.sh"], check=True)
    boot = ("for i in 1 2 3 4 5 6 7 8 9 10; do [ -b /dev/vda ] && break; sleep 1; done; "
            "tar -xOf /dev/vda guest.sh > /run/guest.sh; bash /run/guest.sh")
    run_value = f'systemd.run="/bin/sh -c \'{boot}\'"'

    accel = (["-accel", "kvm", "-cpu", "host"]
             if os.access("/dev/kvm", os.R_OK | os.W_OK) else [])
    ser = work / "serial.log"
    pcap = out / f"catalog-{name}.pcap"
    if pcap.exists():
        pcap.unlink()
    cmd = ["qemu-system-x86_64", "-machine", "q35", "-m", "6144", "-smp", "4", *accel,
           "-kernel", str(work / "vmlinuz"), "-initrd", str(work / "initrd.img"),
           "-append", f"{append} console=ttyS0,115200 {run_value}",
           "-drive", f"file={iso},media=cdrom,readonly=on",
           "-drive", f"file={tar},format=raw,if=virtio,readonly=on",
           "-netdev", "user,id=n0", "-device", "virtio-net-pci,netdev=n0",
           "-object", f"filter-dump,id=f0,netdev=n0,file={pcap}",
           "-display", "none", "-vga", "std",
           "-serial", f"file:{ser}", "-qmp", f"unix:{work}/qmp.sock,server,nowait", "-no-reboot"]
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    print(f"booting {name} ({profile}){' with KVM' if accel else ''}; "
          f"{len(ids)} programs, DNS, VPN{' (Snek kill switch off)' if snek_ks == 'off' else ''}")

    shot = out / f"catalog-installer-{name}.png"
    if shot.exists():
        shot.unlink()
    start = time.time()
    text = ""
    while time.time() - start < TIMEOUT:
        time.sleep(3)
        text = ser.read_text(errors="replace") if ser.exists() else ""
        if "GRT-SHOT-INSTALLER" in text and not shot.exists():
            try:
                screendump(str(work / "qmp.sock"), shot)
            except Exception as e:
                print(f"   screendump failed: {e}")
        if "GRT-DONE" in text or proc.poll() is not None:
            break
    proc.terminate()
    try:
        proc.wait(timeout=20)
    except subprocess.TimeoutExpired:
        proc.kill()
    log = out / f"catalog-{name}.log"
    log.write_text(text)
    # The console's escape sequences land in front of the first line the guest
    # writes, and a field read with ^ then reads as missing.
    text = re.sub(r"\x1b(\[[0-9;?]*[A-Za-z]|\][^\x07]*\x07)", "", text).replace("\r", "")

    def field(tag):
        # Not anchored to the start of the line: the console's own output —
        # "grt login: " — lands in front of a line the guest writes often
        # enough, and a tag read only at the start of a line then reads as
        # missing. That is how pkexec was reported absent from an image
        # whose installer had just been opened through it.
        # Nor after whitespace: the getty also writes terminal escapes, and on
        # the Full Beta "GRT-PKEXEC" arrived glued to one ("...[?7hGRT-PKEXEC").
        m = re.search(rf"{re.escape(tag)}[ =](.*)$", text, re.M)
        return m.group(1).strip() if m else None

    ok = True

    def check(good, label, detail=""):
        nonlocal ok
        ok &= bool(good)
        print(f"   {'ok ' if good else 'BAD'} {label}" + (f": {detail}" if detail else ""))

    print(f"   network: {field('GRT-NET')}; resolved: {field('GRT-RESOLVED')}")

    # ---- dns, before
    before = field("GRT-DNS-BEFORE")
    if profile == "chik":
        check(before == "nothing", "Chik resolves nothing before a resolver is chosen", before)
        ms, refused = field("GRT-DNS-BEFORE-MS"), field("GRT-DNS-BEFORE-REFUSED")
        check(refused == "0" and ms is not None and int(ms) < 2000,
              "and fails at once, with nothing for the firewall to refuse: resolved knows no server",
              f"{ms} ms, {refused} packets refused")
    else:
        check(before == "resolves", "Snek resolves through the network's resolver", before)
    check(field("GRT-ROGUE-53") not in (None, "0"),
          "a DNS query sent by an ordinary program is refused, counted by the firewall",
          f"{field('GRT-ROGUE-53')} of the user's counted; system counter "
          f"{field('GRT-ROGUE-53-SYSTEM')}, log {field('GRT-ROGUE-53-LOGGED')}")

    # ---- programs
    check(field("GRT-INSTALL-RC") == "0", f"all {len(ids)} programs install from the medium, offline")
    for l in re.findall(r"^GRT-INSTALL-ERR (.*)$", text, re.M):
        print(f"        {l[:150]}")
    for i in ids:
        rec = re.search(rf"^GRT-RECORDED {re.escape(i)} (\d+)", text, re.M)
        if not rec or rec.group(1) == "0":
            check(False, f"{i} recorded in /etc/grt-os/install.yaml")
    lst = field("GRT-LIST") or ""
    check("owner=grt" in lst and "clamav-freshclam" in lst,
          "the selection is remembered in the live user's home, by package", lst[:120])
    failed_units = (field("GRT-FAILED-UNITS") or "?").rstrip(".").strip()
    check(failed_units == "", "no service failed after installing them, offline",
          failed_units or "none")

    # ---- GRT Sentry's blocks
    check((field("GRT-BLOCK-SET") or "").startswith("yes"), "GRT Sentry blocks an address", field("GRT-BLOCK-SET") or "?")
    check(field("GRT-BLOCK-DNS") == "yes", "the block outlasts a change of resolver", field("GRT-BLOCK-DNS") or "?")
    check(field("GRT-BLOCK-RELOAD") == "yes", "and a reload of the firewall", field("GRT-BLOCK-RELOAD") or "?")

    # ---- dns, after
    check(field("GRT-DNS-SET-RC") == "0", "grt-software --dns quad9 --execute")
    check(field("GRT-DNS-AFTER") == "4/4", "names resolve through Quad9", field("GRT-DNS-AFTER"))
    proto = field("GRT-DNS-PROTO") or ""
    check("+DNSOverTLS" in proto, "resolved says DNS over TLS", proto)
    print(f"        {field('GRT-DNS-SERVER')}")
    check(field("GRT-ROGUE-853") not in (None, "0"),
          "an ordinary program cannot reach Quad9's DoT port itself", f"{field('GRT-ROGUE-853')} of the user's counted, log {field('GRT-ROGUE-853-LOGGED')}")
    check(field("GRT-DNS-WRONGNAME") == "refused",
          "a resolver whose certificate is not for the name given resolves nothing",
          field("GRT-DNS-WRONGNAME"))
    check(field("GRT-DNS-RESTORED") == "yes", "and Quad9 again resolves")
    ans = field("GRT-ANSWER-DNS") or ""
    check("choice: quad9" in ans and "dns-over-tls" in ans, "the answer file records it", ans[:100])

    frames = read_pcap(pcap)
    guest_ip = "10.0.2.15"
    # What the guest sent: its IPv4 address, or slirp's IPv6 prefix fec0::/64.
    out_frames = [f for f in frames if f[3] == guest_ip or (f[1] == 6 and f[3].startswith("fec0"))]
    quad9 = {"9.9.9.9", "149.112.112.112",
             "262000fe0000000000000000000000fe", "262000fe000000000000000000000009"}

    def marker(ip):
        for f in out_frames:
            if f[2] == 6 and f[4] == ip and f[6] == 443 and f[7] & 0x02:
                return f[0]
        return None

    m0, m1, m2 = marker("192.0.2.1"), marker("192.0.2.2"), marker("192.0.2.3")
    print(f"   capture: {len(frames)} frames; markers {'found' if m0 and m1 and m2 else 'MISSING'}")
    if m0 and m1 and m2:
        dns53_before = [f for f in out_frames if m0 <= f[0] < m1 and f[6] == 53]
        dns53_after = [f for f in out_frames if f[0] >= m1 and f[6] == 53]
        dot_after = [f for f in out_frames if m1 <= f[0] < m2 and f[6] == 853]
        dot_dsts = sorted({f[4] for f in dot_after})
        if profile == "snek":
            check(len(dns53_before) > 0, "the capture sees plaintext DNS while it is in use",
                  f"{len(dns53_before)} packet(s) to port 53 before the switch")
        else:
            check(len(dns53_before) == 0, "Chik sent no DNS at all before a resolver was chosen",
                  f"{len(dns53_before)} packet(s) to port 53")
        check(len(dns53_after) == 0, "after the switch, not one packet to port 53 leaves the machine",
              f"{len(dns53_after)} packet(s)")
        check(len(dot_after) > 0 and all(d in quad9 for d in dot_dsts),
              "DNS over TLS goes to Quad9 and nowhere else", f"{len(dot_after)} packet(s) to {dot_dsts}")
    else:
        check(False, "markers in the capture", "the DNS measurements cannot be placed in time")

    # ---- programs, running
    for l in re.findall(r"^GRT-RUN (.*)$", text, re.M):
        name_, _, rest = l.partition(" ")
        check(rest.startswith("rendered") or rest.startswith("up"), f"{name_} runs", rest[:150])
    unpacked = field("GRT-TOR-UNPACKED") or ""
    check(unpacked.startswith("yes") and "owner=grt" in unpacked,
          "Tor Browser unpacks into the user's home, theirs to update", unpacked)
    check("ReachableAddresses" in (field("GRT-TOR-TORRC") or ""), "its torrc names the ports the firewall lets out",
          field("GRT-TOR-TORRC"))
    boot_ = field("GRT-TOR-BOOTSTRAP") or ""
    check("100%" in boot_, "Tor bootstraps through the firewall's HTTPS exception", boot_)
    print(f"        egress refused while tor ran: {field('GRT-TOR-DENIED')}")
    check(field("GRT-TB-DEFAULT") == "0", "Tor Browser is registered for no link type: never the default")
    if profile == "chik":
        dflt = field("GRT-DEFAULT-BROWSER") or ""
        check(dflt.startswith("firefox-esr.desktop"), "Firefox opens links", dflt)
    if profile == "snek":
        print(f"        Brave policy page: {field('GRT-BRAVE-POLICY-PAGE') or '(not readable headless)'}")
        src = field("GRT-BRAVE-SOURCE") or ""
        check("brave-browser-release.sources" in src and "brave-browser-release.gpg" not in src,
              "Brave updates from its repository, its key trusted for its repository alone", src)
        dflt = field("GRT-DEFAULT-BROWSER") or ""
        check(dflt.startswith("firefox-esr.desktop") and dflt.endswith("/usr/lib/firefox-esr/firefox-esr"),
              "with Brave installed beside it, Firefox still opens links", dflt)
    if profile == "snek":
        check("flathub" in (field("GRT-FLATPAK-REMOTES") or ""), "Flathub is configured",
              field("GRT-FLATPAK-REMOTES"))
        check(field("GRT-FLATPAK-FLATSEAL") == "1", "the installer's Flatseal is on Flathub, through the firewall",
              field("GRT-FLATPAK-FLATSEAL"))
        steam = field("GRT-FLATPAK-STEAM") or ""
        check("!home" in steam and "dri" in steam and "!all" in steam, "Steam's restrictions are in force: no home, the GPU and no other device", steam)
    # The installer, opened the way a person meets it
    check(field("GRT-PKEXEC") not in (None, "MISSING"), "pkexec is on the medium", field("GRT-PKEXEC"))
    check(field("GRT-AGENT") not in (None, "", "MISSING"), "an authentication agent is configured to start",
          field("GRT-AGENT"))
    check(field("GRT-AGENT-UP") == "yes", "and the session started it")
    fr = field("GRT-FIRSTRUN-UP") or ""
    check(fr.startswith("yes") and "user=root" in fr,
          "at first login the session opens the installer by itself, as root", fr or "(nothing started)")
    if not fr.startswith("yes"):
        print(f"        session log: {field('GRT-SESSION-LOG')}")
    print(f"        the screen at that moment: {shot if shot.exists() else 'not taken'}")

    db = field("GRT-CLAM-DB") or ""
    check("daily" in db and "main" in db, "freshclam fetched ClamAV's signatures through the firewall", db)
    print(f"        freshclam runs as: {field('GRT-CLAM-FRESHCLAM-LABEL')}")
    scan = field("GRT-CLAM-SCAN") or ""
    check("FOUND" in scan, "clamscan finds the EICAR test file", scan)
    check((field("GRT-CLAM-CLEAN") or "").endswith("OK"), "and not a clean one", field("GRT-CLAM-CLEAN"))

    # ---- vpn
    check(field("GRT-VPN-BASELINE") == "connected:inside", "the probe reaches the server before any VPN",
          field("GRT-VPN-BASELINE"))
    check(field("GRT-VPN-IMPORT-RC") == "0", "grt-software --vpn-import --execute")
    for l in re.findall(r"^GRT-VPN-STEP (FAILED.*)$", text, re.M):
        print(f"        {l}")
    check("grt-vpn" in (field("GRT-VPN-IFACE") or ""), "the tunnel interface is grt-vpn", field("GRT-VPN-IFACE"))
    check(field("GRT-VPN-TUNNEL") == "connected:inside", "through the tunnel the service answers", field("GRT-VPN-TUNNEL"))
    check(field("GRT-VPN-HANDSHAKE") == "yes", "WireGuard completed a handshake")
    kill = not (profile == "snek" and snek_ks == "off")
    tables = field("GRT-VPN-TABLES") or ""
    check(("grt-killswitch" in tables) == kill, f"kill switch table {'present' if kill else 'absent'}", tables)
    down = field("GRT-VPN-DOWN-OUTSIDE")
    inet = field("GRT-VPN-DOWN-INTERNET")
    if kill:
        # An empty answer is the probe saying no TCP connection was made.
        check(down is not None and "connected" not in down,
              "tunnel down: the same server outside the tunnel is unreachable", down or "(no connection)")
        check(inet is not None and "connected" not in inet,
              "tunnel down: the internet is unreachable", inet or "(no connection)")
        check(field("GRT-VPN-DOWN-LOG") not in (None, "0"), "and the kill switch logged what it dropped",
              field("GRT-VPN-DOWN-LOG"))
    else:
        check(down == "connected:inside", "kill switch off: with the tunnel down the probe gets through — the leak "
              "the kill switch exists to stop", down)
    check(field("GRT-VPN-UP-AGAIN") == "connected:inside", "and with the tunnel back, through it again")
    check(field("GRT-VPN-KEY-LEAKS") == "0", "the private key is nowhere but NetworkManager's keyfile",
          f"{field('GRT-VPN-KEY-LEAKS')} file(s) contain it")
    check(field("GRT-VPN-KEYFILE") == "600 root", "the keyfile is root's, 0600", field("GRT-VPN-KEYFILE"))
    check(field("GRT-VPN-STAGING") == "0", "the staged copy was removed")
    ans = field("GRT-ANSWER-VPN") or ""
    check("Another WireGuard provider" in ans and f"kill_switch: {'true' if kill else 'false'}" in ans,
          "the answer file records the VPN", ans[:120])

    for l in re.findall(r"^GRT-SELFTEST (.*)$", text, re.M):
        print(f"        selftest: {l.strip()[:150]}")
    st = field("GRT-SELFTEST-SUM") or ""
    m = re.search(r"\d+ passed, (\d+) failed, \d+ skipped", st)
    check(m is not None and m.group(1) == "0", "the selftest passes with everything installed", st)

    if "GRT-DONE" not in text:
        check(False, "the guest finished", "timeout, or the boot stopped early")
    print(f"   serial log: {log}")
    print(f"   capture:    {pcap}")
    print("CATALOG: " + ("PASS" if ok else "FAIL"))
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
