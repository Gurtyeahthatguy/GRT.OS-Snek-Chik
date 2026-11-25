// SPDX-License-Identifier: MIT
//! Name resolution: who answers this machine's DNS questions, and how.
//!
//! systemd-resolved is the only thing on these systems that talks DNS to the
//! network. Every program asks it, at 127.0.0.53, and the firewall lets no other
//! process send a DNS query anywhere: the rule names resolved's own user. That is
//! what makes a choice made here a fact about the machine rather than a setting a
//! program can ignore.
//!
//! A resolver choice writes three files, and only these three:
//!
//!   /etc/systemd/resolved.conf.d/50-grt-dns.conf    which servers, and DoT
//!   /etc/NetworkManager/conf.d/50-grt-dns.conf      whether NetworkManager
//!                                                   hands resolved the
//!                                                   network's own servers
//!   /etc/nftables.d/20-dns-output.nft               where resolved may send
//!                                                   its questions
//!
//! An encrypted resolver means DNS over TLS on port 853, with the server's
//! certificate checked against its name. That check is the difference between
//! encrypted and private: TLS to whoever answers on 9.9.9.9 is encryption to
//! anyone who can intercept 9.9.9.9.

use crate::firewall::Profile;
use std::fmt::Write as _;
use std::net::IpAddr;

pub const RESOLVED_CONF: &str = "/etc/systemd/resolved.conf.d/50-grt-dns.conf";
pub const NM_CONF: &str = "/etc/NetworkManager/conf.d/50-grt-dns.conf";
pub const RULE_FILE: &str = "20-dns-output.nft";

/// The user systemd-resolved runs as, which the firewall rules name.
pub const RESOLVED_USER: &str = "systemd-resolve";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolver {
    /// Whatever the network hands out over DHCP, in plaintext on port 53.
    /// Snek only: Chik puts nothing on the wire in plaintext.
    Network,
    /// The VPN provider's resolver, reached inside the tunnel. Plaintext DNS,
    /// but only ever on the tunnel interface, which encrypts it; with no tunnel
    /// up, nothing resolves.
    Vpn,
    Quad9,
    Mullvad,
    Cloudflare,
    /// Addresses and the name their certificate must carry, as typed.
    Custom { addrs: Vec<IpAddr>, tls_name: String },
}

/// What protects the questions on their way out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protection {
    /// Readable by anyone on the network.
    None,
    /// DNS over TLS, certificate checked.
    Tls,
    /// Inside the VPN tunnel.
    Tunnel,
}

impl Resolver {
    /// Every choice the window can show, in the order it shows them.
    pub fn all() -> Vec<Resolver> {
        vec![
            Resolver::Quad9,
            Resolver::Mullvad,
            Resolver::Cloudflare,
            Resolver::Vpn,
            Resolver::Network,
        ]
    }

