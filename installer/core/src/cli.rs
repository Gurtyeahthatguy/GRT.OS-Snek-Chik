// SPDX-License-Identifier: MIT
//! The network and software choices with no window: every answer a flag.
//!
//!   grt-software --dns quad9|mullvad|cloudflare|vpn|network
//!   grt-software --dns custom --dns-servers "ADDR#NAME [ADDR#NAME…]"
//!   grt-software --vpn-import FILE --vpn-provider mullvad|proton|wireguard
//!                [--kill-switch|--no-kill-switch]
//!   grt-software --vpn-remove
//!   grt-software --install ID[,ID…]
//!   … and --execute, without which nothing is changed and the plan is printed.
//!
//! It is the same plan the window shows and runs: `network::plan` and
//! `plan::plan`, the same refusals, the same order. It exists for the same two
//! reasons the unattended disk installation does — a test cannot click, and a
//! change that can be repeated from a command line can be checked — and for a
//! third: a system without a display still has a network to set up.

use crate::answer;
use crate::dns::Resolver;
use crate::execute::{self, Mode, Status};
use crate::firewall::Profile;
use crate::manifest::{Entry, Manifest};
use crate::network::{self, Choices, VpnChoice};
use crate::{plan, record, vpn};
use std::path::PathBuf;

#[derive(Debug, Default)]
pub struct Request {
    pub dns: Option<String>,
    pub dns_servers: Option<String>,
    pub vpn_import: Option<PathBuf>,
    pub vpn_provider: Option<String>,
    pub kill_switch: Option<bool>,
    pub vpn_remove: bool,
    pub virustotal: Option<bool>,
    pub install: Vec<String>,
    pub execute: bool,
}

impl Request {
    /// Whether any of these flags was given, which is what decides that the
    /// program runs this and not a window.
    pub fn any(&self) -> bool {
        self.dns.is_some() || self.vpn_import.is_some() || self.vpn_remove || self.virustotal.is_some()
            || !self.install.is_empty()
    }

    /// Takes the flags this module knows from the argument list, leaving the
    /// rest for the caller. Returns an error for a flag missing its value.
    pub fn take(args: &mut Vec<String>) -> Result<Request, String> {
        let mut r = Request::default();
        let mut rest = Vec::new();
        let mut it = std::mem::take(args).into_iter();
        while let Some(a) = it.next() {
            let mut value = |flag: &str| it.next().ok_or_else(|| format!("{flag} needs a value"));
            match a.as_str() {
                "--dns" => r.dns = Some(value("--dns")?),
                "--dns-servers" => r.dns_servers = Some(value("--dns-servers")?),
                "--vpn-import" => r.vpn_import = Some(value("--vpn-import")?.into()),
                "--vpn-provider" => r.vpn_provider = Some(value("--vpn-provider")?),
                "--kill-switch" => r.kill_switch = Some(true),
                "--no-kill-switch" => r.kill_switch = Some(false),
                "--vpn-remove" => r.vpn_remove = true,
                "--virustotal" => r.virustotal = Some(true),
                "--no-virustotal" => r.virustotal = Some(false),
                "--install" => r.install.extend(
                    value("--install")?.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from),
                ),
                _ => rest.push(a),
            }
        }
        *args = rest;
        Ok(r)
    }
}

/// The resolver a request names, or None to leave the resolver as it is.
fn resolver(req: &Request, profile: Profile) -> Result<Option<Resolver>, String> {
    let r = match req.dns.as_deref() {
        None => return Ok(None),
        Some("custom") => Resolver::custom(
            req.dns_servers.as_deref().ok_or("--dns custom needs --dns-servers \"ADDR#NAME …\"")?,
        )?,
        Some(id) => Resolver::from_id(id).ok_or_else(|| {
            format!("'{id}' is not a resolver: quad9, mullvad, cloudflare, vpn, network or custom")
        })?,
    };
    if !r.offered_on(profile) {
        return Err(format!(
            "{} is not offered on this system: it puts every name on the wire in plaintext",
            r.label()
        ));
    }
    Ok(Some(r))
}

