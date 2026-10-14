// SPDX-License-Identifier: MIT
//! The firewall exceptions the installer writes.
//!
//! /etc/nftables.conf denies in both directions and includes
//! /etc/nftables.d/*-output.nft into its output chain, and *-table.nft as
//! tables of their own. One file per reason, so that listing that directory is
//! an honest answer to "what may this machine talk to, and why" — which is the
//! whole point of keeping them separate rather than appending to one ruleset.
//!
//! The resolver's file is written by `dns`, the VPN's by `vpn`; `network` puts
//! them together. What is left here is what belongs to neither.

use std::fmt::Write as _;

pub const NFT_DIR: &str = "/etc/nftables.d";
pub const SENTRY_VT: &str = "50-sentry-vt-output.nft";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Snek,
    Chik,
}

impl Profile {
    pub fn from_name(name: &str) -> Profile {
        if name == "chik" {
            Profile::Chik
        } else {
            Profile::Snek
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Profile::Snek => "snek",
            Profile::Chik => "chik",
        }
    }
}

/// GRT Sentry's VirusTotal lookups, written only when they were turned on.
pub fn sentry_virustotal() -> String {
    let mut s = String::new();
    writeln!(s, "# SPDX-License-Identifier: MIT").unwrap();
    writeln!(s, "# Written by the installer because VirusTotal lookups were enabled.").unwrap();
    writeln!(s, "#").unwrap();
    writeln!(s, "# Delete this file and reload nftables to withdraw the permission; GRT").unwrap();
    writeln!(s, "# Sentry keeps working, without the lookups. 'declined' and 'cannot").unwrap();
    writeln!(s, "# reach it' are then the same state at the packet level, rather than a").unwrap();
    writeln!(s, "# setting the program could turn back on by itself.").unwrap();
    writeln!(s, "tcp dport 443 accept comment \"VirusTotal, for GRT Sentry\"").unwrap();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentry_file_says_how_to_take_the_permission_back() {
        assert!(sentry_virustotal().contains("Delete this file"));
        assert!(SENTRY_VT.ends_with("-output.nft"), "or the ruleset never includes it");
    }
}