    pub fn id(&self) -> &'static str {
        match self {
            Resolver::Network => "network",
            Resolver::Vpn => "vpn",
            Resolver::Quad9 => "quad9",
            Resolver::Mullvad => "mullvad",
            Resolver::Cloudflare => "cloudflare",
            Resolver::Custom { .. } => "custom",
        }
    }

    /// The choice an id names. `custom` needs its addresses and is built with
    /// `custom`, not here.
    pub fn from_id(id: &str) -> Option<Resolver> {
        Resolver::all().into_iter().find(|r| r.id() == id)
    }

    /// A custom DoT resolver from "ADDR#NAME", the notation resolved itself
    /// uses: the address to connect to, and the name its certificate must
    /// carry. Several are separated by spaces and must share the name.
    pub fn custom(spec: &str) -> Result<Resolver, String> {
        let mut addrs = Vec::new();
        let mut name: Option<String> = None;
        for part in spec.split_whitespace() {
            let (a, n) = part
                .split_once('#')
                .ok_or_else(|| format!("'{part}' has no #name: the certificate has to be checked against something"))?;
            let ip: IpAddr = a
                .trim_matches(|c| c == '[' || c == ']')
                .parse()
                .map_err(|_| format!("'{a}' is not an IP address"))?;
            if !valid_dns_name(n) {
                return Err(format!("'{n}' is not a host name"));
            }
            if name.as_deref().is_some_and(|x| x != n) {
                return Err("every address must carry the same name".into());
            }
            name = Some(n.to_string());
            addrs.push(ip);
        }
        match name {
            Some(tls_name) if !addrs.is_empty() => Ok(Resolver::Custom { addrs, tls_name }),
            _ => Err("no address given".into()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Resolver::Network => "The network's own resolver (DHCP)".into(),
            Resolver::Vpn => "The VPN's resolver, inside the tunnel".into(),
            Resolver::Quad9 => "Quad9".into(),
            Resolver::Mullvad => "Mullvad DNS".into(),
            Resolver::Cloudflare => "Cloudflare".into(),
            Resolver::Custom { tls_name, .. } => format!("{tls_name} (your own)"),
        }
    }

    /// Who runs it and what they say they keep, in one line. A claim is
    /// written as a claim.
    pub fn note(&self) -> &'static str {
        match self {
            Resolver::Network => "Plaintext on port 53: anyone on the same network can read every name this machine looks up, and the network can answer whatever it likes. With a VPN up, the VPN's resolver is used instead, inside the tunnel.",
            Resolver::Vpn => "Your VPN provider's resolver, reached only through the tunnel. With the VPN down, no name resolves at all — which is the point.",
            Resolver::Quad9 => "Swiss foundation. Says it keeps no IP addresses, and blocks domains known to serve malware. DNS over TLS to dns.quad9.net.",
            Resolver::Mullvad => "The Swedish VPN company. Says it keeps no logs, and needs no account. DNS over TLS to dns.mullvad.net.",
            Resolver::Cloudflare => "US company. Says it deletes its logs within 25 hours and has had that audited. DNS over TLS to cloudflare-dns.com.",
            Resolver::Custom { .. } => "A resolver you trust, over TLS, its certificate checked against the name you gave.",
        }
    }

    pub fn protection(&self) -> Protection {
        match self {
            Resolver::Network => Protection::None,
            Resolver::Vpn => Protection::Tunnel,
            _ => Protection::Tls,
        }
    }

    /// Chik has no plaintext DNS on the wire, so it does not offer the
    /// network's resolver. Everything else is offered on both.
    pub fn offered_on(&self, profile: Profile) -> bool {
        !(profile == Profile::Chik && *self == Resolver::Network)
    }

    /// The DoT servers and the name each one's certificate must carry. Empty
    /// for the two choices that are not DoT.
    pub fn servers(&self) -> Vec<(IpAddr, String)> {
        let named = |name: &str, addrs: &[&str]| -> Vec<(IpAddr, String)> {
            addrs
                .iter()
                .map(|a| (a.parse().expect("a literal address"), name.to_string()))
                .collect()
        };
        match self {
            Resolver::Network | Resolver::Vpn => vec![],
            Resolver::Quad9 => named(
                "dns.quad9.net",
                &["9.9.9.9", "149.112.112.112", "2620:fe::fe", "2620:fe::9"],
            ),
            Resolver::Mullvad => named("dns.mullvad.net", &["194.242.2.2", "2a07:e340::2"]),
            Resolver::Cloudflare => named(
                "cloudflare-dns.com",
                &["1.1.1.1", "1.0.0.1", "2606:4700:4700::1111", "2606:4700:4700::1001"],
            ),
            Resolver::Custom { addrs, tls_name } => {
                addrs.iter().map(|a| (*a, tls_name.clone())).collect()
            }
        }
    }
}

fn valid_dns_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 253
        && n.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
}

/// resolved's drop-in for this choice, or None when the choice is resolved's
/// own default — the servers NetworkManager hands it — and the file should not
/// exist at all.
pub fn resolved_conf(r: &Resolver) -> Option<String> {
    let mut o = String::new();
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# Written by the installer. Resolver: {}", r.label()).unwrap();
    match r.protection() {
        Protection::Tls => {
            let servers: Vec<String> = r
                .servers()
                .iter()
                .map(|(ip, name)| match ip {
                    IpAddr::V4(v4) => format!("{v4}#{name}"),
                    IpAddr::V6(v6) => format!("[{v6}]#{name}"),
                })
                .collect();
            writeln!(o, "#").unwrap();
            writeln!(o, "# DNS over TLS, and nothing else: DNSOverTLS=yes refuses to fall back to").unwrap();
            writeln!(o, "# plaintext when TLS fails, where \"opportunistic\" would quietly do exactly").unwrap();
            writeln!(o, "# that for anyone able to make TLS fail. The name after each # is what the").unwrap();
            writeln!(o, "# server's certificate must say. ~. sends every name to these servers.").unwrap();
            writeln!(o, "[Resolve]").unwrap();
            writeln!(o, "DNS={}", servers.join(" ")).unwrap();
            writeln!(o, "DNSOverTLS=yes").unwrap();
            writeln!(o, "Domains=~.").unwrap();
            Some(o)
        }
        // The VPN's resolver and the network's both come from NetworkManager,
        // per connection, which is resolved's default and needs no drop-in.
        Protection::Tunnel | Protection::None => None,
    }
}

