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
    Failed { code: Option<i32>, output: String },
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
            Action::AptInstall { package_name } => Command::new("apt-get")
                .args(["install", "--no-install-recommends", "-y", package_name])
                .output(),
            Action::FlatpakInstall { app_id } => Command::new("flatpak")
                .args(["install", "--noninteractive", "flathub", app_id])
                .output(),
        };

        let status = match result {
            Ok(out) if out.status.success() => Status::Succeeded,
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
            package_name: "grt-read".into(),
        }];
        let out = run(&actions, Mode::DryRun);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].status, Status::Planned);
    }

    #[test]
    fn a_failure_stops_the_rest() {
        // A package that cannot exist, followed by one that could. The second
        // must not be attempted.
        let actions = vec![
            Action::AptInstall {
                package_name: "grt-this-package-does-not-exist".into(),
            },
            Action::AptInstall {
                package_name: "grt-read".into(),
            },
        ];
        let out = run(&actions, Mode::Execute);
        assert_eq!(out.len(), 1, "stopped after the failure");
        assert!(matches!(out[0].status, Status::Failed { .. }));
    }
}
