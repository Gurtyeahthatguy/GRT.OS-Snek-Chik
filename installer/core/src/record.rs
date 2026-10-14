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
use crate::{network, vpn};
use std::path::PathBuf;
use std::process::Command;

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
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let body: String = entries
        .iter()
        .flat_map(|e| e.apt_packages())
        .map(|p| format!("{p}\n"))
        .collect();
    std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some((uid, gid)) = owner {
        // Written as root into someone else's home: theirs, or they cannot
        // change it and the next run as them cannot either.
        for p in [home.join(".config"), dir.clone(), path.clone()] {
            let _ = std::os::unix::fs::chown(&p, Some(uid), Some(gid));
        }
    }
    Ok(path)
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
        proprietary_gpu_driver: false,
        persistence: false,
        software: installed.iter().map(|e| e.id.clone()).collect(),
        secrets,
    }
}