/// NetworkManager's drop-in for this choice.
///
/// For a DoT resolver NetworkManager is told to keep its DNS to itself: the
/// network's servers never reach resolved, so there is nothing for a query to
/// go to except the servers above. Otherwise it hands resolved what each
/// connection says, which for the VPN means the tunnel's resolver — the VPN
/// connection's negative priority keeps every other connection's out.
pub fn networkmanager_conf(r: &Resolver) -> String {
    let mut o = String::new();
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# Written by the installer. Resolver: {}", r.label()).unwrap();
    writeln!(o, "[main]").unwrap();
    match r.protection() {
        Protection::Tls => {
            writeln!(o, "# The resolver is fixed in resolved; the network's servers are not used.").unwrap();
            writeln!(o, "# dns=none alone only keeps them out of resolv.conf: NetworkManager still").unwrap();
            writeln!(o, "# hands them to resolved unless systemd-resolved=false says otherwise.").unwrap();
            writeln!(o, "dns=none").unwrap();
            writeln!(o, "systemd-resolved=false").unwrap();
        }
        _ => {
            writeln!(o, "# Each connection's own servers, handed to systemd-resolved. Said in so").unwrap();
            writeln!(o, "# many words: Chik's base configuration turns the handing over off.").unwrap();
            writeln!(o, "dns=systemd-resolved").unwrap();
            writeln!(o, "systemd-resolved=true").unwrap();
        }
    }
    o
}

/// The firewall exception for this choice: where resolved — and only resolved
/// — may send DNS. Every other process asks resolved at 127.0.0.53, on the
/// loopback, which the base ruleset allows.
pub fn firewall_rules(r: &Resolver) -> String {
    let mut o = String::new();
    let u = RESOLVED_USER;
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# Written by the installer. Resolver: {}", r.label()).unwrap();
    writeln!(o, "#").unwrap();
    writeln!(o, "# Only systemd-resolved may send DNS anywhere. A program that tries to ask").unwrap();
    writeln!(o, "# a server of its own choosing is refused here, and logged.").unwrap();
    match r.protection() {
        Protection::None => {
            writeln!(o, "#").unwrap();
            writeln!(o, "# Plaintext on port 53, to whatever address DHCP supplies. Every name this").unwrap();
            writeln!(o, "# machine looks up is readable by the network it is on.").unwrap();
            writeln!(o, "meta skuid \"{u}\" udp dport 53 accept").unwrap();
            writeln!(o, "meta skuid \"{u}\" tcp dport 53 accept").unwrap();
        }
        Protection::Tunnel => {
            writeln!(o, "#").unwrap();
            writeln!(o, "# Port 53, but only into the tunnel. With the VPN down there is no grt-vpn").unwrap();
            writeln!(o, "# interface, and no name resolves.").unwrap();
            writeln!(o, "meta skuid \"{u}\" oifname \"grt-vpn\" udp dport 53 accept").unwrap();
            writeln!(o, "meta skuid \"{u}\" oifname \"grt-vpn\" tcp dport 53 accept").unwrap();
        }
        Protection::Tls => {
            let servers = r.servers();
            let v4: Vec<String> = servers
                .iter()
                .filter(|(a, _)| a.is_ipv4())
                .map(|(a, _)| a.to_string())
                .collect();
            let v6: Vec<String> = servers
                .iter()
                .filter(|(a, _)| a.is_ipv6())
                .map(|(a, _)| a.to_string())
                .collect();
            writeln!(o, "#").unwrap();
            writeln!(o, "# DNS over TLS to these addresses alone. No port 53 at all.").unwrap();
            if !v4.is_empty() {
                writeln!(o, "meta skuid \"{u}\" ip daddr {{ {} }} tcp dport 853 accept", v4.join(", ")).unwrap();
            }
            if !v6.is_empty() {
                writeln!(o, "meta skuid \"{u}\" ip6 daddr {{ {} }} tcp dport 853 accept", v6.join(", ")).unwrap();
            }
        }
    }
    o
}

