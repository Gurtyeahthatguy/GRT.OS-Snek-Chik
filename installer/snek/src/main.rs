// SPDX-License-Identifier: MIT
//! The GRT Snek OS software installer.
//!
//! A separate program from the other system's: it ships only in the GRT Snek OS
//! ISO and knows nothing about the other. The GTK4 front end replaces this
//! text one later; what is underneath — the manifest, the plan, the execution,
//! and the record of what was chosen — is the same either way.
//!
//! There are two front ends. The window is the one people see, and the text
//! one stays: an installer that only works with a display is an installer that
//! cannot be driven over a serial console or from a script, and both of those
//! are how this gets tested.
//!
//! The system boots with no GRT programs. This asks which ones are wanted, and
//! can be run again at any time from the menu. Everything it installs comes
//! from the pool on the medium, so it works offline behind a default-deny
//! firewall.

use grt_installer_core::{
    cli,
    execute::{self, Mode, Status},
    manifest::{Entry, Manifest},
    plan, record, Profile, MANIFEST_PATH,
};
use grt_installer_core::{disk, target};
use grt_installer_ui::{Branding, Options, Wizard};
use std::io::{BufRead, Write};

const PROFILE: &str = "snek";
const OS_NAME: &str = "GRT Snek OS";

/// Written into the home of whoever ran this, which is the only thing
/// encrypted persistence keeps. The list survives a reboot; the packages do
/// not, and are reinstalled from the pool at boot by grt-restore-software.service.
/// That way /usr stays amnesiac and the hardening is rebuilt from the ISO every
/// time. It lists everything installed, not only what was picked this time.
fn record_selection(manifest: &Manifest) {
    let installed = record::installed(manifest, PROFILE);
    match record::remember_selection(&installed) {
        Ok(path) => println!("\nRemembered in {}", path.display()),
        // Not fatal: the install already happened. Saying so is the point,
        // because the difference only shows up at the next boot.
        Err(e) => eprintln!("\nCould not record the selection ({e}); it will not come back after a reboot"),
    }
}

