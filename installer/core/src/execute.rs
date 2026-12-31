// SPDX-License-Identifier: MIT
//! Running a plan.
//!
//! Separated from building it so that everything up to the moment of change can
//! be tested without changing anything, and so the summary screen has something
//! to show that is the same thing that will run.

use crate::plan::Action;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Print what would run and touch nothing. The default everywhere a default
    /// is possible.
    DryRun,
    Execute,
}

#[derive(Debug)]
pub struct Outcome {
    pub action: Action,
    pub status: Status,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Planned,
    Succeeded,
    /// Installed, but the AppArmor profile it ships is not confining it.
    ///
    /// Not a failure: the program is there and works. It is reported because
    /// the alternative is believing a module is confined when it is not, and
    /// that belief is worth less than no belief at all.
    SucceededUnconfined { profile: String, reason: String },
    Failed { code: Option<i32>, output: String },
}

/// Is `profile` loaded into the kernel in enforce mode?
///
/// Reads the kernel's own list rather than asking a tool. aa-status has changed
/// its flags between AppArmor 3 and 4 and reports "apparmor not present" with
/// exit code 0, so neither its output nor its exit status can be relied on.
fn profile_enforcing(profile: &str) -> Option<bool> {
    let text = std::fs::read_to_string("/sys/kernel/security/apparmor/profiles").ok()?;
    Some(enforcing_in(&text, profile))
}

/// The whole name, not its beginning: a child profile such as
/// "grt-bible//bwrap (enforce)" says nothing about "grt-bible" itself.
fn enforcing_in(list: &str, profile: &str) -> bool {
    let line = format!("{profile} (enforce)");
    list.lines().any(|l| l.trim() == line)
}

/// The GRT packages ship /etc/apparmor.d/usr.bin.<name>. If one is installed
/// and its profile is not enforcing, the confinement the release promises is
/// not in effect on this machine.
fn confinement_state(package: &str) -> Option<(String, String)> {
    let path = format!("/etc/apparmor.d/usr.bin.{package}");
    if !std::path::Path::new(&path).exists() {
        // No profile shipped: nothing was promised, nothing to check.
        return None;
    }
    match profile_enforcing(package) {
        Some(true) => None,
        Some(false) => Some((
            package.to_string(),
            "the profile is installed but not enforcing; run: apparmor_parser -r ".to_string()
                + &path,
        )),
        None => Some((
            package.to_string(),
            "AppArmor is not active in this kernel, so the profile does nothing".to_string(),
        )),
    }
}

/// Runs the actions in order, stopping at the first failure.
///
/// Stopping rather than continuing: a half-applied selection where the failure
/// scrolled past is worse than a clear stop, and the person can see which one
/// broke and decide.
pub fn run(actions: &[Action], mode: Mode) -> Vec<Outcome> {
    let mut outcomes = Vec::new();

    for action in actions {
        if mode == Mode::DryRun {
            outcomes.push(Outcome {
                action: action.clone(),
                status: Status::Planned,
            });
            continue;
        }

        let result = match action {
            Action::RefreshPool => Command::new("apt-get")
                .args([
                    "update",
                    "-o", "Dir::Etc::sourcelist=/etc/apt/sources.list.d/grt-local.list",
                    "-o", "Dir::Etc::sourceparts=/dev/null",
                    "-o", "APT::Get::List-Cleanup=0",
                ])
                .output(),
            Action::AptInstall { packages } => Command::new("apt-get")
                .args(["install", "--no-install-recommends", "-y"])
                .args(packages)
                .output(),
            Action::FlatpakInstall { app_id } => Command::new("flatpak")
                .args(["install", "--noninteractive", "flathub", app_id])
                .output(),
        };

        let status = match result {
            Ok(out) if out.status.success() => match action {
                Action::AptInstall { packages } => {
                    match packages.iter().find_map(|p| confinement_state(p)) {
                        Some((profile, reason)) => Status::SucceededUnconfined { profile, reason },
                        None => Status::Succeeded,
                    }
                }
                _ => Status::Succeeded,
            },
            Ok(out) => Status::Failed {
                code: out.status.code(),
                // stderr, not stdout: apt says what went wrong there, and a
                // failure that reports the progress output instead is useless.
                output: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            },
            Err(e) => Status::Failed {
                code: None,
                output: e.to_string(),
            },
        };

        // Unconfined is not failure: the module is installed and usable, and
        // stopping here would be worse than saying so and carrying on.
        let failed = matches!(status, Status::Failed { .. });
        outcomes.push(Outcome {
            action: action.clone(),
            status,
        });
        if failed {
            break;
        }
    }

    outcomes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_touches_nothing_and_says_so() {
        let actions = vec![Action::AptInstall {
            packages: vec!["grt-read".into()],
        }];
        let out = run(&actions, Mode::DryRun);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, Status::Planned);
    }

    #[test]
    fn only_the_programs_own_profile_counts_as_its_confinement() {
        let list = "grt-bible (complain)\ngrt-bible//bwrap (enforce)\ngrt-read (enforce)\n";
        assert!(!enforcing_in(list, "grt-bible"));
        assert!(enforcing_in(list, "grt-read"));
        assert!(!enforcing_in(list, "grt-rea"));
    }

    #[test]
    fn a_failure_stops_the_rest() {
        // A package that cannot exist, followed by one that could. The second
        // must not be attempted.
        let actions = vec![
            Action::AptInstall {
                packages: vec!["grt-this-package-does-not-exist".into()],
            },
            Action::AptInstall {
                packages: vec!["grt-read".into()],
            },
        ];
        let out = run(&actions, Mode::Execute);
        assert_eq!(out.len(), 1, "stopped after the failure");
        assert!(matches!(out[0].status, Status::Failed { .. }));
    }
}
