// SPDX-License-Identifier: MIT
//! What GRT Settings shows on its permissions page: what each program may do,
//! what the firewall lets out and why, the camera and the microphone.
//!
//! Read, not decided: every answer comes from the file that makes it true —
//! the program's AppArmor profile, the firewall's own directory, the module
//! configuration — so the page cannot say one thing while the system does
//! another. It runs as the person, without privileges: the kernel's list of
//! loaded profiles is root's to read, so a program's limits are read from its
//! profile file, and the page says that this is where they come from.

use std::path::Path;
use std::process::Command;

/// A GRT program, as its AppArmor profile describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The binary's name: grt-paper.
    pub name: String,
    /// The profile file it was read from.
    pub profile: String,
    /// Whether the program is installed (its binary exists).
    pub installed: bool,
    /// The profile refuses it the network.
    pub no_network: bool,
    /// The folders of the home it may write to.
    pub writes: Vec<&'static str>,
    /// It may read every home folder (GRT Sentry scans them).
    pub reads_home: bool,
    /// It may write anywhere in the home (Sentry's quarantine moves files).
    pub writes_home: bool,
}

/// Reads one profile's text. Only the lines this page reports are looked at.
pub fn read_profile(name: &str, profile: &str, text: &str, installed: bool) -> Program {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.starts_with('#')).collect();
    let has = |needle: &str| lines.iter().any(|l| l.contains(needle));
    let mut writes = Vec::new();
    if has("@{HOME}/@{XDG_DOCUMENTS_DIR}/{,**} rw") {
        writes.push("Documents");
    }
    if has("@{HOME}/@{XDG_DOWNLOAD_DIR}/{,**} rw") {
        writes.push("Downloads");
    }
    Program {
        name: name.to_string(),
        profile: profile.to_string(),
        installed,
        no_network: has("deny network inet,") && has("deny network inet6,"),
        writes,
        reads_home: lines.iter().any(|l| {
            let l = l.trim_start_matches("owner ");
            ["/home/** r", "@{HOME}/** r", "@{HOME}/{,**} r"].iter().any(|r| l.starts_with(r))
        }),
        writes_home: lines.iter().any(|l| {
            let l = l.trim_start_matches("owner ");
            ["@{HOME}/** w", "@{HOME}/** rw", "@{HOME}/{,**} w"].iter().any(|r| l.starts_with(r))
        }),
    }
}

/// Every GRT program with a profile under `apparmor_dir`, installed or not.
pub fn programs(apparmor_dir: &Path, bin_dir: &Path) -> Vec<Program> {
    let Ok(dir) = std::fs::read_dir(apparmor_dir) else { return Vec::new() };
    let mut out: Vec<Program> = dir
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let name = file.strip_prefix("usr.bin.")?.to_string();
            if !name.starts_with("grt-") {
                return None;
            }
            let text = std::fs::read_to_string(e.path()).ok()?;
            let installed = bin_dir.join(&name).exists();
            Some(read_profile(&name, &e.path().to_string_lossy(), &text, installed))
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// One file of the firewall's exceptions, and the reason it gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exception {
    pub file: String,
    pub reason: String,
}

/// The first comment line of a rules file that says something: not the
/// licence line, not an empty comment.
fn reason(text: &str) -> String {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix('#'))
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("SPDX-License-Identifier"))
        .unwrap_or("(no reason written in the file)")
        .to_string()
}

/// The firewall's exceptions: every .nft file of /etc/nftables.d, in order.
/// The directory was made so that listing it answers "what may this machine
/// talk to, and why"; this is that listing.
pub fn exceptions(dir: &Path) -> Vec<Exception> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Exception> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".nft"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            Some(Exception { file: e.file_name().to_string_lossy().into_owned(), reason: reason(&text) })
        })
        .collect();
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// The camera, as this system allows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Camera {
    /// The USB camera driver cannot load (Chik).
    Blocked { by: String },
    /// Camera devices present now; empty when none is plugged in.
    Devices(Vec<String>),
}

