// SPDX-License-Identifier: MIT
//! Installing onto a disk with no window: every answer given on the command line.
//!
//! It exists for two reasons. A test cannot click a button, and the engine in
//! `target` and `install` had never written to a disk until something could
//! drive it without one. And an installation that can be repeated exactly from
//! a command line is one that can be checked: the same flags, the same plan.
//!
//! It is the same engine the window uses — `target::plan` and `install::run` —
//! with the same refusals, the same order and the same secrets handling. Nothing
//! here decides anything the window does not.
//!
//! Like the window, it does nothing without being told to: without `--execute`
//! it prints the plan and runs none of it.

use crate::answer::Secret;
use crate::disk;
use crate::execute::Mode;
use crate::install::{self, Credentials, Outcome};
use crate::target::{self, Layout, BOOT_MIB, ESP_MIB};
use std::path::PathBuf;

#[derive(Debug, Default)]
pub struct Request {
    pub disk: String,
    pub user: String,
    pub hostname: String,
    /// A name under /usr/share/zoneinfo; empty means UTC.
    pub timezone: String,
    pub password_file: Option<PathBuf>,
    pub passphrase_file: Option<PathBuf>,
    pub encrypt: bool,
    pub discard: bool,
    pub execute: bool,
}

/// Reads a secret from a file, without its trailing newline.
///
/// A file, not an argument: an argument is readable in /proc by every process on
/// the machine for as long as the installer runs. And the newline is removed
/// because `echo secret > file` adds one, and cryptsetup would take it as part
/// of the passphrase — a disk locked with a passphrase nobody can type.
fn read_secret(path: &PathBuf) -> Result<String, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(s.strip_suffix('\n').unwrap_or(&s).to_string())
}

/// Runs the installation. Returns whether every step succeeded.
pub fn run(req: &Request) -> Result<bool, String> {
    if req.user.trim().is_empty() || req.hostname.trim().is_empty() {
        return Err("--user and --hostname are both required".into());
    }
    let disks = disk::probe();
    let Some(target_disk) = disks.iter().find(|d| d.path == req.disk) else {
        let seen: Vec<_> = disks.iter().map(|d| d.path.as_str()).collect();
        return Err(format!("{} is not a disk this machine has (it has: {})", req.disk, seen.join(", ")));
    };

    let password = match &req.password_file {
        Some(p) => read_secret(p)?,
        None => return Err("--password-file is required: the installed system asks for one".into()),
    };
    let passphrase = if req.encrypt {
        match &req.passphrase_file {
            Some(p) => Some(read_secret(p)?),
            None => return Err("--passphrase-file is required when encrypting".into()),
        }
    } else {
        None
    };

    // The window refuses these on its own pages.
    if password.is_empty() || password.contains('\n') {
        return Err("the password file must hold one line, and not an empty one".into());
    }
    if passphrase.as_deref().is_some_and(str::is_empty) {
        return Err("the passphrase file is empty".into());
    }

    let layout = Layout {
        disk: req.disk.clone(),
        encrypt: req.encrypt,
        esp_mib: ESP_MIB,
        boot_mib: BOOT_MIB,
        discard: req.discard,
        hostname: req.hostname.trim().to_string(),
        username: req.user.trim().to_string(),
        timezone: req.timezone.trim().to_string(),
        live_cmdline: target::live_cmdline(),
    };
    let steps = target::plan(&layout, target_disk).map_err(|e| e.to_string())?;

    let pass_secret = passphrase
        .as_deref()
        .map(|p| Secret::new("disk passphrase", "the LUKS header", "n/a", p));
    let pw_secret = Secret::new(
        &format!("password for {}", layout.username),
        "/etc/shadow on the installed system",
        "0640",
        &password,
    );
    let creds = Credentials {
        passphrase: pass_secret.as_ref(),
        password: &pw_secret,
        username: &layout.username,
    };

    let mode = if req.execute { Mode::Execute } else { Mode::DryRun };
    println!(
        "{} onto {} — {}",
        if req.execute { "Installing" } else { "Dry run: would install" },
        target_disk.path,
        target_disk.describe()
    );
    // One step at a time, printed as each one finishes, the way the window
    // shows them. The first version ran the whole plan and printed it at the
    // end, which during a several-minute rsync is indistinguishable from a hang.
    install::credentials_complete(&steps, &creds).map_err(|e| e.to_string())?;
    let mut ok = true;
    for step in &steps {
        if !ok {
            println!("not run    {}", step.line());
            continue;
        }
        match install::step_once(step, &layout, &creds, mode) {
            Outcome::Planned(l) => println!("would run  {l}"),
            Outcome::Done(l) => println!("ok         {l}"),
            Outcome::NotReached(l) => println!("not run    {l}"),
            Outcome::Failed { line, code, output } => {
                ok = false;
                println!("FAILED     {line}");
                if let Some(c) = code {
                    println!("           exit {c}");
                }
                for l in output.lines().take(8) {
                    println!("           {l}");
                }
            }
        }
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
    }
    Ok(ok)
}
