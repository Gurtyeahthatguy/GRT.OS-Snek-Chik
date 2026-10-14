// SPDX-License-Identifier: MIT
//! Turning a set of choices into the commands that carry them out.
//!
//! Nothing here runs anything. A plan is produced, shown to the person, and only
//! then executed — the summary screen in docs/INSTALLER.md restates every choice
//! and its consequence before anything is written.

use crate::manifest::{Entry, State};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Read the index of the pool on the medium.
    ///
    /// The image ships with no apt lists — live-build is told --apt-indices
    /// false, because indices for a mirror the firewall will not let us reach
    /// are dead weight. Without this step apt answers "Unable to locate package
    /// grt-read" and the installer cannot install anything at all, which is
    /// exactly what it did until someone booted an image and tried.
    ///
    /// Scoped to the local source only: a full update would try to reach Debian
    /// and hang behind a default-deny firewall.
    ///
    /// sourceparts is /dev/null, not "-". A dash does not disable
    /// /etc/apt/sources.list.d/ — apt read debian.sources anyway and went off to
    /// deb.debian.org, which on a machine with no network is a wait for
    /// timeouts and then a failure, in the one place that exists precisely so
    /// nothing has to be fetched.
    RefreshPool,
    /// Install from the pool on the medium. Offline: the packages and every
    /// dependency they need are already there. Several names when one program
    /// is several packages, installed in one transaction so that either all of
    /// them arrive or none does.
    AptInstall { packages: Vec<String> },
    /// Install a Flatpak. This one does need the network, and the page says so.
    FlatpakInstall { app_id: String },
}

impl Action {
    /// What will be run, for the summary screen. Shown rather than described,
    /// so nobody has to trust a paraphrase of the command.
    pub fn command(&self) -> String {
        match self {
            Action::RefreshPool => concat!(
                "apt-get update",
                " -o Dir::Etc::sourcelist=/etc/apt/sources.list.d/grt-local.list",
                " -o Dir::Etc::sourceparts=/dev/null",
                " -o APT::Get::List-Cleanup=0"
            ).to_string(),
            Action::AptInstall { packages } => {
                format!("apt-get install --no-install-recommends -y {}", packages.join(" "))
            }
            Action::FlatpakInstall { app_id } => {
                format!("flatpak install --noninteractive flathub {app_id}")
            }
        }
    }

    pub fn needs_network(&self) -> bool {
        matches!(self, Action::FlatpakInstall { .. })
    }
}

#[derive(Debug)]
pub enum PlanError {
    /// Refusing to act on an entry the manifest marks as not ready. The UI
    /// disables those, so reaching this means something else built the
    /// selection — and a disabled control is not a security boundary.
    NotReady { id: String },
    /// Available with nothing to install: a manifest bug that
    /// scripts/check-manifest.sh should have caught at build time.
    NothingToInstall { id: String },
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::NotReady { id } => {
                write!(f, "{id} is not ready and cannot be installed")
            }
            PlanError::NothingToInstall { id } => {
                write!(f, "{id} is available but names no package or flatpak")
            }
        }
    }
}

impl std::error::Error for PlanError {}

/// The `.deb` in the pool is named after the release, not the Debian
/// convention, so the file is `grt-read-0.1.0-linux-x86_64.deb` while the
/// package inside it is `grt-read`. apt is given the package name; the glob in
/// the manifest exists so the build can check the file is really on the medium.
pub fn plan(entries: &[&Entry]) -> Result<Vec<Action>, PlanError> {
    let mut actions: Vec<Action> = Vec::new();

    // Anything coming from the pool needs its index read first.
    if entries
        .iter()
        .any(|e| e.flatpak.is_none() && !e.apt_packages().is_empty())
    {
        actions.push(Action::RefreshPool);
    }

    let rest: Vec<Action> = entries
        .iter()
        .map(|e| {
            if e.state != State::Available {
                return Err(PlanError::NotReady { id: e.id.clone() });
            }
            if let Some(app_id) = &e.flatpak {
                return Ok(Action::FlatpakInstall {
                    app_id: app_id.clone(),
                });
            }
            // A Debian package by its Debian name, or a GRT one by its id,
            // from the same pool either way.
            let packages = e.apt_packages();
            if packages.is_empty() {
                return Err(PlanError::NothingToInstall { id: e.id.clone() });
            }
            Ok(Action::AptInstall { packages })
        })
        .collect::<Result<Vec<_>, _>>()?;

    actions.extend(rest);
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;

    fn manifest() -> Manifest {
        Manifest::from_str(
            r#"
office:
  - id: grt-read
    name: GRT Read
    state: available
    package: grt-read-*-linux-x86_64.deb
  - id: grt-grid
    name: GRT Grid
    state: not_ready
gaming:
  - id: flatseal
    name: Flatseal
    state: available
    profile: snek
    flatpak: com.github.tchx84.Flatseal
"#,
        )
        .unwrap()
    }

    #[test]
    fn a_package_becomes_an_offline_apt_install() {
        let m = manifest();
        let actions = plan(&[&m.office[0]]).unwrap();
        assert_eq!(actions[0], Action::RefreshPool, "the index is read first");
        assert_eq!(
            actions[1],
            Action::AptInstall {
                packages: vec!["grt-read".into()]
            }
        );
        assert!(actions.iter().all(|a| !a.needs_network()), "the pool is on the medium");
    }

    #[test]
    fn a_flatpak_is_flagged_as_needing_the_network() {
        let m = manifest();
        let actions = plan(&[&m.gaming[0]]).unwrap();
        // A Flatpak on its own needs no pool refresh.
        assert_eq!(actions.len(), 1);
        assert!(actions[0].needs_network());
    }

    #[test]
    fn a_debian_package_installs_by_its_debian_name_from_the_pool() {
        let m = Manifest::from_str(
            r#"
browser:
  - id: firefox
    name: Firefox ESR
    state: available
    debian: firefox-esr
"#,
        )
        .unwrap();
        let actions = plan(&[&m.browser[0]]).unwrap();
        assert_eq!(actions[0], Action::RefreshPool, "it comes from the pool, offline");
        assert_eq!(actions[1], Action::AptInstall { packages: vec!["firefox-esr".into()] });
        assert!(actions.iter().all(|a| !a.needs_network()));
    }

    #[test]
    fn several_debian_packages_are_one_transaction() {
        let m = Manifest::from_str(
            r#"
antivirus:
  - id: clamav
    name: ClamAV
    state: available
    debian: clamav clamav-freshclam
"#,
        )
        .unwrap();
        let actions = plan(&[&m.antivirus[0]]).unwrap();
        assert_eq!(actions.len(), 2, "one refresh, one install: {actions:?}");
        assert_eq!(
            actions[1].command(),
            "apt-get install --no-install-recommends -y clamav clamav-freshclam"
        );
    }

    #[test]
    fn not_ready_is_refused_even_if_something_asks() {
        let m = manifest();
        let err = plan(&[&m.office[1]]).unwrap_err();
        assert!(matches!(err, PlanError::NotReady { .. }));
    }

    #[test]
    fn the_command_is_shown_verbatim() {
        let m = manifest();
        let actions = plan(&[&m.office[0]]).unwrap();
        assert_eq!(
            actions[1].command(),
            "apt-get install --no-install-recommends -y grt-read"
        );
        assert!(actions[0].command().contains("grt-local.list"),
                "the refresh is scoped to the local pool, not the whole of Debian");
        assert!(actions[0].command().contains("sourceparts=/dev/null"),
                "a dash does not disable sources.list.d; apt went to Debian anyway");
    }
}