/// Reads the module configuration for a blocked uvcvideo, then /dev.
pub fn camera(modprobe_dir: &Path, dev: &Path) -> Camera {
    if let Ok(rd) = std::fs::read_dir(modprobe_dir) {
        for e in rd.flatten() {
            let text = std::fs::read_to_string(e.path()).unwrap_or_default();
            let blocked = text.lines().map(str::trim).any(|l| {
                let w: Vec<&str> = l.split_whitespace().collect();
                matches!(w.as_slice(), ["install", "uvcvideo", "/bin/false" | "/bin/true", ..] | ["blacklist", "uvcvideo", ..])
            });
            if blocked {
                return Camera::Blocked { by: e.path().to_string_lossy().into_owned() };
            }
        }
    }
    let mut devices: Vec<String> = std::fs::read_dir(dev)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("video"))
                .map(|n| format!("/dev/{n}"))
                .collect()
        })
        .unwrap_or_default();
    devices.sort();
    Camera::Devices(devices)
}

/// The default microphone's mute state, from WirePlumber: Some(true) muted,
/// Some(false) live, None when there is no microphone or no sound server.
///
/// Only an Audio/Source counts. With no microphone, @DEFAULT_AUDIO_SOURCE@
/// names the default output: measured in a VM with no microphone, where this
/// page said "live" about a dummy output, and Chik's own service muted the
/// speakers of a machine with no microphone.
pub fn mic_muted() -> Option<bool> {
    let inspect = Command::new("wpctl").args(["inspect", "@DEFAULT_AUDIO_SOURCE@"]).output().ok()?;
    if !is_source(&String::from_utf8_lossy(&inspect.stdout)) {
        return None;
    }
    let out = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).output().ok()?;
    parse_volume(&String::from_utf8_lossy(&out.stdout))
}

fn is_source(inspect: &str) -> bool {
    inspect.lines().any(|l| {
        let l = l.trim().trim_start_matches("* ").trim();
        l.starts_with("media.class = \"Audio/Source")
    })
}

fn parse_volume(text: &str) -> Option<bool> {
    let line = text.lines().find(|l| l.starts_with("Volume:"))?;
    Some(line.contains("[MUTED]"))
}

/// Mutes or unmutes the default microphone. The one setting this page changes
/// itself: it is the person's own, and nothing about the system's protection
/// depends on it staying either way. Refused when there is no microphone, for
/// the reason in mic_muted.
pub fn set_mic_muted(muted: bool) -> Result<(), String> {
    if mic_muted().is_none() {
        return Err("there is no microphone".into());
    }
    let o = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", if muted { "1" } else { "0" }])
        .output()
        .map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// A Flatpak application and its permissions, as Flatpak reports them with
/// the system's overrides applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatpakApp {
    pub id: String,
    pub permissions: String,
}

