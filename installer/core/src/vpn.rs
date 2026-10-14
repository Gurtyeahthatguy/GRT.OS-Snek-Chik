// SPDX-License-Identifier: MIT
//! The VPN: a provider's WireGuard file, imported into NetworkManager, and the
//! firewall rules that go with it.
//!
//! Mullvad, Proton and nearly every other provider hand their customers a
//! WireGuard configuration file. NetworkManager speaks WireGuard itself, so the
//! file becomes a connection called grt-vpn — and its interface is grt-vpn too,
//! which is the name the firewall rules use.
//!
//! The kill switch is a table of its own, not rules in the main chain. That is
//! the whole difference between a kill switch and a comment that says "kill
//! switch": nftables stops at the first accept, and the main chain accepts
//! HTTPS a few lines in, so a drop added at its end — which is what this used to
//! write — was never reached by the traffic it existed to stop. A separate base
//! chain on the same hook at a lower priority sees every packet first, and a
//! drop there is final.

use crate::firewall::Profile;
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};

/// The connection and the interface. Fifteen characters at most for an
/// interface name; this is seven.
pub const CONNECTION: &str = "grt-vpn";
pub const ENDPOINT_RULES: &str = "30-vpn-output.nft";
pub const KILL_SWITCH_TABLE: &str = "31-vpn-killswitch-table.nft";
pub const NM_KEYFILE: &str = "/etc/NetworkManager/system-connections/grt-vpn.nmconnection";
/// Where the file is copied for nmcli to import: in RAM, root's alone, and
/// removed straight after. nmcli names the connection after the file.
pub const STAGING: &str = "/run/grt/grt-vpn.conf";