/// The window. Every refusal and every command in it comes from the core, which
/// is where the tests are; this only says which operating system is asking.
fn window(manifest: Manifest, options: Options) -> std::process::ExitCode {
    let wizard = Wizard::new(
        "org.grt.installer.snek",
        Branding {
            os_name: OS_NAME,
            profile: PROFILE,
            encrypt_by_default: false,
            offer_discard: true,
        },
        manifest,
        target::live_cmdline(),
        disk::probe(),
    );
    if wizard.run(options) == 0 {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

fn main() -> std::process::ExitCode {
    let mut path = MANIFEST_PATH.to_string();
    let mut text = false;
    let mut gui = false;
    let mut screenshot = None;
    let mut page = None;
    // The unattended installation: every answer on the command line, secrets in
    // files. Nothing runs without --execute. See grt_installer_core::unattended.
    let mut unattended = grt_installer_core::unattended::Request {
        encrypt: false,
        ..Default::default()
    };
    let mut install_to = false;
    let mut persistence = false;
    let mut nvidia: Option<String> = None;
    let mut mok_password_file: Option<std::path::PathBuf> = None;
    let mut without_card = false;
    // The network and software flags first: --dns, --vpn-import, --install.
    let mut rest: Vec<String> = std::env::args().skip(1).collect();
    let mut network = match cli::Request::take(&mut rest) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{OS_NAME}: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let mut args = rest.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--install-to" => {
                install_to = true;
                unattended.disk = args.next().unwrap_or_default();
            }
            "--persistence" => persistence = true,
            "--nvidia" => nvidia = Some(args.next().unwrap_or_default()),
            "--mok-password-file" => mok_password_file = args.next().map(Into::into),
            "--without-card" => without_card = true,
            "--user" => unattended.user = args.next().unwrap_or_default(),
            "--hostname" => unattended.hostname = args.next().unwrap_or_default(),
            "--timezone" => unattended.timezone = args.next().unwrap_or_default(),
            "--password-file" => unattended.password_file = args.next().map(Into::into),
            "--passphrase-file" => unattended.passphrase_file = args.next().map(Into::into),
            "--encrypt" => unattended.encrypt = true,
            "--no-encrypt" => unattended.encrypt = false,
            "--discard" => unattended.discard = true,
            "--execute" => unattended.execute = true,
            // --text is for a serial console or a script; --gui forces the
            // window even where there is no display, which is how a missing
            // libgtk-4 shows itself as an error instead of a silent fallback.
            "--text" => text = true,
            "--gui" => gui = true,
            "--screenshot" => screenshot = args.next(),
            "--page" => page = args.next(),
            "--help" | "-h" => {
                println!("usage: grt-software [--text|--gui] [--screenshot FILE [--page NAME]] [MANIFEST]");
                println!("       grt-software --install-to DISK --user NAME --hostname NAME [--timezone ZONE] --password-file FILE");
                println!("                    [--passphrase-file FILE] [--encrypt|--no-encrypt] [--discard] [--execute]");
                println!("       grt-software [--dns quad9|mullvad|cloudflare|vpn|network|custom [--dns-servers 'ADDR#NAME…']]");
                println!("                    [--vpn-import FILE [--vpn-provider ID] [--kill-switch|--no-kill-switch] | --vpn-remove]");
                println!("                    [--install ID[,ID…]] [--execute]");
                println!("       grt-software --persistence --passphrase-file FILE [--execute]");
                println!("       grt-software --nvidia detect|PACKAGE [--mok-password-file FILE] [--without-card] [--execute]");
                return std::process::ExitCode::SUCCESS;
            }
            other => path = other.to_string(),
        }
    }

    if persistence {
        let ok = grt_installer_core::persistence::run_cli(
            unattended.passphrase_file.as_deref(),
            unattended.execute,
        );
        return if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE };
    }

    if let Some(which) = nvidia {
        use grt_installer_core::nvidia;
        let driver = if which == "detect" { nvidia::Driver::Detect } else { nvidia::Driver::Named(which) };
        let live = std::fs::read_to_string("/proc/cmdline")
            .map(|c| c.split_whitespace().any(|w| w == "boot=live"))
            .unwrap_or(false);
        let ok = nvidia::run_cli(PROFILE, live, &driver, mok_password_file.as_deref(), without_card, unattended.execute);
        return if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE };
    }

    if install_to {
        return match grt_installer_core::unattended::run(&unattended) {
            Ok(true) => std::process::ExitCode::SUCCESS,
            Ok(false) => std::process::ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{OS_NAME}: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }

    let manifest = match Manifest::load(std::path::Path::new(&path)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{OS_NAME}: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    if network.any() {
        network.execute = unattended.execute;
        return match cli::run(&network, Profile::from_name(PROFILE), OS_NAME, &manifest) {
            Ok(true) => std::process::ExitCode::SUCCESS,
            Ok(false) => std::process::ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{OS_NAME}: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }

    let has_display =
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    if screenshot.is_some() || gui || (has_display && !text) {
        return window(manifest, Options { screenshot, page });
    }

    let entries: Vec<&Entry> = manifest.for_profile(PROFILE).collect();

    println!("{OS_NAME} — software");
    println!();
    println!("Nothing here is installed yet. Pick what you want; you can run this");
    println!("again later from the menu. Everything comes from this medium, so it");
    println!("works with no network.");
    println!();

    for (i, e) in entries.iter().enumerate() {
        if e.state.selectable() {
            println!("  {:>2}. {:<16} {}", i + 1, e.name, e.note);
        } else {
            // Red is not the only signal, and here there is no colour at all:
            // the marker and the words carry it.
            println!("   -- {:<16} {}  (not ready)", e.name, e.note);
        }
    }

    println!();
    print!("Numbers separated by spaces, 'all', or nothing to skip: ");
    let _ = std::io::stdout().flush();

    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        eprintln!("could not read a selection");
        return std::process::ExitCode::FAILURE;
    }
    let line = line.trim();

    let chosen: Vec<&Entry> = if line.is_empty() {
        Vec::new()
    } else if line.eq_ignore_ascii_case("all") {
        entries.iter().copied().filter(|e| e.state.selectable()).collect()
    } else {
        let mut picked = Vec::new();
        for tok in line.split_whitespace() {
            match tok.parse::<usize>() {
                Ok(n) if n >= 1 && n <= entries.len() => {
                    let e = entries[n - 1];
                    if e.state.selectable() {
                        picked.push(e);
                    } else {
                        eprintln!("{} is not ready and cannot be installed", e.name);
                        return std::process::ExitCode::FAILURE;
                    }
                }
                _ => {
                    eprintln!("'{tok}' is not one of the numbers above");
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
        picked
    };

    if chosen.is_empty() {
        println!("Nothing selected. Run this again whenever you want.");
        return std::process::ExitCode::SUCCESS;
    }

    let actions = match plan(&chosen) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("cannot plan: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    // The commands themselves, not a description of them. Nobody has to trust a
    // paraphrase of what is about to run as root.
    println!();
    println!("This will run:");
    for a in &actions {
        let net = if a.needs_network() { "   [needs network]" } else { "" };
        println!("  {}{}", a.command(), net);
    }

    let root = unsafe { libc_geteuid() } == 0;
    if !root {
        println!();
        println!("Not running as root, so nothing was changed. To install:");
        println!("  sudo {} {}", std::env::args().next().unwrap_or_default(), path);
        let _ = execute::run(&actions, Mode::DryRun);
        return std::process::ExitCode::SUCCESS;
    }

    print!("\nProceed? [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if !answer.trim().eq_ignore_ascii_case("y") {
        println!("Nothing was changed.");
        return std::process::ExitCode::SUCCESS;
    }

    println!();
    let outcomes = execute::run(&actions, Mode::Execute);
    let mut failed = false;
    for o in &outcomes {
        match &o.status {
            Status::Succeeded => println!("  ok      {}", o.action.command()),
            Status::SucceededUnconfined { profile, reason } => {
                println!("  ok      {}", o.action.command());
                // Said plainly rather than buried: believing a module is
                // confined when it is not is worth less than knowing it is not.
                println!("  NOTE    {profile} is installed but not confined");
                println!("          {reason}");
            }
            Status::Planned => println!("  planned {}", o.action.command()),
            Status::Failed { code, output } => {
                failed = true;
                println!("  FAILED  {}", o.action.command());
                if let Some(c) = code {
                    println!("          exit {c}");
                }
                for l in output.lines().take(6) {
                    println!("          {l}");
                }
            }
        }
    }

    if failed {
        println!();
        println!("Stopped at the first failure; nothing after it was attempted.");
        return std::process::ExitCode::FAILURE;
    }

    record_selection(&manifest);
    std::process::ExitCode::SUCCESS
}

// One extern rather than a dependency on the libc crate for a single call.
extern "C" {
    #[link_name = "geteuid"]
    fn libc_geteuid() -> u32;
}
