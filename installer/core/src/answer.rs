// SPDX-License-Identifier: MIT
//! What the installer records about an installation.
//!
//! /etc/grt-os/install.yaml exists so the system can explain itself later and
//! so an installation can be reproduced from a recorded set of answers.
//!
//! It is world-readable, and it must stay that way: a file that says what this
//! machine was told to do is only useful if the person on the machine can read
//! it. That is precisely why no secret may ever be written here. The file
//! records *that* a credential was supplied; the credential itself goes to the
//! program that needs it, with its own permissions.

use crate::dns::{Protection, Resolver};
use crate::firewall::Profile;
use std::fmt::Write as _;

/// A credential the person supplied during installation.
///
/// Holds the value so the installer can hand it to the program that needs it,
/// and deliberately gives no way to get it into the answer file: `render`
/// writes the destination and the fact, never the secret.
#[derive(Debug, Clone)]
pub struct Secret {
    pub id: String,
    /// Where the value goes, with its own mode. Not here.
    pub destination: String,
    pub mode: String,
    value: String,
}

impl Secret {
    pub fn new(id: &str, destination: &str, mode: &str, value: &str) -> Self {
        Self {
            id: id.into(),
            destination: destination.into(),
            mode: mode.into(),
            value: value.into(),
        }
    }

    /// Only for writing the value where it belongs.
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// Deliberately not Display or Serialize: the only way to print a Secret is
/// this, and it does not print the secret.
impl std::fmt::Display for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (set, stored in {})", self.id, self.destination)
    }
}

/// The VPN as the record states it: who, and whether the kill switch is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpnRecord {
    pub provider: String,
    pub kill_switch: bool,
}

#[derive(Debug, Clone)]
pub struct Answers {
    pub os_name: String,
    pub profile: Profile,
    /// None: no resolver chosen; nothing resolves.
    pub dns: Option<Resolver>,
    pub vpn: Option<VpnRecord>,
    /// Sentry's VirusTotal lookups.
    pub virustotal: bool,
    /// The browsers installed, by name, or empty.
    pub browsers: Vec<String>,
    pub proprietary_gpu_driver: bool,
    pub persistence: bool,
    /// Module ids the person chose.
    pub software: Vec<String>,
    pub secrets: Vec<Secret>,
}