/// What a WireGuard file says, as far as this system needs to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tunnel {
    /// Where the encrypted packets go: the one destination allowed outside the
    /// tunnel while the kill switch is on.
    pub endpoints: Vec<SocketAddr>,
    /// The resolver the file names, used when the DNS choice is the VPN's.
    pub dns: Vec<IpAddr>,
    /// Whether every address goes through the tunnel. A file that sends only
    /// some networks through it is a different thing from a VPN, and the kill
    /// switch would cut off everything else.
    pub full_tunnel: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    NotWireGuard(String),
    NoPrivateKey,
    NoPeer,
    /// An endpoint given as a host name. The kill switch has to name an
    /// address before anything can resolve one, and a name resolved outside
    /// the tunnel is a DNS query that tells the network which VPN this is.
    EndpointNotAnAddress(String),
    NotFullTunnel,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotWireGuard(why) => write!(f, "this is not a WireGuard configuration file: {why}"),
            Refusal::NoPrivateKey => write!(f, "the file has no PrivateKey in its [Interface] section"),
            Refusal::NoPeer => write!(f, "the file has no [Peer] with a PublicKey and an Endpoint"),
            Refusal::EndpointNotAnAddress(e) => write!(
                f,
                "the endpoint {e} is a name, not an address. The kill switch has to allow one \
                 address before anything can be resolved; download the file again choosing an \
                 address, or replace the name with the server's address"
            ),
            Refusal::NotFullTunnel => write!(
                f,
                "the file sends only some addresses through the tunnel (AllowedIPs is not 0.0.0.0/0). \
                 With a kill switch, everything else would simply stop working"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// Reads a WireGuard configuration file without keeping anything secret from
/// it: the private key goes to NetworkManager, with the file, and never into a
/// value this returns.
pub fn parse(text: &str) -> Result<Tunnel, Refusal> {
    let mut section = String::new();
    let mut saw_interface = false;
    let mut private_key = false;
    let mut dns = Vec::new();
    let mut endpoints = Vec::new();
    let mut peers = 0;
    let mut peer_has_key = false;
    let mut all_v4 = false;

    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            match section.as_str() {
                "interface" => saw_interface = true,
                "peer" => {
                    peers += 1;
                    peer_has_key = false;
                }
                other => return Err(Refusal::NotWireGuard(format!("unknown section [{other}]"))),
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(Refusal::NotWireGuard(format!("'{line}' is not key = value")));
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        match (section.as_str(), k.as_str()) {
            ("interface", "privatekey") => private_key = is_wg_key(v),
            ("interface", "dns") => {
                for d in v.split(',') {
                    // DNS= may also list search domains; only addresses matter.
                    if let Ok(ip) = d.trim().parse() {
                        dns.push(ip);
                    }
                }
            }
            ("peer", "publickey") => peer_has_key = is_wg_key(v),
            ("peer", "endpoint") => {
                let ep: SocketAddr = v
                    .parse()
                    .map_err(|_| Refusal::EndpointNotAnAddress(v.to_string()))?;
                endpoints.push(ep);
            }
            ("peer", "allowedips") => {
                if v.split(',').any(|n| n.trim() == "0.0.0.0/0") {
                    all_v4 = true;
                }
            }
            ("", _) => return Err(Refusal::NotWireGuard("a setting before any section".into())),
            _ => {}
        }
    }

    if !saw_interface {
        return Err(Refusal::NotWireGuard("no [Interface] section".into()));
    }
    if !private_key {
        return Err(Refusal::NoPrivateKey);
    }
    if peers == 0 || endpoints.is_empty() || !peer_has_key {
        return Err(Refusal::NoPeer);
    }
    if !all_v4 {
        return Err(Refusal::NotFullTunnel);
    }
    Ok(Tunnel { endpoints, dns, full_tunnel: all_v4 })
}

/// A WireGuard key is 32 bytes, base64: 44 characters ending in '='.
fn is_wg_key(v: &str) -> bool {
    v.len() == 44
        && v.ends_with('=')
        && v[..43].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
}

/// The kill switch is required on Chik and on by default on Snek, where it can
/// be turned off. That is the design's sentence, and this is where it is kept.
pub fn kill_switch_required(profile: Profile) -> bool {
    profile == Profile::Chik
}

/// The endpoints, allowed out in the main chain. Without this the tunnel
/// cannot be built at all: the default-deny output policy refuses WireGuard's
/// UDP like anything else.
pub fn endpoint_rules(provider: &str, t: &Tunnel) -> String {
    let mut o = String::new();
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# Written by the installer. VPN: {provider}").unwrap();
    writeln!(o, "#").unwrap();
    writeln!(o, "# The tunnel's own packets, to the provider's server. Everything else that").unwrap();
    writeln!(o, "# leaves through the tunnel is held to the same rules as anything else.").unwrap();
    for ep in &t.endpoints {
        writeln!(o, "{}", endpoint_match(ep)).unwrap();
    }
    o
}

fn endpoint_match(ep: &SocketAddr) -> String {
    match ep.ip() {
        IpAddr::V4(a) => format!("ip daddr {a} udp dport {} accept", ep.port()),
        IpAddr::V6(a) => format!("ip6 daddr {a} udp dport {} accept", ep.port()),
    }
}

/// The kill switch: a table whose output chain runs before the main one and
/// drops everything that is not going into the tunnel, to the tunnel's server,
/// over the loopback, or onto the local network to get an address.
///
/// Connections already open are not let through either. A connection made
/// through the tunnel and still open when the tunnel drops would otherwise
/// carry on over the bare network, with its destination in the clear — the
/// main chain's first rule accepts anything established.
pub fn kill_switch_table(provider: &str, t: &Tunnel) -> String {
    let mut o = String::new();
    writeln!(o, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(o, "# Written by the installer. Kill switch for the VPN: {provider}").unwrap();
    writeln!(o, "#").unwrap();
    writeln!(o, "# If the tunnel is down, nothing leaves. This chain runs before the main").unwrap();
    writeln!(o, "# one (priority filter - 10) and its drop is final, so no exception").unwrap();
    writeln!(o, "# elsewhere in /etc/nftables.d can let traffic around the tunnel.").unwrap();
    writeln!(o, "# Delete this file and reload nftables to turn it off.").unwrap();
    writeln!(o, "table inet grt-killswitch {{").unwrap();
    writeln!(o, "\tchain output {{").unwrap();
    writeln!(o, "\t\ttype filter hook output priority filter - 10; policy drop;").unwrap();
    writeln!(o, "\t\toif lo accept").unwrap();
    writeln!(o, "\t\toifname \"{CONNECTION}\" accept").unwrap();
    for ep in &t.endpoints {
        writeln!(o, "\t\t{}", endpoint_match(ep)).unwrap();
    }
    writeln!(o, "\t\t# Getting an address on the network the tunnel runs over.").unwrap();
    writeln!(o, "\t\tudp sport 68 udp dport 67 accept").unwrap();
    writeln!(o, "\t\tudp sport 546 udp dport 547 accept").unwrap();
    writeln!(o, "\t\tip6 nexthdr icmpv6 icmpv6 type {{ nd-router-solicit, nd-neighbor-solicit, nd-neighbor-advert }} accept").unwrap();
    writeln!(o, "\t\tlimit rate 10/minute log prefix \"grt-killswitch: \" level info").unwrap();
    writeln!(o, "\t}}").unwrap();
    writeln!(o, "}}").unwrap();
    o
}

/// The commands that turn the staged file into the grt-vpn connection, in
/// order, for the summary and for running. The private key is in the file and
/// in NetworkManager's keyfile, mode 0600, root's; never in a command line.
pub fn import_commands() -> Vec<String> {
    vec![
        // A previous grt-vpn is replaced, not duplicated: nmcli would name the
        // second import grt-vpn too, and which one the firewall rules belong to
        // would be anybody's guess.
        format!("nmcli connection delete {CONNECTION} || true"),
        format!("nmcli connection import type wireguard file {STAGING}"),
        // Started at every boot, and with a negative DNS priority, so that when
        // the DNS choice is the VPN's resolver no other connection's server is
        // asked alongside it.
        format!(
            "nmcli connection modify {CONNECTION} connection.autoconnect yes \
             ipv4.dns-priority -50 ipv6.dns-priority -50"
        ),
        format!("rm -f {STAGING}"),
    ]
}

pub fn remove_commands() -> Vec<String> {
    vec![format!("nmcli connection delete {CONNECTION} || true")]
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "mGZSn8JgwHcOyE6EDGtUuMy1Q9lJbHeeRiGnBhPnzXI=";
    const KEY_B: &str = "xF4rWbMEhrQ1uh7Lkrc0ruB8Yw7sZVWEFsFP6FjLZH8=";

    fn mullvad_like() -> String {
        format!(
            "[Interface]\n# Device: Quick Fox\nPrivateKey = {KEY_A}\nAddress = 10.64.1.2/32,fc00:bbbb:bbbb:bb01::1:2/128\nDNS = 10.64.0.1\n\n\
             [Peer]\nPublicKey = {KEY_B}\nAllowedIPs = 0.0.0.0/0,::0/0\nEndpoint = 185.65.135.3:51820\n"
        )
    }

    #[test]
    fn a_providers_file_parses_and_nothing_secret_comes_back() {
        let t = parse(&mullvad_like()).expect("a Mullvad-shaped file");
        assert_eq!(t.endpoints, vec!["185.65.135.3:51820".parse().unwrap()]);
        assert_eq!(t.dns, vec!["10.64.0.1".parse::<IpAddr>().unwrap()]);
        assert!(t.full_tunnel);
        assert!(!format!("{t:?}").contains(KEY_A), "the private key must not be carried");
    }

    #[test]
    fn an_endpoint_by_name_is_refused_and_says_why() {
        let f = mullvad_like().replace("185.65.135.3:51820", "se-got-wg-001.relays.mullvad.net:51820");
        let e = parse(&f).unwrap_err();
        assert!(matches!(e, Refusal::EndpointNotAnAddress(_)));
        assert!(e.to_string().contains("a name, not an address"));
    }

    #[test]
    fn a_split_tunnel_is_refused() {
        let f = mullvad_like().replace("0.0.0.0/0,::0/0", "10.0.0.0/8");
        assert_eq!(parse(&f).unwrap_err(), Refusal::NotFullTunnel);
    }

    #[test]
    fn what_is_not_a_wireguard_file_is_refused() {
        assert!(matches!(parse("client\ndev tun\nremote 1.2.3.4 1194\n"), Err(Refusal::NotWireGuard(_))));
        assert_eq!(parse(&mullvad_like().replace(KEY_A, "short")).unwrap_err(), Refusal::NoPrivateKey);
        let no_peer = mullvad_like().split("[Peer]").next().unwrap().to_string();
        assert_eq!(parse(&no_peer).unwrap_err(), Refusal::NoPeer);
    }

    #[test]
    fn an_ipv6_endpoint_is_matched_as_ipv6() {
        let f = mullvad_like().replace("185.65.135.3:51820", "[2a03:1b20:1:f011::a01f]:51820");
        let t = parse(&f).unwrap();
        let r = endpoint_rules("Mullvad", &t);
        assert!(r.contains("ip6 daddr 2a03:1b20:1:f011::a01f udp dport 51820 accept"), "{r}");
    }

    /// The defect this module exists to fix: the old kill switch was two rules
    /// at the end of the main output chain, after the base file's accept for
    /// HTTPS. Measured by reading nftables' own semantics: the first accept
    /// wins, so those rules never saw a web request.
    #[test]
    fn the_kill_switch_is_its_own_chain_running_before_the_main_one() {
        let t = parse(&mullvad_like()).unwrap();
        let k = kill_switch_table("Mullvad", &t);
        assert!(k.contains("table inet grt-killswitch"));
        assert!(k.contains("hook output priority filter - 10; policy drop;"),
                "a lower priority than the main chain's, and drop as the policy");
        assert!(k.contains("oifname \"grt-vpn\" accept"));
        assert!(k.contains("ip daddr 185.65.135.3 udp dport 51820 accept"));
        assert!(!k.contains("established"),
                "connections made before the tunnel dropped must not carry on outside it");
        assert!(!k.contains("dport 443"), "no exception of any other kind");
    }

    #[test]
    fn the_rule_files_are_named_so_the_ruleset_includes_them() {
        assert!(ENDPOINT_RULES.ends_with("-output.nft"));
        assert!(KILL_SWITCH_TABLE.ends_with("-table.nft"));
    }

    #[test]
    fn the_key_never_reaches_a_command_line() {
        for c in import_commands() {
            assert!(!c.contains(KEY_A));
            assert!(!c.to_lowercase().contains("private-key"), "{c}");
        }
    }
}
