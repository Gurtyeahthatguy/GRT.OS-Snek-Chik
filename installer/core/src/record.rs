// SPDX-License-Identifier: MIT
//! What the installer leaves behind to say what it did: the answer file, and the
//! list encrypted persistence uses to bring the programs back after a reboot.
//!
//! Both are written from the state of the machine, not from the pages: the
//! programs that are installed now, not only the ones ticked this time. The
//! installer can be reopened to add one program, and a record that then listed
//! that one program alone would be a record of the last click, not of the
//! system.

use crate::answer::{Answers, Secret, VpnRecord};
use crate::firewall::Profile;
use crate::manifest::{Entry, Manifest};
use crate::{network, nvidia, persistence, vpn};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ANSWER_FILE: &str = "/etc/grt-os/install.yaml";

/// Is every package this entry installs present on the system?
pub fn is_installed(e: &Entry) -> bool {
    let pkgs = e.apt_packages();
    !pkgs.is_empty()
        && pkgs.iter().all(|p| {
            Command::new("dpkg-query")
                .args(["-W", "-f=${Status}", p])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "install ok installed")
                .unwrap_or(false)
        })
}

/// The manifest's programs this system has now.
pub fn installed<'a>(m: &'a Manifest, profile: &'a str) -> Vec<&'a Entry> {
    m.for_profile(profile).filter(|e| is_installed(e)).collect()
}

/// The home of whoever started the installer, which under pkexec or sudo is not
/// root's. The selection list belongs there: it is what encrypted persistence
/// keeps, and root's home on a live system is not persisted.
fn invoking_home() -> Option<(PathBuf, Option<(u32, u32)>)> {
    let uid: Option<u32> = std::env::var("PKEXEC_UID")
        .ok()
        .or_else(|| std::env::var("SUDO_UID").ok())
        .and_then(|s| s.parse().ok());
    if let Some(uid) = uid {
        let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
        for line in passwd.lines() {
            let f: Vec<&str> = line.split(':').collect();
            if f.len() >= 6 && f[2].parse::<u32>().ok() == Some(uid) {
                let gid = f[3].parse().ok()?;
                return Some((PathBuf::from(f[5]), Some((uid, gid))));
            }
        }
    }
    std::env::var_os("HOME").map(|h| (PathBuf::from(h), None))
}

/// Writes ~/.config/grt/software.list for the person who ran the installer:
/// the apt names of every program installed, which grt-restore-software
/// reinstalls from the pool at boot. Returns where it went.
pub fn remember_selection(entries: &[&Entry]) -> Result<PathBuf, String> {
    let (home, owner) = invoking_home().ok_or("no home directory to write the list to")?;
    let dir = home.join(".config/grt");
    let path = dir.join("software.list");
    let body: String = entries
        .iter()
        .flat_map(|e| e.apt_packages())
        .map(|p| format!("{p}\n"))
        .collect();
    write_as(owner, &dir, &path, &body)?;
    Ok(path)
}

/// Writes a file in a person's home, as that person.
///
/// Not as root with a chown after it: the home is theirs, so any part of the
/// path can be a link, and root would write and give away whatever it names.
fn write_as(owner: Option<(u32, u32)>, dir: &Path, path: &Path, body: &str) -> Result<(), String> {
    use std::io::Write as _;
    use std::os::unix::process::CommandExt as _;
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "mkdir -p -- \"$1\" && cat > \"$2\"", "sh"])
        .arg(dir)
        .arg(path)
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some((uid, gid)) = owner {
        // As root, setting the uid also drops root's supplementary groups.
        cmd.uid(uid).gid(gid);
    }
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut child = cmd.spawn().map_err(fail)?;
    if let Some(mut i) = child.stdin.take() {
        // A shell that already failed has closed this; its own error is below.
        let _ = i.write_all(body.as_bytes());
    }
    let out = child.wait_with_output().map_err(fail)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Where the network choice is kept for the next boot: in /home, which is what
/// encrypted persistence keeps, and root's alone, because it holds a VPN key
/// and because what it says decides the firewall at boot.
pub const NETWORK_DIR: &str = "/home/.grt";
pub const NETWORK_FILE: &str = "/home/.grt/network";
pub const NETWORK_VPN: &str = "/home/.grt/vpn.conf";

/// The network choice as a record: which resolver, which VPN provider and its
/// file, the kill switch, VirusTotal. Only the choice: at boot
/// grt-restore-network hands it back to this program, which writes every rule
/// and setting again from the code on the image. A copy of the files
/// themselves would let whatever wrote them once outlive the reboot, and the
/// point of rebuilding the system from the image is that nothing does.
pub fn network_record(now: &network::Current, manifest: &Manifest, profile: Profile) -> String {
    let mut o = String::from(
        "# Written by the GRT installer: the network choice, brought back at boot by\n\
         # grt-restore-network when encrypted persistence is on. Choices only; the\n\
         # files are written again from the image.\n",
    );
    if let Some(d) = &now.dns {
        o.push_str(&format!("dns={}\n", d.id()));
        if let crate::dns::Resolver::Custom { .. } = d {
            let servers: Vec<String> = d
                .servers()
                .iter()
                .map(|(ip, name)| match ip {
                    std::net::IpAddr::V4(v4) => format!("{v4}#{name}"),
                    std::net::IpAddr::V6(v6) => format!("[{v6}]#{name}"),
                })
                .collect();
            o.push_str(&format!("dns_servers={}\n", servers.join(" ")));
        }
    }
    if let Some(name) = &now.vpn_provider {
        if let Some(e) = manifest.vpn_for_profile(profile.name()).find(|e| &e.name == name) {
            o.push_str(&format!("vpn_provider={}\n", e.id));
            o.push_str(&format!("kill_switch={}\n", if now.kill_switch { "yes" } else { "no" }));
        }
    }
    o.push_str(&format!("virustotal={}\n", if now.virustotal { "yes" } else { "no" }));
    o
}

