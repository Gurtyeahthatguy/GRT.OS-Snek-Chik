// SPDX-License-Identifier: MIT
//! Reading `installer/manifests/software.yaml`.
//!
//! The manifest, not this code, decides what the installer offers. When GRT
//! Sentry publishes a `.deb`, one line changes from `not_ready` to `available`
//! and no installer is rebuilt.

use serde::Deserialize;

/// Whether an entry can be chosen.
///
/// `NotReady` entries are shown, in red, disabled — listed rather than hidden so
/// someone looking for a spreadsheet can see it is coming rather than conclude
/// the suite has none. Colour is never the only signal: the word "not ready" and
/// a disabled control carry it too, for anyone who cannot distinguish the red.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Available,
    NotReady,
}

impl State {
    pub fn selectable(self) -> bool {
        self == State::Available
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub state: State,
    /// Glob of the `.deb` in the on-medium pool. Absent for entries that are not
    /// Debian packages, and for anything still `not_ready`.
    #[serde(default)]
    pub package: Option<String>,
    /// A Debian package the pool carries, by its Debian name, for programs that
    /// are not GRT's own: the browser. The pool hook reads these from this same
    /// file and downloads them into the pool at build time, so the list of what
    /// the medium carries is stated once, here.
    #[serde(default)]
    pub debian: Option<String>,
    /// Flatpak application id, for the few entries that are Flatpaks rather than
    /// packages — Flatseal is one, because as a `.deb` it drags in a browser
    /// engine for a permissions GUI.
    #[serde(default)]
    pub flatpak: Option<String>,
    /// Restricts an entry to one operating system. Absent means both.
    #[serde(default)]
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub browser: Vec<Entry>,
    #[serde(default)]
    pub office: Vec<Entry>,
    #[serde(default)]
    pub antivirus: Vec<Entry>,
    #[serde(default)]
    pub reading: Vec<Entry>,
    #[serde(default)]
    pub gaming: Vec<Entry>,
}

#[derive(Debug)]
pub enum Error {
    Read(std::io::Error),
    Parse(serde_yaml::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Read(e) => write!(f, "cannot read the manifest: {e}"),
            Error::Parse(e) => write!(f, "the manifest is not valid: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl Manifest {
    pub fn from_str(text: &str) -> Result<Self, Error> {
        serde_yaml::from_str(text).map_err(Error::Parse)
    }

    pub fn load(path: &std::path::Path) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path).map_err(Error::Read)?;
        Self::from_str(&text)
    }

    /// Every entry, in the order the pages show them.
    pub fn all(&self) -> impl Iterator<Item = &Entry> {
        self.browser
            .iter()
            .chain(&self.office)
            .chain(&self.reading)
            .chain(&self.antivirus)
            .chain(&self.gaming)
    }

    /// The entries one operating system's installer shows. Snek's installer
    /// never renders Chik's pages and neither is aware of the other; this only
    /// filters the few entries a manifest marks as belonging to one of them.
    pub fn for_profile<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a Entry> {
        self.all()
            .filter(move |e| e.profile.as_deref().is_none_or(|p| p == profile))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
office:
  - id: grt-read
    name: GRT Read
    note: PDF reading and editing
    state: available
    package: grt-read-*-linux-x86_64.deb
  - id: grt-grid
    name: GRT Grid
    state: not_ready
antivirus:
  - id: grt-sentry
    name: GRT Sentry
    state: not_ready
gaming:
  - id: flatseal
    name: Flatseal
    state: available
    profile: snek
    flatpak: com.github.tchx84.Flatseal
"#;

    #[test]
    fn parses_states_and_optional_fields() {
        let m = Manifest::from_str(SAMPLE).expect("sample parses");
        assert_eq!(m.office.len(), 2);
        assert_eq!(m.office[0].state, State::Available);
        assert_eq!(m.office[1].state, State::NotReady);
        // An entry with no package is legitimate; one that is `available` and has
        // none is caught by scripts/check-manifest.sh at build time, not here.
        assert!(m.office[1].package.is_none());
    }

    #[test]
    fn not_ready_is_not_selectable() {
        let m = Manifest::from_str(SAMPLE).unwrap();
        assert!(m.office[0].state.selectable());
        assert!(!m.office[1].state.selectable());
        assert!(!m.antivirus[0].state.selectable());
    }

    #[test]
    fn profile_filters_only_what_names_a_profile() {
        let m = Manifest::from_str(SAMPLE).unwrap();
        let snek: Vec<_> = m.for_profile("snek").map(|e| e.id.as_str()).collect();
        let chik: Vec<_> = m.for_profile("chik").map(|e| e.id.as_str()).collect();
        assert!(snek.contains(&"flatseal"), "Flatseal belongs to Snek");
        assert!(!chik.contains(&"flatseal"), "Chik has no gaming context");
        // Everything unmarked is shown by both.
        assert!(snek.contains(&"grt-read") && chik.contains(&"grt-read"));
    }

    /// The manifest this repository actually ships has to parse. A test against
    /// a sample only proves the sample is well formed.
    #[test]
    fn the_real_manifest_parses() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../manifests/software.yaml");
        let m = Manifest::load(&path).expect("the shipped manifest parses");
        assert!(
            m.office.len() >= 8,
            "expected the eight suite modules, found {}",
            m.office.len()
        );
        assert!(m.all().any(|e| e.id == "grt-sentry"));
        assert!(m.all().any(|e| e.id == "grt-bible"));
        // Everything the manifest offers must name a package, or the installer
        // has nothing to install when someone ticks the box.
        for e in m.all().filter(|e| e.state == State::Available) {
            assert!(
                e.package.is_some() || e.flatpak.is_some() || e.debian.is_some(),
                "{} is available but names no package, Debian package or flatpak",
                e.id
            );
        }
        // A desktop with no browser was what the images shipped until this
        // category existed; the test keeps it from quietly going missing again.
        assert!(
            m.browser
                .iter()
                .any(|e| e.state == State::Available && e.debian.as_deref() == Some("firefox-esr")),
            "no browser is offered"
        );
    }
}