pub fn run(req: &Request, profile: Profile, os_name: &str, manifest: &Manifest) -> Result<bool, String> {
    let current = network::current(profile);
    let dns = resolver(req, profile)?;

    let (vpn_choice, provider_entry): (VpnChoice, Option<&Entry>) = if req.vpn_remove {
        (VpnChoice::None, None)
    } else if let Some(file) = &req.vpn_import {
        let id = req.vpn_provider.as_deref().unwrap_or("wireguard");
        let entry = manifest
            .vpn_for_profile(profile.name())
            .find(|e| e.id == id)
            .ok_or_else(|| format!("'{id}' is not a VPN provider in the manifest"))?;
        if !entry.state.selectable() {
            return Err(format!("{} is not ready", entry.name));
        }
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let tunnel = vpn::parse(&text).map_err(|e| e.to_string())?;
        (
            VpnChoice::Import {
                provider: entry.name.clone(),
                file: file.clone(),
                tunnel,
                // On by default, on both systems; on Chik it cannot be off.
                kill_switch: req.kill_switch.unwrap_or(true),
            },
            Some(entry),
        )
    } else {
        (VpnChoice::Keep, None)
    };
    if req.kill_switch == Some(false) && vpn::kill_switch_required(profile) {
        println!("note: the kill switch cannot be turned off on this system; it stays on");
    }

    let choices = Choices { profile, dns: dns.clone(), vpn: vpn_choice.clone(), virustotal: req.virustotal.unwrap_or(current.virustotal) };
    let net = network::plan(&choices);

    // The programs: the ones asked for, and what the VPN needs to be checked.
    let mut entries: Vec<&Entry> = Vec::new();
    for id in &req.install {
        let e = manifest
            .for_profile(profile.name())
            .find(|e| &e.id == id)
            .ok_or_else(|| format!("'{id}' is not a program this system offers"))?;
        entries.push(e);
    }
    if let Some(p) = provider_entry {
        if !p.apt_packages().is_empty() {
            entries.push(p);
        }
    }
    let actions = if entries.is_empty() {
        Vec::new()
    } else {
        plan::plan(&entries).map_err(|e| e.to_string())?
    };

    println!("{os_name} — network and programs");
    println!();
    match (&dns, &current.dns) {
        (Some(d), _) => println!("Resolver: {}\n  {}", d.label(), d.note()),
        (None, Some(d)) => println!("Resolver: unchanged, {}", d.label()),
        (None, None) => println!("Resolver: none chosen; nothing resolves until one is"),
    }
    for line in network::describe(&net) {
        println!("  {line}");
    }
    for a in &actions {
        println!("  run    {}", a.command());
    }

    if !req.execute {
        println!();
        println!("Nothing was changed. Add --execute to do this.");
        return Ok(true);
    }

    println!();
    let mut ok = true;
    for (line, r) in network::apply(&net) {
        match r {
            Ok(()) => println!("ok         {line}"),
            Err(e) => {
                ok = false;
                println!("FAILED     {line}");
                if !e.is_empty() {
                    println!("           {e}");
                }
            }
        }
    }
    if !ok {
        println!("stopped here: nothing after this was run");
        return Ok(false);
    }
    match crate::record::remember_network(profile, manifest, req.vpn_import.as_deref()) {
        Ok(p) => println!("ok         remembered the network choice in {}", p.display()),
        Err(e) => println!("note       the network choice will not come back after a reboot: {e}"),
    }
    for o in execute::run(&actions, Mode::Execute) {
        let cmd = o.action.command();
        match o.status {
            Status::Succeeded | Status::Planned => println!("ok         {cmd}"),
            Status::SucceededUnconfined { profile, reason } => {
                println!("ok         {cmd}");
                println!("           NOTE {profile} is installed but not confined: {reason}");
            }
            Status::Failed { code, output } => {
                ok = false;
                println!("FAILED     {cmd} (exit {code:?})");
                for l in output.lines().take(6) {
                    println!("           {l}");
                }
            }
        }
    }

    // The record, from the machine as it now is.
    let answers = record::answers_now(os_name, profile, manifest);
    let installed = record::installed(manifest, profile.name());
    match record::write_answer_file(&answer::render(&answers)) {
        Ok(()) => println!("ok         wrote {}", record::ANSWER_FILE),
        Err(e) => println!("FAILED     {e}"),
    }
    if !installed.is_empty() {
        match record::remember_selection(&installed) {
            Ok(p) => println!("ok         remembered the programs in {}", p.display()),
            Err(e) => println!("note       the programs will not come back after a reboot: {e}"),
        }
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_flags_are_taken_and_the_rest_left() {
        let mut a = args(&["--dns", "quad9", "--gui", "--install", "clamav, keepassxc", "--execute"]);
        let r = Request::take(&mut a).unwrap();
        assert_eq!(r.dns.as_deref(), Some("quad9"));
        assert_eq!(r.install, vec!["clamav", "keepassxc"]);
        assert_eq!(a, args(&["--gui", "--execute"]), "--execute belongs to the caller too");
        assert!(r.any());
    }

    #[test]
    fn a_flag_without_its_value_is_an_error_not_a_guess() {
        let mut a = args(&["--vpn-import"]);
        assert!(Request::take(&mut a).is_err());
    }

    #[test]
    fn chik_refuses_the_plaintext_resolver() {
        let req = Request { dns: Some("network".into()), ..Default::default() };
        let e = resolver(&req, Profile::Chik).unwrap_err();
        assert!(e.contains("plaintext"));
        assert_eq!(resolver(&req, Profile::Snek).unwrap(), Some(Resolver::Network));
    }

    #[test]
    fn no_dns_flag_changes_no_resolver() {
        // Installing a program must not choose a resolver on anyone's behalf.
        assert_eq!(resolver(&Request::default(), Profile::Chik).unwrap(), None);
    }
}