/// Writes the record from the machine as it now is, and the VPN's file beside
/// it when one was just imported. With no VPN any more, the old file goes.
pub fn remember_network(profile: Profile, manifest: &Manifest, vpn_file: Option<&std::path::Path>) -> Result<PathBuf, String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let now = network::current(profile);
    let dir = std::path::Path::new(NETWORK_DIR);
    std::fs::create_dir_all(dir).map_err(|e| format!("{NETWORK_DIR}: {e}"))?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("{NETWORK_DIR}: {e}"))?;
    let write = |path: &str, bytes: &[u8]| -> Result<(), String> {
        let tmp = format!("{path}.new");
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
            .map_err(|e| format!("{tmp}: {e}"))?;
        std::io::Write::write_all(&mut f, bytes).map_err(|e| format!("{tmp}: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{path}: {e}"))
    };
    if now.vpn_provider.is_none() {
        let _ = std::fs::remove_file(NETWORK_VPN);
    } else if let Some(f) = vpn_file {
        // The boot's own run imports from this very path; copying a file
        // onto itself through a temporary would be harmless, but pointless.
        if f != std::path::Path::new(NETWORK_VPN) {
            let bytes = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
            write(NETWORK_VPN, &bytes)?;
        }
    }
    write(NETWORK_FILE, network_record(&now, manifest, profile).as_bytes())?;
    Ok(PathBuf::from(NETWORK_FILE))
}

pub fn write_answer_file(text: &str) -> Result<(), String> {
    std::fs::create_dir_all("/etc/grt-os").map_err(|e| format!("/etc/grt-os: {e}"))?;
    std::fs::write(ANSWER_FILE, text).map_err(|e| format!("{ANSWER_FILE}: {e}"))
}

/// The answer file's contents for the machine as it is now: the resolver and
/// the VPN read back from their files, the programs from dpkg. Written after
/// the changes, so it records what happened rather than what was asked.
pub fn answers_now(os_name: &str, profile: Profile, manifest: &Manifest) -> Answers {
    let now = network::current(profile);
    let installed = installed(manifest, profile.name());
    let mut secrets = Vec::new();
    if now.vpn_provider.is_some() {
        // Named, never copied: the key is in NetworkManager's file, root's,
        // 0600, and this file is world-readable.
        secrets.push(Secret::new("WireGuard private key", vpn::NM_KEYFILE, "0600", ""));
    }
    Answers {
        os_name: os_name.into(),
        profile,
        dns: now.dns.clone(),
        vpn: now
            .vpn_provider
            .clone()
            .map(|provider| VpnRecord { provider, kill_switch: now.kill_switch }),
        virustotal: now.virustotal,
        browsers: installed
            .iter()
            .filter(|e| manifest.browser.iter().any(|b| b.id == e.id))
            .map(|e| e.name.clone())
            .collect(),
        proprietary_gpu_driver: nvidia::installed(Path::new(nvidia::DKMS_DIR)),
        persistence: persistence::in_use_here(),
        software: installed.iter().map(|e| e.id.clone()).collect(),
        secrets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dns::Resolver;

    fn manifest() -> Manifest {
        Manifest::from_str(include_str!("../../manifests/software.yaml")).expect("the shipped manifest")
    }

    #[test]
    fn the_network_record_holds_the_choice_by_id_and_nothing_else() {
        let now = network::Current {
            dns: Some(Resolver::Quad9),
            vpn_provider: Some("Mullvad VPN".into()),
            kill_switch: true,
            virustotal: false,
        };
        let r = network_record(&now, &manifest(), Profile::Chik);
        assert!(r.contains("\ndns=quad9\n"), "{r}");
        assert!(r.contains("\nvpn_provider=mullvad\n"), "by id, as --vpn-provider wants it: {r}");
        assert!(r.contains("\nkill_switch=yes\n"));
        assert!(r.contains("\nvirustotal=no\n"));
        assert!(!r.contains("PrivateKey"), "the key stays in its own file");
    }

    #[test]
    fn the_list_is_written_with_the_folders_above_it() {
        let home = std::env::temp_dir().join(format!("grt-record-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let dir = home.join("a b/.config/grt");
        let path = dir.join("software.list");
        write_as(None, &dir, &path, "grt-read\n").unwrap();
        write_as(None, &dir, &path, "grt-read\ngrt-grid\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "grt-read\ngrt-grid\n");
        assert!(write_as(None, &path, &path.join("x"), "").is_err(), "a file where a folder should be");
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_custom_resolver_keeps_its_servers_and_no_vpn_writes_no_vpn() {
        let now = network::Current {
            dns: Some(Resolver::custom("9.9.9.9#dns.quad9.net [2620:fe::fe]#dns.quad9.net").unwrap()),
            vpn_provider: None,
            kill_switch: false,
            virustotal: true,
        };
        let r = network_record(&now, &manifest(), Profile::Snek);
        assert!(r.contains("dns=custom\n"));
        assert!(r.contains("dns_servers=9.9.9.9#dns.quad9.net [2620:fe::fe]#dns.quad9.net\n"), "{r}");
        assert!(!r.contains("vpn_provider"));
        assert!(r.contains("virustotal=yes"));
    }
}
