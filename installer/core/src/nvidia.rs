// SPDX-License-Identifier: MIT
//! The proprietary NVIDIA driver, on an installed GRT Snek OS. Never on Chik.
//!
//! It is not on the medium: it comes from Debian's non-free archive, over the
//! network, and builds a kernel module on the machine (DKMS). Under Secure Boot
//! a module loads only if it is signed by a key the firmware trusts, so DKMS
//! signs it with a key of its own, /var/lib/dkms/mok.key, and that key has to be
//! enrolled: mokutil queues it with a one-time password, and at the next start
//! shim's MOK manager asks for that password, on a blue screen, before anything
//! else runs. Only the person at the keyboard can say yes there, which is the
//! point of it.
//!
//! What it costs, said on the page and not only here: a closed binary inside
//! the kernel, outside every sandbox this system has; and a signing key on the
//! disk that root can use to sign any module the firmware will then accept.
//!
//! Which driver: Debian's nvidia-detect reads the card and names the package
//! (the current driver, or a legacy branch for an older card). It runs on the
//! machine, after the archive is reachable, so the plan names the command that
//! decides rather than a package it cannot know in advance.

use crate::execute::Mode;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// DKMS's own signing key on Debian: made at the first module it builds, used
/// for every module after, kernel upgrades included.
pub const MOK_PUB: &str = "/var/lib/dkms/mok.pub";
/// Where DKMS keeps the modules it builds, a folder for each.
pub const DKMS_DIR: &str = "/var/lib/dkms";
/// The one-time password's hash, for mokutil. Never the password itself.
const HASH_FILE: &str = "/run/grt-mok.hash";
const SECURE_BOOT_VAR: &str = "SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// Where the image adds to Debian's Xorg profile; the driver's lines go after.
const XORG_LOCAL: &str = "/etc/apparmor.d/local/Xorg";
const XORG_MARK: &str = "# GRT Software: the proprietary NVIDIA driver";
/// What the X server needs from the driver under Debian's Xorg profile, which
/// allows none of it. The first two were refused in a virtual machine the
/// moment the driver was installed (measured); the rest is what the driver
/// opens with a card present, and waits for a tester with one.
const XORG_RULES: &str = "\
# GRT Software: the proprietary NVIDIA driver, added when it was installed.
/etc/nvidia/{,**} r,
owner @{PROC}/@{pid}/comm r,
@{PROC}/driver/nvidia/{,**} r,
/dev/nvidiactl rw,
/dev/nvidia[0-9]* rw,
/dev/nvidia-modeset rw,
/dev/nvidia-caps/* rw,
/usr/lib/nvidia/{,**} mr,
/usr/lib/x86_64-linux-gnu/nvidia/{,**} mr,
/usr/share/nvidia/{,**} r,
";

/// Whether DKMS holds the driver's module: nvidia-current, or a legacy branch.
pub fn installed(dkms: &Path) -> bool {
    std::fs::read_dir(dkms)
        .map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("nvidia")))
        .unwrap_or(false)
}

/// An NVIDIA display controller, as the PCI bus lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    pub slot: String,
    pub device: String,
}

/// The NVIDIA display controllers under a sysfs PCI devices directory
/// (/sys/bus/pci/devices): vendor 0x10de, class 0x03xxxx.
pub fn detect(devices: &Path) -> Vec<Gpu> {
    let Ok(dir) = std::fs::read_dir(devices) else { return Vec::new() };
    let read = |p: &Path, f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_lowercase();
    let mut gpus: Vec<Gpu> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| read(p, "vendor") == "0x10de" && read(p, "class").starts_with("0x03"))
        .map(|p| Gpu {
            slot: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            device: read(&p, "device"),
        })
        .collect();
    gpus.sort_by(|a, b| a.slot.cmp(&b.slot));
    gpus
}

pub fn detect_here() -> Vec<Gpu> {
    detect(Path::new("/sys/bus/pci/devices"))
}

/// Whether the firmware enforces Secure Boot: the last byte of the SecureBoot
/// variable (the first four are its attributes) is 1.
pub fn secure_boot(efivars: &Path) -> bool {
    std::fs::read(efivars.join(SECURE_BOOT_VAR))
        .ok()
        .and_then(|b| b.last().copied())
        == Some(1)
}

pub fn secure_boot_here() -> bool {
    secure_boot(Path::new("/sys/firmware/efi/efivars"))
}

/// Which driver package to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Driver {
    /// The one nvidia-detect names for the card in this machine.
    Detect,
    /// A package named by hand, on the command line.
    Named(String),
}

/// Whether a package name is one this installer will put in a shell line.
pub fn package_is_valid(name: &str) -> bool {
    name.starts_with("nvidia-")
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Why the driver is not offered here, as a sentence a person can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    Chik,
    Live,
    NoCard,
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unavailable::Chik => write!(f, "GRT Chik OS never installs proprietary drivers"),
            Unavailable::Live => write!(
                f,
                "it is installed on an installed system: the live system forgets the module at every start, and enrolling its key needs a restart"
            ),
            Unavailable::NoCard => write!(f, "this machine has no NVIDIA graphics card"),
        }
    }
}

/// Whether the driver can be offered: Snek, installed, with an NVIDIA card.
pub fn availability(profile: &str, live: bool, gpus: &[Gpu]) -> Result<(), Unavailable> {
    if profile == "chik" {
        return Err(Unavailable::Chik);
    }
    if live {
        return Err(Unavailable::Live);
    }
    if gpus.is_empty() {
        return Err(Unavailable::NoCard);
    }
    Ok(())
}

/// One step: the line shown and run, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub line: String,
    pub why: &'static str,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Shell,
    /// mokutil --import with the one-time password's hash, made from the
    /// password on stdin and kept in a 0600 file under /run for the one call.
    MokImport,
    /// The driver's files added to Xorg's AppArmor profile, once.
    XorgRules,
}

fn shell(line: String, why: &'static str) -> Step {
    Step { line, why, kind: Kind::Shell }
}

/// Everything that will be done, in order.
pub fn steps(driver: &Driver, secure_boot: bool) -> Vec<Step> {
    let mut s = vec![
        shell(
            "apt-get update".into(),
            "Reads Debian's archive, non-free included: the driver is not on the medium.",
        ),
    ];
    let install = match driver {
        Driver::Detect => {
            s.push(shell(
                "apt-get install --no-install-recommends -y nvidia-detect".into(),
                "Debian's tool that reads the card and names the driver package for it: \
                 the current one, or a legacy branch for an older card.",
            ));
            "pkg=$(nvidia-detect | sed -n 's/^[[:space:]]*\\(nvidia-[a-z0-9-]*driver\\)[[:space:]]*$/\\1/p' | head -n1); \
             [ -n \"$pkg\" ] || { echo 'nvidia-detect names no driver package for this card' >&2; exit 1; }; \
             apt-get install --no-install-recommends -y \"$pkg\" linux-image-amd64 linux-headers-amd64 firmware-misc-nonfree mokutil"
                .to_string()
        }
        Driver::Named(p) => format!(
            "apt-get install --no-install-recommends -y {p} linux-image-amd64 linux-headers-amd64 firmware-misc-nonfree mokutil"
        ),
    };
    s.push(shell(
        install,
        "The driver; Debian's current kernel and its headers, which DKMS builds the \
         module against (the headers follow the newest kernel, so the newest kernel \
         comes too: it is the one the restart starts, and the one the module is for); \
         the card's firmware, and mokutil. DKMS builds the module again at every kernel \
         upgrade, and under Secure Boot signs it with its own key.",
    ));
    s.push(Step {
        line: format!("add the driver's files to {XORG_LOCAL}; apparmor_parser -r /etc/apparmor.d/Xorg"),
        why: "Debian's AppArmor profile for the X server allows none of the driver's \
              files: its configuration was refused the moment it was installed. Added \
              here, only on a machine that has the driver.",
        kind: Kind::XorgRules,
    });
    if secure_boot {
        s.push(shell(
            format!("test -s {MOK_PUB}"),
            "The key DKMS signed the module with. Without it the module cannot load \
             under Secure Boot, and there is nothing to enroll.",
        ));
        s.push(shell(
            "mokutil --timeout -1".into(),
            "The MOK manager waits for you at the next start. Its default is ten \
             seconds: missed, the request is dropped, the key is never enrolled, and \
             the driver silently never loads — measured in a virtual machine.",
        ));
        s.push(Step {
            line: format!(
                "mokutil --import {MOK_PUB} --hash-file {HASH_FILE}  (the one-time password you typed, hashed)"
            ),
            why: "Queues the key for enrollment. At the next start shim's MOK manager \
                  asks for this one-time password: choose Enroll MOK, Continue, Yes, type \
                  it, Reboot. Until then the driver does not load and the open driver is \
                  used.",
            kind: Kind::MokImport,
        });
    }
    s
}

fn run_shell(line: &str) -> Result<(), String> {
    match Command::new("sh").args(["-c", line]).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stderr).trim().to_string();
            if text.is_empty() {
                text = String::from_utf8_lossy(&o.stdout).trim().to_string();
            }
            let tail: Vec<&str> = text.lines().rev().take(6).collect();
            Err(format!(
                "exit {}: {}",
                o.status.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
                tail.into_iter().rev().collect::<Vec<_>>().join("\n           ")
            ))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Appends the driver's lines to local/Xorg unless they are there, and reloads
/// the profile. A second run changes nothing.
fn xorg_rules() -> Result<(), String> {
    let current = std::fs::read_to_string(XORG_LOCAL).unwrap_or_default();
    if !current.contains(XORG_MARK) {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(XORG_LOCAL)
            .map_err(|e| format!("{XORG_LOCAL}: {e}"))?;
        let sep = if current.is_empty() || current.ends_with('\n') { "" } else { "\n" };
        write!(f, "{sep}{XORG_RULES}").map_err(|e| format!("{XORG_LOCAL}: {e}"))?;
    }
    run_shell("apparmor_parser -r /etc/apparmor.d/Xorg")
}

/// The hash mokutil reads with --hash-file: SHA-512 crypt, made by openssl
/// from the password on stdin, so it never appears in a command line.
fn mok_import(password: &str) -> Result<(), String> {
    // Already enrolled (a second run, a reinstall): nothing to queue.
    if let Ok(o) = Command::new("mokutil").args(["--test-key", MOK_PUB]).output() {
        if String::from_utf8_lossy(&o.stdout).contains("already enrolled") {
            return Ok(());
        }
    }
    let mut child = Command::new("openssl")
        .args(["passwd", "-6", "-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("openssl: {e}"))?;
    if let Some(mut i) = child.stdin.take() {
        writeln!(i, "{password}").map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let hash = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || !hash.starts_with("$6$") {
        return Err("openssl did not produce a SHA-512 hash of the password".into());
    }
    let _ = std::fs::remove_file(HASH_FILE);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(HASH_FILE)
        .and_then(|mut f| f.write_all(hash.as_bytes()))
        .map_err(|e| format!("{HASH_FILE}: {e}"))?;
    let r = Command::new("mokutil")
        .args(["--import", MOK_PUB, "--hash-file", HASH_FILE])
        .output();
    let _ = std::fs::remove_file(HASH_FILE);
    match r {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(format!(
            "mokutil: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(format!("mokutil: {e}")),
    }
}

/// Runs the steps, one line each as it finishes; the first failure stops the
/// rest. In a dry run, the lines that would run.
pub fn install(
    driver: &Driver,
    secure_boot: bool,
    mok_password: Option<&str>,
    mode: Mode,
    mut line: impl FnMut(&str),
) -> bool {
    if let Driver::Named(p) = driver {
        if !package_is_valid(p) {
            line(&format!("refused: {p} is not an NVIDIA driver package name"));
            return false;
        }
    }
    if secure_boot && mok_password.map_or(true, str::is_empty) {
        line("refused: with Secure Boot on, enrolling the driver's key needs a one-time password");
        return false;
    }
    let all = steps(driver, secure_boot);
    if mode == Mode::DryRun {
        for s in &all {
            line(&format!("would run  {}", s.line));
        }
        return true;
    }
    for (i, s) in all.iter().enumerate() {
        let r = match s.kind {
            Kind::Shell => run_shell(&s.line),
            Kind::MokImport => mok_import(mok_password.unwrap_or_default()),
            Kind::XorgRules => xorg_rules(),
        };
        match r {
            Ok(()) => line(&format!("ok         {}", s.line)),
            Err(e) => {
                line(&format!("FAILED     {}\n           {e}", s.line));
                for rest in &all[i + 1..] {
                    line(&format!("not run    {}", rest.line));
                }
                return false;
            }
        }
    }
    line(if secure_boot {
        "— installed. Restart: on the blue MOK management screen choose Enroll MOK, \
         Continue, Yes, type the one-time password, then Reboot. —"
    } else {
        "— installed. Restart to use the driver. —"
    });
    true
}

/// `grt-software --nvidia detect|PACKAGE [--mok-password-file FILE]
/// [--without-card] [--execute]`: the same steps as the window.
/// --without-card installs on a machine where no NVIDIA card is seen — a card
/// to be fitted later, or a test.
pub fn run_cli(
    profile: &str,
    live: bool,
    driver: &Driver,
    mok_password_file: Option<&Path>,
    without_card: bool,
    execute: bool,
) -> bool {
    let gpus = detect_here();
    match availability(profile, live, &gpus) {
        Ok(()) => {}
        Err(Unavailable::NoCard) if without_card => {
            println!("nvidia: no NVIDIA card is seen; installing anyway, as asked");
        }
        Err(why) => {
            eprintln!("nvidia: not here: {why}");
            return false;
        }
    }
    for g in &gpus {
        println!("nvidia: card {} (device {})", g.slot, g.device);
    }
    let sb = secure_boot_here();
    let password = match mok_password_file {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(s) => Some(s.strip_suffix('\n').unwrap_or(&s).to_string()),
            Err(e) => {
                eprintln!("nvidia: {}: {e}", p.display());
                return false;
            }
        },
        None if sb => {
            eprintln!("nvidia: Secure Boot is on: --mok-password-file FILE is needed; a password is never taken as an argument");
            return false;
        }
        None => None,
    };
    let mode = if execute { Mode::Execute } else { Mode::DryRun };
    install(driver, sb, password.as_deref(), mode, |l| {
        println!("{l}");
        let _ = std::io::stdout().flush();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pci(root: &Path, slot: &str, vendor: &str, class: &str, device: &str) {
        let d = root.join(slot);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
        std::fs::write(d.join("class"), format!("{class}\n")).unwrap();
        std::fs::write(d.join("device"), format!("{device}\n")).unwrap();
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("grt-nvidia-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_nvidia_display_controllers_are_found() {
        let d = tmp("pci");
        pci(&d, "0000:01:00.0", "0x10de", "0x030000", "0x2504"); // the card
        pci(&d, "0000:01:00.1", "0x10de", "0x040300", "0x228e"); // its audio
        pci(&d, "0000:00:02.0", "0x8086", "0x030000", "0x9a49"); // Intel graphics
        pci(&d, "0000:02:00.0", "0x10de", "0x030200", "0x1eb8"); // a 3D controller
        let g = detect(&d);
        assert_eq!(g.iter().map(|g| g.slot.as_str()).collect::<Vec<_>>(), ["0000:01:00.0", "0000:02:00.0"]);
        assert_eq!(g[0].device, "0x2504");
        assert!(detect(&d.join("nowhere")).is_empty());
    }

    #[test]
    fn secure_boot_is_the_last_byte_of_its_variable() {
        let d = tmp("efi");
        assert!(!secure_boot(&d), "no variable: no Secure Boot");
        std::fs::write(d.join(SECURE_BOOT_VAR), [6, 0, 0, 0, 1]).unwrap();
        assert!(secure_boot(&d));
        std::fs::write(d.join(SECURE_BOOT_VAR), [6, 0, 0, 0, 0]).unwrap();
        assert!(!secure_boot(&d));
    }

    #[test]
    fn offered_only_on_an_installed_snek_with_a_card() {
        let card = [Gpu { slot: "0000:01:00.0".into(), device: "0x2504".into() }];
        assert_eq!(availability("chik", false, &card), Err(Unavailable::Chik));
        assert_eq!(availability("snek", true, &card), Err(Unavailable::Live));
        assert_eq!(availability("snek", false, &[]), Err(Unavailable::NoCard));
        assert_eq!(availability("snek", false, &card), Ok(()));
    }

    #[test]
    fn secure_boot_adds_the_key_and_its_enrollment() {
        let plain: Vec<String> = steps(&Driver::Detect, false).iter().map(|s| s.line.clone()).collect();
        assert!(plain[0] == "apt-get update");
        assert!(plain.iter().any(|l| l.contains("nvidia-detect")));
        assert!(plain.iter().any(|l| l.contains("linux-headers-amd64")));
        assert!(!plain.iter().any(|l| l.contains("mokutil --import")));
        let sb: Vec<String> = steps(&Driver::Detect, true).iter().map(|s| s.line.clone()).collect();
        let key = sb.iter().position(|l| l == &format!("test -s {MOK_PUB}")).unwrap();
        let import = sb.iter().position(|l| l.starts_with(&format!("mokutil --import {MOK_PUB} --hash-file"))).unwrap();
        let wait = sb.iter().position(|l| l == "mokutil --timeout -1").unwrap();
        assert!(key < import && wait < import, "the key exists and the MOK manager waits before the import");
        assert!(sb.iter().any(|l| l.contains("linux-image-amd64 linux-headers-amd64")), "the module's kernel comes with its headers");
        // The password never appears in what is shown or run.
        assert!(sb.iter().all(|l| !l.contains("passwd") || l.contains("hashed")));
    }

    #[test]
    fn the_xorg_rules_are_marked_and_come_before_the_key() {
        assert!(XORG_RULES.starts_with(XORG_MARK));
        assert!(XORG_RULES.lines().skip(1).all(|l| l.ends_with(',')), "every rule ends with a comma");
        let lines: Vec<String> = steps(&Driver::Detect, true).iter().map(|s| s.line.clone()).collect();
        let x = lines.iter().position(|l| l.contains(XORG_LOCAL)).unwrap();
        let import = lines.iter().position(|l| l.starts_with("mokutil --import")).unwrap();
        assert!(x < import);
    }

    #[test]
    fn a_named_package_must_look_like_one() {
        assert!(package_is_valid("nvidia-driver"));
        assert!(package_is_valid("nvidia-tesla-470-driver"));
        for bad in ["nvidia-driver; rm -rf /", "nvidia driver", "Nvidia-driver", "firmware-misc-nonfree", "nvidia-$(id)"] {
            assert!(!package_is_valid(bad), "{bad}");
            let mut lines = Vec::new();
            assert!(!install(&Driver::Named(bad.into()), false, None, Mode::DryRun, |l| lines.push(l.to_string())));
        }
    }

    #[test]
    fn secure_boot_without_a_password_is_refused_before_anything_runs() {
        let mut lines = Vec::new();
        assert!(!install(&Driver::Detect, true, None, Mode::Execute, |l| lines.push(l.to_string())));
        assert!(!install(&Driver::Detect, true, Some(""), Mode::Execute, |l| lines.push(l.to_string())));
        assert!(lines.iter().all(|l| l.starts_with("refused:")), "{lines:?}");
    }

    #[test]
    fn the_detect_line_picks_the_package_nvidia_detect_names() {
        // The same sed as the install line, on nvidia-detect's own wording.
        let line = steps(&Driver::Detect, false)[2].line.clone();
        let sed = line.split("sed -n '").nth(1).unwrap().split("' |").next().unwrap().to_string();
        let sample = "Detected NVIDIA GPUs:\n01:00.0 VGA compatible controller [0300]: NVIDIA Corporation GA106 [10de:2504]\n\nChecking card:  NVIDIA Corporation GA106 [GeForce RTX 3060 Lite Hash Rate] (rev a1)\nIt is recommended to install the\n    nvidia-driver\npackage.\n";
        let out = Command::new("sed").args(["-n", &sed]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().and_then(|mut c| {
            c.stdin.take().unwrap().write_all(sample.as_bytes())?;
            c.wait_with_output()
        });
        if let Ok(o) = out {
            assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "nvidia-driver");
        }
    }
}