pub fn flatpak_apps() -> Vec<FlatpakApp> {
    let Ok(list) = Command::new("flatpak").args(["list", "--app", "--columns=application"]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&list.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|id| {
            let perms = Command::new("flatpak")
                .args(["info", "--show-permissions", id])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            FlatpakApp { id: id.to_string(), permissions: perms }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("grt-perm-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const PAPER: &str = "\
profile grt-paper /usr/bin/grt-paper {
  deny network inet,
  deny network inet6,
  owner @{HOME}/@{XDG_DOCUMENTS_DIR}/{,**} rwk,
  owner @{HOME}/@{XDG_DOWNLOAD_DIR}/{,**} rwk,
  # @{HOME}/** r, in a comment, counts for nothing
  deny @{HOME}/[^.]* r,
}
";
    const SENTRY: &str = "\
profile grt-sentry /usr/bin/grt-sentry {
  network inet stream,
  deny network inet dgram,
  /home/** r,
  owner @{HOME}/.config/grt-sentry/{,**} rwk,
  owner @{HOME}/** w,
  deny @{HOME}/.ssh/** w,
}
";

    #[test]
    fn a_profile_says_what_the_program_may_do() {
        let p = read_profile("grt-paper", "/etc/apparmor.d/usr.bin.grt-paper", PAPER, true);
        assert!(p.no_network);
        assert_eq!(p.writes, ["Documents", "Downloads"]);
        assert!(!p.reads_home, "a commented rule and a deny are not access");
        assert!(!p.writes_home);
        let s = read_profile("grt-sentry", "x", SENTRY, false);
        assert!(!s.no_network);
        assert!(s.writes.is_empty());
        assert!(s.reads_home && s.writes_home);
    }

    #[test]
    fn programs_are_the_grt_profiles_only() {
        let d = tmp("aa");
        let bin = tmp("bin");
        std::fs::write(d.join("usr.bin.grt-paper"), PAPER).unwrap();
        std::fs::write(d.join("usr.bin.grt-sentry"), SENTRY).unwrap();
        std::fs::write(d.join("usr.bin.firefox"), "profile firefox {}").unwrap();
        std::fs::write(d.join("Xorg"), "profile Xorg {}").unwrap();
        std::fs::write(bin.join("grt-paper"), "").unwrap();
        let ps = programs(&d, &bin);
        assert_eq!(ps.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["grt-paper", "grt-sentry"]);
        assert!(ps[0].installed && !ps[1].installed);
    }

    #[test]
    fn each_exception_gives_its_reason() {
        let d = tmp("nft");
        std::fs::write(d.join("20-dns-output.nft"), "# SPDX-License-Identifier: MIT\n# Written by the installer. Resolver: Quad9\n#\n# Only resolved.\n").unwrap();
        std::fs::write(d.join("10-base-output.nft"), "# SPDX-License-Identifier: MIT\n#\n# The enumerated egress set.\ntcp dport 443 accept\n").unwrap();
        std::fs::write(d.join("README"), "# not rules").unwrap();
        std::fs::write(d.join("50-x-output.nft"), "udp dport 1 accept\n").unwrap();
        let e = exceptions(&d);
        assert_eq!(e.iter().map(|e| e.file.as_str()).collect::<Vec<_>>(), ["10-base-output.nft", "20-dns-output.nft", "50-x-output.nft"]);
        assert_eq!(e[0].reason, "The enumerated egress set.");
        assert_eq!(e[1].reason, "Written by the installer. Resolver: Quad9");
        assert_eq!(e[2].reason, "(no reason written in the file)");
    }

    #[test]
    fn the_camera_is_blocked_by_its_module_line_or_listed() {
        let m = tmp("modprobe");
        let dev = tmp("dev");
        std::fs::write(m.join("grt.conf"), "# install uvcvideo /bin/false, in a comment\n").unwrap();
        std::fs::write(dev.join("video0"), "").unwrap();
        std::fs::write(dev.join("vda"), "").unwrap();
        assert_eq!(camera(&m, &dev), Camera::Devices(vec!["/dev/video0".into()]));
        std::fs::write(m.join("chik.conf"), "install uvcvideo /bin/false\n").unwrap();
        assert!(matches!(camera(&m, &dev), Camera::Blocked { .. }));
    }

    #[test]
    fn only_an_audio_source_is_a_microphone() {
        assert!(is_source("id 50, type PipeWire:Interface:Node\n  * media.class = \"Audio/Source\"\n"));
        assert!(is_source("    media.class = \"Audio/Source/Virtual\"\n"));
        assert!(!is_source("id 35, type PipeWire:Interface:Node\n  * media.class = \"Audio/Sink\"\n  * node.name = \"auto_null\"\n"));
        assert!(!is_source(""));
    }

    #[test]
    fn the_microphone_state_is_read_from_wpctl() {
        assert_eq!(parse_volume("Volume: 1.00 [MUTED]\n"), Some(true));
        assert_eq!(parse_volume("Volume: 0.40\n"), Some(false));
        assert_eq!(parse_volume("Translate ID error: '-1' is not a valid ID\n"), None);
    }
}