fn yaml_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn render(a: &Answers) -> String {
    let mut o = String::new();
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# What this system was asked for at install time.").unwrap();
    writeln!(o, "#").unwrap();
    writeln!(o, "# No secret is recorded here, ever. Where a credential was given, this says").unwrap();
    writeln!(o, "# that it was given and where it went — never the value. The file is").unwrap();
    writeln!(o, "# world-readable on purpose: it is only useful if you can read it.").unwrap();
    writeln!(o).unwrap();
    writeln!(o, "os: {}", yaml_str(&a.os_name)).unwrap();
    writeln!(o, "profile: {}", a.profile.name()).unwrap();
    writeln!(o).unwrap();
    if a.browsers.is_empty() {
        writeln!(o, "browsers: []").unwrap();
    } else {
        writeln!(o, "browsers:").unwrap();
        for b in &a.browsers {
            writeln!(o, "  - {}", yaml_str(b)).unwrap();
        }
    }
    writeln!(o, "proprietary_gpu_driver: {}", a.proprietary_gpu_driver).unwrap();
    writeln!(o, "persistence: {}", a.persistence).unwrap();
    writeln!(o).unwrap();

    // `encrypted` says whether someone on the network can read the names, and
    // it is true for the tunnel only because the tunnel is: the VPN provider
    // still sees them, which `protection` makes plain.
    writeln!(o, "dns:").unwrap();
    match &a.dns {
        None => {
            writeln!(o, "  choice: none").unwrap();
            writeln!(o, "  resolver: null   # nothing resolves until one is chosen").unwrap();
        }
        Some(d) => {
            writeln!(o, "  choice: {}", d.id()).unwrap();
            writeln!(o, "  resolver: {}", yaml_str(&d.label())).unwrap();
            writeln!(o, "  protection: {}", match d.protection() {
                Protection::None => "none",
                Protection::Tls => "dns-over-tls",
                Protection::Tunnel => "vpn-tunnel",
            }).unwrap();
            writeln!(o, "  encrypted: {}", d.protection() != Protection::None).unwrap();
        }
    }
    writeln!(o).unwrap();

    writeln!(o, "vpn:").unwrap();
    match &a.vpn {
        None => writeln!(o, "  provider: null").unwrap(),
        Some(v) => {
            writeln!(o, "  provider: {}", yaml_str(&v.provider)).unwrap();
            writeln!(o, "  kill_switch: {}", v.kill_switch).unwrap();
        }
    }
    writeln!(o).unwrap();

    writeln!(o, "sentry:").unwrap();
    writeln!(o, "  virustotal: {}", a.virustotal).unwrap();
    writeln!(o).unwrap();

    writeln!(o, "software:").unwrap();
    if a.software.is_empty() {
        writeln!(o, "  []").unwrap();
    } else {
        for id in &a.software {
            writeln!(o, "  - {id}").unwrap();
        }
    }
    writeln!(o).unwrap();

    writeln!(o, "secrets_provided:").unwrap();
    if a.secrets.is_empty() {
        writeln!(o, "  []").unwrap();
    } else {
        for s in &a.secrets {
            writeln!(o, "  - id: {}", s.id).unwrap();
            writeln!(o, "    stored_in: {}", yaml_str(&s.destination)).unwrap();
            writeln!(o, "    mode: {}", yaml_str(&s.mode)).unwrap();
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef-this-is-the-secret";

    fn answers() -> Answers {
        Answers {
            os_name: "GRT Chik OS".into(),
            profile: Profile::Chik,
            dns: Some(Resolver::Quad9),
            vpn: Some(VpnRecord { provider: "Mullvad".into(), kill_switch: true }),
            virustotal: true,
            browsers: vec!["Firefox ESR".into(), "Tor Browser".into()],
            proprietary_gpu_driver: false,
            persistence: true,
            software: vec!["grt-read".into(), "grt-sentry".into()],
            secrets: vec![Secret::new(
                "virustotal_api_key",
                "~/.config/grt-sentry/config.toml",
                "0600",
                KEY,
            )],
        }
    }

    /// The one that matters. Everything else in this module is bookkeeping.
    #[test]
    fn a_secret_never_reaches_the_answer_file() {
        let out = render(&answers());
        assert!(!out.contains(KEY), "the answer file contains the key itself");
        assert!(out.contains("virustotal_api_key"), "but it records that one was given");
        assert!(out.contains("0600"), "and where it went");
    }

    #[test]
    fn printing_a_secret_does_not_print_it() {
        let s = Secret::new("k", "/tmp/x", "0600", KEY);
        let shown = format!("{s}");
        assert!(!shown.contains(KEY));
        assert!(shown.contains("set, stored in"));
    }

    #[test]
    fn the_file_records_what_was_chosen() {
        let out = render(&answers());
        for expected in ["profile: chik", "resolver: \"Quad9\"", "encrypted: true",
                         "choice: quad9", "protection: dns-over-tls",
                         "provider: \"Mullvad\"", "kill_switch: true",
                         "virustotal: true", "- grt-read", "persistence: true",
                         "- \"Tor Browser\""] {
            assert!(out.contains(expected), "missing from the answer file: {expected}");
        }
    }

    #[test]
    fn the_network_resolver_is_recorded_as_unencrypted() {
        let mut a = answers();
        a.dns = Some(Resolver::Network);
        let out = render(&a);
        assert!(out.contains("encrypted: false"));
        assert!(out.contains("protection: none"));
    }

    #[test]
    fn the_vpn_resolver_says_what_protects_it() {
        let mut a = answers();
        a.dns = Some(Resolver::Vpn);
        assert!(render(&a).contains("protection: vpn-tunnel"));
    }

    #[test]
    fn no_resolver_is_recorded_as_none_not_as_a_default() {
        let mut a = answers();
        a.dns = None;
        let out = render(&a);
        assert!(out.contains("choice: none"));
        assert!(!out.contains("encrypted: true"));
    }

    #[test]
    fn nothing_chosen_is_written_as_an_empty_list_not_omitted() {
        let mut a = answers();
        a.software.clear();
        a.secrets.clear();
        let out = render(&a);
        assert!(out.contains("software:\n  []"));
        assert!(out.contains("secrets_provided:\n  []"));
    }
}
