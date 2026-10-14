// SPDX-License-Identifier: MIT
//! The firewall exceptions the installer writes.
//!
//! /etc/nftables.conf denies in both directions and includes
//! /etc/nftables.d/*-output.nft. One file per reason, so that listing that
//! directory is an honest answer to "what may this machine talk to, and why" —
//! which is the whole point of keeping them separate rather than appending to
//! one ruleset.
//!
//! Until the installer writes these, choosing a resolver or a VPN changes
//! nothing at all: the image ships only the base file.

use std::fmt::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dns {
    /// Whatever DHCP hands out. Plaintext on port 53, visible to the network.
    SystemDefault,
    Quad9,
    Cloudflare,
    Mullvad,
    /// Addresses the person typed. Validated before it reaches here.
    Custom { name: String, addrs: Vec<String> },
}

impl Dns {
    pub fn label(&self) -> &str {
        match self {
            Dns::SystemDefault => "system default (DHCP)",
            Dns::Quad9 => "Quad9",
            Dns::Cloudflare => "Cloudflare",
            Dns::Mullvad => "Mullvad",
            Dns::Custom { name, .. } => name,
        }
    }

    /// The resolver's addresses. Empty for the system default, which is
    /// whatever the network says and cannot be pinned in advance.
    pub fn addrs(&self) -> Vec<&str> {
        match self {
            Dns::SystemDefault => vec![],
            Dns::Quad9 => vec!["9.9.9.9", "149.112.112.112"],
            Dns::Cloudflare => vec!["1.1.1.1", "1.0.0.1"],
            Dns::Mullvad => vec!["194.242.2.2"],
            Dns::Custom { addrs, .. } => addrs.iter().map(String::as_str).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vpn {
    None,
    /// endpoint host or address, and the UDP port the tunnel uses.
    Provider { name: String, endpoint: String, port: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Snek,
    Chik,
}

#[derive(Debug, Clone)]
pub struct Choices {
    pub profile: Profile,
    pub dns: Dns,
    pub vpn: Vpn,
    /// Sentry's VirusTotal lookups. Off unless the person turned them on.
    pub virustotal: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RuleFile {
    pub name: String,
    pub body: String,
}

/// A kill switch means: if the tunnel is not up, nothing leaves at all.
///
/// Mandatory on Chik. A VPN that silently leaks when it drops is worse than no
/// VPN, because the person believes they are covered — and Chik's entire
/// premise is that it does not make that kind of promise loosely.
pub fn kill_switch_required(profile: Profile) -> bool {
    profile == Profile::Chik
}

pub fn generate(c: &Choices) -> Vec<RuleFile> {
    let mut files = Vec::new();

    // ---- DNS ---------------------------------------------------------------
    let mut dns = String::new();
    writeln!(dns, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(dns, "# Written by the installer. Resolver: {}", c.dns.label()).unwrap();
    match &c.dns {
        Dns::SystemDefault => {
            writeln!(dns, "#").unwrap();
            writeln!(dns, "# Plaintext DNS on port 53, to whatever address DHCP supplies. Every").unwrap();
            writeln!(dns, "# name this machine looks up is readable by the network it is on.").unwrap();
            writeln!(dns, "udp dport 53 accept").unwrap();
            writeln!(dns, "tcp dport 53 accept").unwrap();
        }
        // Not reachable from the window today, and the comment it writes says
        // why. This used to claim that plaintext port 53 was not opened, and
        // 10-base-output.nft opens it for everything — and nothing in the image
        // speaks DNS over TLS, so choosing a resolver changed this file and not
        // how the machine resolves names. The rule is kept for when
        // systemd-resolved is in the image doing DoT and port 53 has moved out
        // of the base file; until then the window offers no resolver.
        _ => {
            let addrs = c.dns.addrs().join(", ");
            writeln!(dns, "#").unwrap();
            writeln!(dns, "# Allows DNS over TLS to this resolver. It does not, by itself, make the").unwrap();
            writeln!(dns, "# system use it: that needs a resolver speaking DoT, which this image").unwrap();
            writeln!(dns, "# does not have yet, and port 53 is still open in 10-base-output.nft.").unwrap();
            writeln!(dns, "ip daddr {{ {addrs} }} tcp dport 853 accept").unwrap();
        }
    }
    files.push(RuleFile { name: "20-dns-output.nft".into(), body: dns });

    // ---- VPN ---------------------------------------------------------------
    if let Vpn::Provider { name, endpoint, port } = &c.vpn {
        let mut v = String::new();
        writeln!(v, "# SPDX-License-Identifier: MIT").unwrap();
        writeln!(v, "# Written by the installer. VPN: {name}").unwrap();
        writeln!(v, "udp dport {port} ip daddr {endpoint} accept").unwrap();
        if kill_switch_required(c.profile) {
            writeln!(v, "#").unwrap();
            writeln!(v, "# Kill switch. Only the tunnel interface may carry anything else, so if").unwrap();
            writeln!(v, "# the tunnel is down nothing leaves. Mandatory on this system: a VPN").unwrap();
            writeln!(v, "# that leaks when it drops is worse than none, because the person").unwrap();
            writeln!(v, "# believes they are covered.").unwrap();
            writeln!(v, "oifname {{ \"wg*\", \"tun*\", \"proton*\" }} accept").unwrap();
            writeln!(v, "oifname != {{ \"wg*\", \"tun*\", \"proton*\", \"lo\" }} drop").unwrap();
        }
        files.push(RuleFile { name: "30-vpn-output.nft".into(), body: v });
    }

    // ---- Sentry's VirusTotal ----------------------------------------------
    if c.virustotal {
        let mut s = String::new();
        writeln!(s, "# SPDX-License-Identifier: MIT").unwrap();
        writeln!(s, "# Written by the installer because VirusTotal lookups were enabled.").unwrap();
        writeln!(s, "#").unwrap();
        writeln!(s, "# Delete this file and reload nftables to withdraw the permission; GRT").unwrap();
        writeln!(s, "# Sentry keeps working, without the lookups. 'declined' and 'cannot").unwrap();
        writeln!(s, "# reach it' are then the same state at the packet level, rather than a").unwrap();
        writeln!(s, "# setting the program could turn back on by itself.").unwrap();
        writeln!(s, "tcp dport 443 accept comment \"VirusTotal, for GRT Sentry\"").unwrap();
        files.push(RuleFile { name: "50-sentry-vt-output.nft".into(), body: s });
    }

    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(profile: Profile) -> Choices {
        Choices { profile, dns: Dns::Quad9, vpn: Vpn::None, virustotal: false }
    }

    #[test]
    fn a_chosen_resolver_file_allows_its_dot_port_and_says_what_it_does_not_do() {
        // It used to be called a_chosen_resolver_closes_plaintext_dns, which was
        // true of this file and false of the system: the base file opens 53.
        let f = generate(&base(Profile::Chik));
        let dns = &f[0].body;
        assert!(dns.contains("tcp dport 853"), "DNS over TLS");
        assert!(!dns.contains("dport 53"), "this file adds no plaintext rule of its own");
        assert!(dns.contains("9.9.9.9"));
        assert!(dns.contains("does not, by itself, make the"), "it must not claim more than it does");
    }

    #[test]
    fn the_system_default_is_plaintext_and_says_so() {
        let mut c = base(Profile::Snek);
        c.dns = Dns::SystemDefault;
        let dns = &generate(&c)[0].body;
        assert!(dns.contains("udp dport 53"));
        assert!(dns.contains("readable by the network"),
                "the file has to admit what it is doing");
    }

    #[test]
    fn chik_gets_a_kill_switch_and_snek_does_not() {
        let vpn = Vpn::Provider { name: "Mullvad".into(), endpoint: "1.2.3.4".into(), port: 51820 };

        let mut chik = base(Profile::Chik);
        chik.vpn = vpn.clone();
        let c = generate(&chik);
        let body = &c.iter().find(|f| f.name.starts_with("30-")).unwrap().body;
        assert!(body.contains("drop"), "Chik must not leak when the tunnel drops");

        let mut snek = base(Profile::Snek);
        snek.vpn = vpn;
        let s = generate(&snek);
        let body = &s.iter().find(|f| f.name.starts_with("30-")).unwrap().body;
        assert!(!body.contains("drop"));
    }

    #[test]
    fn no_vpn_file_when_no_vpn_was_chosen() {
        let f = generate(&base(Profile::Chik));
        assert!(f.iter().all(|x| !x.name.starts_with("30-")));
    }

    #[test]
    fn virustotal_is_absent_unless_it_was_turned_on() {
        assert!(generate(&base(Profile::Snek))
            .iter()
            .all(|f| !f.name.contains("sentry")));

        let mut c = base(Profile::Snek);
        c.virustotal = true;
        let f = generate(&c);
        let vt = f.iter().find(|f| f.name.contains("sentry")).expect("written");
        assert!(vt.body.contains("Delete this file"),
                "it has to say how to take the permission back");
    }

    /// Every file ends up included by /etc/nftables.conf, which globs
    /// *-output.nft. A name that does not match is a rule that is never loaded
    /// and never missed.
    #[test]
    fn every_file_is_one_the_ruleset_will_include() {
        let mut c = base(Profile::Chik);
        c.vpn = Vpn::Provider { name: "x".into(), endpoint: "1.1.1.1".into(), port: 51820 };
        c.virustotal = true;
        for f in generate(&c) {
            assert!(f.name.ends_with("-output.nft"), "{} would never load", f.name);
        }
    }
}