/// Which resolver an existing resolved drop-in describes, so the window opens
/// on the choice already made instead of on a default that would undo it.
///
/// None means nothing has been chosen, which on Chik means nothing resolves —
/// and stays so. Picking a resolver for someone who has not picked one is a
/// default with a privacy cost, exactly what the installer's rules forbid: it
/// decides who sees every name they look up.
pub fn current(resolved_dropin: Option<&str>, nm_dropin: Option<&str>, profile: Profile) -> Option<Resolver> {
    if let Some(text) = resolved_dropin {
        for r in [Resolver::Quad9, Resolver::Mullvad, Resolver::Cloudflare] {
            if text.contains(&format!("Resolver: {}", r.label())) {
                return Some(r);
            }
        }
        if let Some(line) = text.lines().find(|l| l.starts_with("DNS=")) {
            let spec = line.trim_start_matches("DNS=");
            if let Ok(r) = Resolver::custom(spec) {
                return Some(r);
            }
        }
    }
    if nm_dropin.is_some_and(|t| t.contains(&format!("Resolver: {}", Resolver::Vpn.label()))) {
        return Some(Resolver::Vpn);
    }
    // Nothing chosen yet. Snek starts with the network's resolver, which is
    // what its image ships; Chik starts with none.
    match profile {
        Profile::Snek => Some(Resolver::Network),
        Profile::Chik => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encrypted_choice_is_dot_with_the_name_checked_and_no_fallback() {
        let c = resolved_conf(&Resolver::Quad9).expect("a drop-in");
        assert!(c.contains("DNSOverTLS=yes"), "strict, not opportunistic");
        assert!(c.contains("9.9.9.9#dns.quad9.net"), "the certificate name travels with the address");
        assert!(c.contains("[2620:fe::fe]#dns.quad9.net"), "IPv6 in brackets, as resolved wants it");
        assert!(c.contains("Domains=~."), "every name, not only the ones no link claims");
        let nm = networkmanager_conf(&Resolver::Quad9);
        assert!(nm.contains("dns=none"), "the network's servers must not reach resolv.conf");
        assert!(nm.contains("systemd-resolved=false"),
                "nor resolved: dns=none alone still hands them over, measured on beta 5");
    }

    #[test]
    fn the_firewall_lets_only_resolved_out_and_only_to_the_chosen_servers() {
        let f = firewall_rules(&Resolver::Mullvad);
        assert!(f.contains("meta skuid \"systemd-resolve\" ip daddr { 194.242.2.2 } tcp dport 853 accept"));
        assert!(f.contains("ip6 daddr { 2a07:e340::2 }"));
        assert!(!f.contains("dport 53 "), "no plaintext port at all: {f}");
        for line in f.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            assert!(line.contains("meta skuid \"systemd-resolve\""), "a rule any process could use: {line}");
        }
    }

    #[test]
    fn the_vpn_resolver_is_reachable_only_through_the_tunnel() {
        let f = firewall_rules(&Resolver::Vpn);
        for line in f.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
            assert!(line.contains("oifname \"grt-vpn\""), "{line}");
        }
        assert!(resolved_conf(&Resolver::Vpn).is_none());
        assert!(networkmanager_conf(&Resolver::Vpn).contains("dns=systemd-resolved"));
        assert!(networkmanager_conf(&Resolver::Vpn).contains("systemd-resolved=true"),
                "Chik's base file says false; the tunnel's resolver needs it on");
    }

    #[test]
    fn the_network_resolver_is_plaintext_says_so_and_is_not_offered_on_chik() {
        let f = firewall_rules(&Resolver::Network);
        assert!(f.contains("udp dport 53"));
        assert!(f.contains("readable by the network"));
        assert!(!Resolver::Network.offered_on(Profile::Chik));
        assert!(Resolver::Network.offered_on(Profile::Snek));
        assert!(Resolver::Quad9.offered_on(Profile::Chik));
    }

    #[test]
    fn a_custom_resolver_needs_an_address_and_a_name() {
        let r = Resolver::custom("9.9.9.9#dns.quad9.net [2620:fe::fe]#dns.quad9.net").unwrap();
        assert_eq!(r.servers().len(), 2);
        assert!(Resolver::custom("9.9.9.9").is_err(), "no name, no certificate check");
        assert!(Resolver::custom("dns.quad9.net#dns.quad9.net").is_err(), "an address, not a name");
        assert!(Resolver::custom("9.9.9.9#a 1.1.1.1#b").is_err(), "one name for all");
        assert!(Resolver::custom("9.9.9.9#bad_name").is_err());
        // What the window types round-trips through the file it writes.
        let conf = resolved_conf(&r).unwrap();
        assert_eq!(current(Some(&conf), None, Profile::Chik), Some(r));
    }

    #[test]
    fn the_window_opens_on_what_is_already_configured() {
        let conf = resolved_conf(&Resolver::Cloudflare).unwrap();
        assert_eq!(current(Some(&conf), None, Profile::Snek), Some(Resolver::Cloudflare));
        let nm = networkmanager_conf(&Resolver::Vpn);
        assert_eq!(current(None, Some(&nm), Profile::Chik), Some(Resolver::Vpn));
        assert_eq!(current(None, None, Profile::Snek), Some(Resolver::Network));
        // Chik with nothing configured has nothing chosen, and nothing is
        // chosen for it.
        assert_eq!(current(None, None, Profile::Chik), None);
    }
}
