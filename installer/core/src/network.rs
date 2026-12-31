// SPDX-License-Identifier: MIT
//! The network choices — resolver, VPN, Sentry's lookups — as one plan: the
//! files written or removed, then the commands that make the running system
//! take them up.
//!
//! Like the disk plan, it is shown on the summary page before anything runs, and
//! what runs is the same list. Unlike it, nothing here destroys anything: each
//! change is one file, and the previous state is one more run of the installer
//! away.
//!
//! The installer can be reopened at any time to add a program, and that must
//! not quietly undo the network as it was set up. So the window opens on the
//! state the machine is in — read from these same files by `Current` — and a
//! VPN that is already there is kept unless someone chooses otherwise.

use crate::dns::{self, Resolver};
use crate::firewall::{self, Profile, NFT_DIR};
use crate::vpn::{self, Tunnel};
use std::path::{Path, PathBuf};
use std::process::Command;

/// nftables.conf starts from an empty ruleset, which empties GRT Sentry's table
/// of blocked addresses too. Its service puts them back; where Sentry is not
/// installed there is nothing to restart.
const KEEP_BLOCKS: &str = "systemctl try-restart grt-sentry-firewall.service || true";

/// Clears what systemd-resolved learned from each link, the loopback aside.
/// After NetworkManager stops handing over the network's servers, the ones it
/// handed over earlier are still there, and survive resolved's restart.
pub const REVERT_LINKS: &str =
    "for n in $(ls /sys/class/net); do [ \"$n\" = lo ] || resolvectl revert \"$n\" 2>/dev/null; done; true";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VpnChoice {
    /// Whatever is configured stays as it is — including nothing.
    Keep,
    /// No VPN: the connection and its rules are removed.
    None,
    /// A provider's WireGuard file, read and checked already.
    Import {
        /// The provider's name, for the rule files and the record.
        provider: String,
        /// The file the person picked. Copied, never read into the record.
        file: PathBuf,
        tunnel: Tunnel,
        kill_switch: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Choices {
    pub profile: Profile,
    /// None leaves the resolver as it is — including, on Chik, none at all.
    pub dns: Option<Resolver>,
    pub vpn: VpnChoice,
    /// Sentry's VirusTotal lookups. Off unless the person turned them on.
    pub virustotal: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Write { path: String, body: String, mode: u32 },
    Remove { path: String },
    /// The VPN file, copied to where nmcli imports it from. A copy and not a
    /// Write: its contents are a private key, and they go from one file to
    /// another without passing through anything that shows or keeps them.
    CopySecret { from: PathBuf, to: String },
}

impl Change {
    pub fn line(&self) -> String {
        match self {
            Change::Write { path, .. } => format!("write  {path}"),
            Change::Remove { path } => format!("remove {path}"),
            Change::CopySecret { from, to } => {
                format!("copy   {} -> {to} (0600, removed after import)", from.display())
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// Run by /bin/sh, in order, after the changes. Built from constants and
    /// checked values only — nothing typed or picked by the person reaches a
    /// shell.
    pub commands: Vec<String>,
}

fn nft(name: &str) -> String {
    format!("{NFT_DIR}/{name}")
}

pub fn plan(c: &Choices) -> Plan {
    let mut p = Plan::default();

    // ---- resolver ------------------------------------------------------
    if let Some(r) = &c.dns {
        match dns::resolved_conf(r) {
            Some(body) => p.changes.push(Change::Write { path: dns::RESOLVED_CONF.into(), body, mode: 0o644 }),
            None => p.changes.push(Change::Remove { path: dns::RESOLVED_CONF.into() }),
        }
        p.changes.push(Change::Write {
            path: dns::NM_CONF.into(),
            body: dns::networkmanager_conf(r),
            mode: 0o644,
        });
        p.changes.push(Change::Write {
            path: nft(dns::RULE_FILE),
            body: dns::firewall_rules(r),
            mode: 0o644,
        });
    }

    // ---- VPN -----------------------------------------------------------
    let mut bring_up = false;
    match &c.vpn {
        VpnChoice::Keep => {}
        VpnChoice::None => {
            p.changes.push(Change::Remove { path: nft(vpn::ENDPOINT_RULES) });
            p.changes.push(Change::Remove { path: nft(vpn::KILL_SWITCH_TABLE) });
            p.commands.extend(vpn::remove_commands());
        }
        VpnChoice::Import { provider, file, tunnel, kill_switch } => {
            let kill = *kill_switch || vpn::kill_switch_required(c.profile);
            p.changes.push(Change::Write {
                path: nft(vpn::ENDPOINT_RULES),
                body: vpn::endpoint_rules(provider, tunnel),
                mode: 0o644,
            });
            if kill {
                p.changes.push(Change::Write {
                    path: nft(vpn::KILL_SWITCH_TABLE),
                    body: vpn::kill_switch_table(provider, tunnel),
                    mode: 0o644,
                });
            } else {
                p.changes.push(Change::Remove { path: nft(vpn::KILL_SWITCH_TABLE) });
            }
            p.changes.push(Change::CopySecret { from: file.clone(), to: vpn::STAGING.into() });
            p.commands.extend(vpn::import_commands());
            bring_up = true;
        }
    }

    // ---- Sentry --------------------------------------------------------
    if c.virustotal {
        p.changes.push(Change::Write {
            path: nft(firewall::SENTRY_VT),
            body: firewall::sentry_virustotal(),
            mode: 0o644,
        });
    } else {
        p.changes.push(Change::Remove { path: nft(firewall::SENTRY_VT) });
    }

    // ---- taking them up ------------------------------------------------
    // The firewall first: the rules for the resolver and the tunnel have to be
    // in place before either is asked to use them, and the kill switch before
    // the tunnel, or there is a moment with neither.
    p.commands.push("nft -f /etc/nftables.conf".into());
    p.commands.push(KEEP_BLOCKS.into());
    if let Some(dns) = &c.dns {
        p.commands.push("systemctl restart systemd-resolved".into());
        // A reload, not a restart: a restart drops every connection, the
        // live session's included.
        p.commands.push("nmcli general reload".into());
        // NetworkManager stops handing resolved the network's servers, but
        // the ones it handed over already stay, and resolved keeps them
        // across its own restart. Each link is cleared once NetworkManager
        // has let go. Not for the tunnel: its resolver arrives that way.
        if dns.protection() == dns::Protection::Tls {
            p.commands.push(REVERT_LINKS.into());
        }
    }
    if bring_up {
        // Not fatal: with no network yet, the connection comes up by itself
        // when there is one. That is what autoconnect was set for.
        p.commands.push(format!("nmcli connection up {} || true", vpn::CONNECTION));
    }
    p
}

/// What the person sees on the summary page.
pub fn describe(p: &Plan) -> Vec<String> {
    p.changes
        .iter()
        .map(Change::line)
        .chain(p.commands.iter().map(|c| format!("run    {c}")))
        .collect()
}

/// Carries out the plan, stopping at the first failure — but only a failure:
/// commands written with `|| true` are allowed to fail, and say so in the
/// command itself.
pub fn apply(p: &Plan) -> Vec<(String, Result<(), String>)> {
    let out = apply_in_order(p);
    // The copy of the VPN file holds its private key. The last command removes
    // it, and a failure before that one would leave it behind.
    if out.iter().any(|(_, r)| r.is_err()) {
        let _ = std::fs::remove_file(vpn::STAGING);
    }
    out
}

fn apply_in_order(p: &Plan) -> Vec<(String, Result<(), String>)> {
    let mut out = Vec::new();
    for c in &p.changes {
        let r = match c {
            Change::Write { path, body, mode } => write(path, body, *mode),
            Change::Remove { path } => match std::fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("{path}: {e}")),
            },
            Change::CopySecret { from, to } => copy_secret(from, to),
        };
        let failed = r.is_err();
        out.push((c.line(), r));
        if failed {
            return out;
        }
    }
    for cmd in &p.commands {
        let r = match Command::new("/bin/sh").arg("-c").arg(cmd).output() {
            Ok(o) if o.status.success() => Ok(()),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            Err(e) => Err(e.to_string()),
        };
        let failed = r.is_err();
        out.push((format!("run    {cmd}"), r));
        if failed {
            break;
        }
    }
    out
}

fn write(path: &str, body: &str, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = Path::new(path).parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, body).map_err(|e| format!("{path}: {e}"))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|e| format!("{path}: {e}"))
}

fn copy_secret(from: &Path, to: &str) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = Path::new(to).parent().expect("an absolute path");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    // Created 0600 from the start, not chmodded afterwards: there is no moment
    // in which the key sits in a file someone else can read.
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(to)
        .map_err(|e| format!("{to}: {e}"))?;
    let mut src = std::fs::File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
    std::io::copy(&mut src, &mut dst).map_err(|e| format!("{to}: {e}"))?;
    Ok(())
}

/// The network as this machine has it now, read from the files the installer
/// writes, so the window opens on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Current {
    /// None: no resolver chosen, which on Chik means none in use.
    pub dns: Option<Resolver>,
    /// The provider named in the VPN's rule file, if there is a VPN.
    pub vpn_provider: Option<String>,
    pub kill_switch: bool,
    pub virustotal: bool,
}

pub fn current(profile: Profile) -> Current {
    current_in(Path::new("/"), profile)
}

/// `current`, under a different root, so it can be tested.
pub fn current_in(root: &Path, profile: Profile) -> Current {
    let read = |p: &str| std::fs::read_to_string(root.join(p.trim_start_matches('/'))).ok();
    let endpoint = read(&nft(vpn::ENDPOINT_RULES));
    Current {
        dns: dns::current(read(dns::RESOLVED_CONF).as_deref(), read(dns::NM_CONF).as_deref(), profile),
        vpn_provider: endpoint.as_deref().and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("# Written by the installer. VPN: "))
                .map(str::to_string)
        }),
        kill_switch: read(&nft(vpn::KILL_SWITCH_TABLE)).is_some(),
        virustotal: read(&nft(firewall::SENTRY_VT)).is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "mGZSn8JgwHcOyE6EDGtUuMy1Q9lJbHeeRiGnBhPnzXI=";
    const KEY_B: &str = "xF4rWbMEhrQ1uh7Lkrc0ruB8Yw7sZVWEFsFP6FjLZH8=";

    fn tunnel() -> Tunnel {
        vpn::parse(&format!(
            "[Interface]\nPrivateKey = {KEY_A}\nAddress = 10.64.1.2/32\nDNS = 10.64.0.1\n\
             [Peer]\nPublicKey = {KEY_B}\nAllowedIPs = 0.0.0.0/0\nEndpoint = 185.65.135.3:51820\n"
        ))
        .unwrap()
    }

    fn choices(profile: Profile, vpn: VpnChoice) -> Choices {
        Choices { profile, dns: Some(Resolver::Quad9), vpn, virustotal: false }
    }

    fn import(kill_switch: bool) -> VpnChoice {
        VpnChoice::Import {
            provider: "Mullvad VPN".into(),
            file: "/media/usb/mullvad.conf".into(),
            tunnel: tunnel(),
            kill_switch,
        }
    }

    fn writes(p: &Plan, name: &str) -> bool {
        p.changes.iter().any(|c| matches!(c, Change::Write { path, .. } if path.ends_with(name)))
    }

    fn removes(p: &Plan, name: &str) -> bool {
        p.changes.iter().any(|c| matches!(c, Change::Remove { path } if path.ends_with(name)))
    }

    #[test]
    fn chik_gets_the_kill_switch_even_when_the_box_was_unticked() {
        let p = plan(&choices(Profile::Chik, import(false)));
        assert!(writes(&p, vpn::KILL_SWITCH_TABLE), "mandatory on Chik");
    }

    #[test]
    fn snek_gets_it_when_asked_and_loses_it_when_not() {
        assert!(writes(&plan(&choices(Profile::Snek, import(true))), vpn::KILL_SWITCH_TABLE));
        let off = plan(&choices(Profile::Snek, import(false)));
        assert!(removes(&off, vpn::KILL_SWITCH_TABLE), "a previous kill switch must not linger");
        assert!(writes(&off, vpn::ENDPOINT_RULES), "the tunnel still needs its endpoint");
    }

    #[test]
    fn keeping_the_vpn_touches_none_of_its_files() {
        let p = plan(&choices(Profile::Chik, VpnChoice::Keep));
        for name in [vpn::ENDPOINT_RULES, vpn::KILL_SWITCH_TABLE] {
            assert!(!writes(&p, name) && !removes(&p, name), "{name} was touched");
        }
        assert!(!p.commands.iter().any(|c| c.contains("nmcli connection")));
    }

    #[test]
    fn no_vpn_removes_the_connection_and_both_files() {
        let p = plan(&choices(Profile::Snek, VpnChoice::None));
        assert!(removes(&p, vpn::ENDPOINT_RULES) && removes(&p, vpn::KILL_SWITCH_TABLE));
        assert!(p.commands.iter().any(|c| c.starts_with("nmcli connection delete grt-vpn")));
    }

    #[test]
    fn no_resolver_chosen_touches_no_resolver_file() {
        let mut c = choices(Profile::Chik, VpnChoice::Keep);
        c.dns = None;
        let p = plan(&c);
        for name in [dns::RESOLVED_CONF, dns::NM_CONF, dns::RULE_FILE] {
            assert!(!writes(&p, name) && !removes(&p, name), "{name} was touched");
        }
        assert!(!p.commands.iter().any(|c| c.contains("systemd-resolved")));
    }

    #[test]
    fn an_encrypted_resolver_clears_what_the_links_taught_resolved() {
        let p = plan(&choices(Profile::Chik, VpnChoice::Keep));
        let at = |s: &str| p.commands.iter().position(|c| c.starts_with(s)).unwrap();
        assert!(at("nmcli general reload") < at(REVERT_LINKS), "only after NetworkManager has let go");
        let mut c = choices(Profile::Chik, VpnChoice::Keep);
        c.dns = Some(Resolver::Vpn);
        assert!(!plan(&c).commands.iter().any(|x| x == REVERT_LINKS),
                "the tunnel's resolver arrives through the link");
    }

    #[test]
    fn the_firewall_is_reloaded_before_anything_uses_it() {
        let p = plan(&choices(Profile::Chik, import(true)));
        let at = |s: &str| p.commands.iter().position(|c| c.starts_with(s)).unwrap();
        assert!(at("nft -f") < at("systemctl restart systemd-resolved"));
        assert!(at("nft -f") < at("nmcli connection up"));
        assert_eq!(at(KEEP_BLOCKS), at("nft -f") + 1, "GRT Sentry's table is flushed with the rest");
    }

    #[test]
    fn the_private_key_is_copied_not_carried() {
        let p = plan(&choices(Profile::Chik, import(true)));
        for c in &p.changes {
            if let Change::Write { body, .. } = c {
                assert!(!body.contains(KEY_A));
            }
        }
        for line in describe(&p) {
            assert!(!line.contains(KEY_A), "{line}");
        }
        assert!(p.changes.iter().any(|c| matches!(c, Change::CopySecret { .. })));
    }

    #[test]
    fn the_secret_copy_is_created_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("grt-net-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("in.conf");
        std::fs::write(&src, "secret").unwrap();
        let dst = dir.join("sub/out.conf");
        copy_secret(&src, dst.to_str().unwrap()).unwrap();
        let mode = std::fs::metadata(&dst).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dmode = std::fs::metadata(dst.parent().unwrap()).unwrap().permissions().mode() & 0o777;
        assert_eq!(dmode, 0o700);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_was_written_is_what_the_next_window_opens_on() {
        let root = std::env::temp_dir().join(format!("grt-cur-{}", std::process::id()));
        let p = plan(&Choices {
            profile: Profile::Chik,
            dns: Some(Resolver::Mullvad),
            vpn: import(true),
            virustotal: true,
        });
        for c in &p.changes {
            if let Change::Write { path, body, mode } = c {
                write(root.join(path.trim_start_matches('/')).to_str().unwrap(), body, *mode).unwrap();
            }
        }
        let cur = current_in(&root, Profile::Chik);
        assert_eq!(cur.dns, Some(Resolver::Mullvad));
        assert_eq!(cur.vpn_provider.as_deref(), Some("Mullvad VPN"));
        assert!(cur.kill_switch);
        assert!(cur.virustotal);
        std::fs::remove_dir_all(&root).ok();
    }
}
