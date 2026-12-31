// SPDX-License-Identifier: MIT
//! Carrying out an installation plan.
//!
//! The plan is made in `target` and shown to the person. This runs it, in
//! order, stopping at the first failure. It is the only place in the installer
//! that writes to a disk.
//!
//! Three things it does that are easy to get wrong:
//!
//! Secrets go on standard input, and which secret goes where is carried by the
//! step rather than guessed from the command text. Nothing ever puts a
//! passphrase in an argument, where every process on the machine can read it
//! out of /proc for as long as the command runs.
//!
//! UUIDs are resolved when the step runs, not when the plan is made, because a
//! filesystem has no UUID until it exists. fstab is written from what blkid
//! says about the filesystem that was just created, not from a device name that
//! will be somebody else's disk next week.
//!
//! A failure stops the rest. A half-installed system that boots is worse than
//! one that does not, because the second kind gets fixed.

use crate::answer::Secret;
use crate::execute::Mode;
use crate::target::{Feed, Layout, Step, BOOT_UUID, ESP_UUID, LUKS_UUID, MOUNT, ROOT_UUID};
use std::io::Write;
use std::process::{Command, Stdio};

/// The two values a person types that must not end up anywhere but their
/// destination.
pub struct Credentials<'a> {
    /// Absent when the disk is not being encrypted.
    pub passphrase: Option<&'a Secret>,
    pub password: &'a Secret,
    /// The account the password belongs to; chpasswd reads "user:password".
    pub username: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Shown, not run.
    Planned(String),
    Done(String),
    /// With the command's standard error, which is where the reason is.
    Failed { line: String, code: Option<i32>, output: String },
    /// Reached after a failure: said out loud rather than left blank, so the
    /// summary shows how far it got.
    NotReached(String),
}

#[derive(Debug)]
pub enum Error {
    /// A step wanted a secret that was not supplied. Refused before anything
    /// runs: discovering it halfway through is discovering it after wipefs.
    MissingSecret(Feed),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::MissingSecret(Feed::Passphrase) => write!(
                f,
                "the plan encrypts the disk and no passphrase was supplied"
            ),
            Error::MissingSecret(_) => write!(f, "a credential the plan needs was not supplied"),
        }
    }
}

impl std::error::Error for Error {}

/// Runs the plan.
///
/// `Mode::DryRun` runs nothing and resolves no UUIDs — it prints the plan with
/// the placeholders left visible, which is what the summary screen shows.
pub fn run(
    steps: &[Step],
    layout: &Layout,
    creds: &Credentials,
    mode: Mode,
) -> Result<Vec<Outcome>, Error> {
    // Checked before the first command rather than when the step is reached.
    credentials_complete(steps, creds)?;

    let mut out = Vec::new();
    let mut stopped = false;

    for step in steps {
        if stopped {
            out.push(Outcome::NotReached(step.line()));
            continue;
        }
        let outcome = step_once(step, layout, creds, mode);
        stopped = matches!(outcome, Outcome::Failed { .. });
        out.push(outcome);
    }

    Ok(out)
}

/// One step, so a user interface can show each result as it happens instead of
/// a wall of them at the end.
///
/// `run` is this in a loop. The loop is what knows to stop, because a step
/// cannot know what came before it.
pub fn step_once(step: &Step, layout: &Layout, creds: &Credentials, mode: Mode) -> Outcome {
    let line = step.line();
    if mode == Mode::DryRun {
        return Outcome::Planned(line);
    }

    let result = match step {
        Step::Run { command, .. } => shell(command, feed_value(step.feed(), creds)),
        Step::Chroot { command, .. } => {
            shell(&format!("chroot {MOUNT} /bin/sh -c {}", quote(command)), None)
        }
        Step::Write { path, body, mode: perm, .. } => {
            match resolve(body, layout, mode) {
                Ok(text) => write_file(path, &text, *perm),
                Err(output) => Err(Failure { code: None, output }),
            }
        }
    };

    match result {
        Ok(()) => Outcome::Done(line),
        Err(e) => Outcome::Failed {
            line,
            code: e.code,
            output: e.output,
        },
    }
}

/// Is every secret a plan needs actually there?
///
/// Called by `run` before the first step, and worth calling from a user
/// interface before it shows a confirm button: the first step is wipefs, and a
/// missing credential discovered at step six is discovered too late.
pub fn credentials_complete(steps: &[Step], creds: &Credentials) -> Result<(), Error> {
    for s in steps {
        if s.feed() == Feed::Passphrase && creds.passphrase.is_none() {
            return Err(Error::MissingSecret(Feed::Passphrase));
        }
    }
    Ok(())
}

struct Failure {
    code: Option<i32>,
    output: String,
}

fn feed_value<'a>(feed: Feed, creds: &'a Credentials) -> Option<String> {
    match feed {
        Feed::Nothing => None,
        // Expected to be there: `run` refused the whole plan otherwise.
        Feed::Passphrase => creds.passphrase.map(|s| s.value().to_string()),
        Feed::UserPassword => Some(format!(
            "{}:{}",
            creds.username.trim(),
            creds.password.value()
        )),
    }
}

/// Single-quoted for /bin/sh, so a command passed into a chroot is one word.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn shell(command: &str, stdin_value: Option<String>) -> Result<(), Failure> {
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .stdin(if stdin_value.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Failure {
            code: None,
            output: e.to_string(),
        })?;

    if let Some(value) = stdin_value {
        // No trailing newline for cryptsetup: it takes the whole of standard
        // input as the passphrase, newline included, so a stray one is a
        // different passphrase than the person typed. chpasswd is happy either
        // way, and this way both are fed identically.
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(value.as_bytes());
        }
    }

    let out = child.wait_with_output().map_err(|e| Failure {
        code: None,
        output: e.to_string(),
    })?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Failure {
            code: out.status.code(),
            output: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }
}

fn write_file(path: &str, body: &str, perm: u32) -> Result<(), Failure> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, body).map_err(|e| Failure {
        code: None,
        output: format!("{path}: {e}"),
    })?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(perm)).map_err(|e| Failure {
        code: None,
        output: format!("{path}: {e}"),
    })
}

/// Fills in the UUIDs a file body asks for.
///
/// In a dry run nothing has been created, so there is nothing to ask: the
/// placeholders become readable names and the summary says "the UUID of the
/// root filesystem" instead of inventing one.
///
/// In a real run a UUID that cannot be read is an error: written into fstab as
/// a note, it was an installation that reported success and did not boot.
pub fn resolve(body: &str, layout: &Layout, mode: Mode) -> Result<String, String> {
    let wanted = [
        (ROOT_UUID, Some(layout.root_device()), "root filesystem UUID"),
        (ESP_UUID, Some(layout.esp_partition()), "ESP UUID"),
        (BOOT_UUID, layout.boot_partition(), "boot UUID"),
        // The LUKS header's own UUID, which is the partition's, not the
        // unlocked filesystem's: crypttab names the container.
        (LUKS_UUID, Some(layout.root_partition()), "LUKS UUID"),
    ];
    let mut text = body.to_string();
    for (placeholder, device, name) in wanted {
        if !text.contains(placeholder) {
            continue;
        }
        let value = match (mode, device) {
            (Mode::DryRun, _) => format!("<{name}>"),
            (_, None) => return Err(format!("{name}: this layout has no such partition")),
            (_, Some(d)) => {
                uuid_of(&d).ok_or_else(|| format!("{name}: blkid reports none for {d}"))?
            }
        };
        text = text.replace(placeholder, &value);
    }
    Ok(text)
}

fn uuid_of(device: &str) -> Option<String> {
    let out = Command::new("blkid")
        .args(["-s", "UUID", "-o", "value", device])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::Disk;
    use crate::target::{self, Feed};

    fn layout() -> Layout {
        Layout {
            disk: "/dev/sda".into(),
            encrypt: true,
            esp_mib: 512,
            boot_mib: 1024,
            discard: false,
            hostname: "chik".into(),
            username: "grt".into(),
            timezone: String::new(),
            live_cmdline: "boot=live components apparmor=1".into(),
        }
    }

    fn disk() -> Disk {
        Disk {
            path: "/dev/sda".into(),
            model: Some("test".into()),
            size_bytes: 256 * 1024 * 1024 * 1024,
            removable: false,
            read_only: false,
            mounted: vec![],
            carries_live_system: false,
            partitions: vec![],
        }
    }

    fn creds<'a>(pass: &'a Secret, pw: &'a Secret, with_pass: bool) -> Credentials<'a> {
        Credentials {
            passphrase: with_pass.then_some(pass),
            password: pw,
            username: "grt",
        }
    }

    #[test]
    fn a_dry_run_runs_nothing_and_shows_the_whole_plan() {
        let l = layout();
        let steps = target::plan(&l, &disk()).unwrap();
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        let out = run(&steps, &l, &creds(&pass, &pw, true), Mode::DryRun).unwrap();
        assert_eq!(out.len(), steps.len());
        assert!(out.iter().all(|o| matches!(o, Outcome::Planned(_))));
    }

    #[test]
    fn an_encrypting_plan_with_no_passphrase_is_refused_before_anything_runs() {
        // The point is the ordering: wipefs is the first step, so a missing
        // credential discovered when its step is reached is discovered after
        // the disk is already gone.
        let l = layout();
        let steps = target::plan(&l, &disk()).unwrap();
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        let err = run(&steps, &l, &creds(&pass, &pw, false), Mode::Execute).unwrap_err();
        assert!(matches!(err, Error::MissingSecret(Feed::Passphrase)));
    }

    #[test]
    fn a_secret_reaches_the_command_on_standard_input() {
        // Really runs, and the command is harmless: it writes what it was fed
        // to a file, which is then read back. This is the one behaviour of this
        // module that cannot be checked by reading the plan.
        let dir = std::env::temp_dir().join(format!("grt-install-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out_path = dir.join("fed");
        let l = layout();
        let steps = vec![Step::Run {
            command: format!("cat > {}", out_path.display()),
            why: "reads standard input and writes it where the test can see it".into(),
            destructive: false,
            stdin: Feed::Passphrase,
        }];
        let pass = Secret::new("luks", "the disk header", "n/a", "correct horse");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        let res = run(&steps, &l, &creds(&pass, &pw, true), Mode::Execute).unwrap();
        assert!(matches!(res[0], Outcome::Done(_)), "{res:?}");
        assert_eq!(std::fs::read_to_string(&out_path).unwrap(), "correct horse");
        // No trailing newline: cryptsetup would take one as part of the key.
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_account_password_is_fed_as_user_colon_password() {
        let dir = std::env::temp_dir().join(format!("grt-install-pw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out_path = dir.join("fed");
        let l = layout();
        let steps = vec![Step::Run {
            command: format!("cat > {}", out_path.display()),
            why: "reads standard input and writes it where the test can see it".into(),
            destructive: false,
            stdin: Feed::UserPassword,
        }];
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "hunter2");
        run(&steps, &l, &creds(&pass, &pw, true), Mode::Execute).unwrap();
        assert_eq!(std::fs::read_to_string(&out_path).unwrap(), "grt:hunter2");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failure_stops_the_rest_and_says_where_it_stopped() {
        let l = layout();
        let steps = vec![
            Step::Run {
                command: "true".into(),
                why: "succeeds, so the one after it is reached".into(),
                destructive: false,
                stdin: Feed::Nothing,
            },
            Step::Run {
                command: "echo 'the reason' >&2; exit 3".into(),
                why: "fails with a reason on standard error".into(),
                destructive: false,
                stdin: Feed::Nothing,
            },
            Step::Run {
                command: "true".into(),
                why: "must not run: the step before it failed".into(),
                destructive: false,
                stdin: Feed::Nothing,
            },
        ];
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        let out = run(&steps, &l, &creds(&pass, &pw, true), Mode::Execute).unwrap();
        assert!(matches!(out[0], Outcome::Done(_)));
        match &out[1] {
            Outcome::Failed { code, output, .. } => {
                assert_eq!(*code, Some(3));
                assert_eq!(output, "the reason");
            }
            other => panic!("expected a failure, got {other:?}"),
        }
        assert!(matches!(out[2], Outcome::NotReached(_)));
    }

    #[test]
    fn a_file_is_written_with_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("grt-install-w-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fstab");
        let l = layout();
        let steps = vec![Step::Write {
            path: path.display().to_string(),
            body: "UUID=x / ext4 defaults 0 1\n".into(),
            mode: 0o644,
            why: "the mode matters: fstab is read by root at boot".into(),
        }];
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        run(&steps, &l, &creds(&pass, &pw, true), Mode::Execute).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o644);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_dry_run_leaves_the_uuids_readable_instead_of_inventing_them() {
        let l = layout();
        let body = format!("UUID={ROOT_UUID} / ext4\nUUID={LUKS_UUID}\n");
        let text = resolve(&body, &l, Mode::DryRun).unwrap();
        assert!(text.contains("<root filesystem UUID>"), "{text}");
        assert!(text.contains("<LUKS UUID>"), "{text}");
        assert!(!text.contains("{{"), "no placeholder survives into the summary");
    }

    #[test]
    fn a_uuid_that_cannot_be_read_fails_the_step_and_writes_no_file() {
        let dir = std::env::temp_dir().join(format!("grt-install-u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fstab");
        let mut l = layout();
        l.disk = "/dev/grt-no-such-disk".into();
        let steps = vec![Step::Write {
            path: path.display().to_string(),
            body: format!("UUID={ESP_UUID} /boot/efi vfat\n"),
            mode: 0o644,
            why: "a system with no readable UUID would not boot".into(),
        }];
        let pass = Secret::new("luks", "the disk header", "n/a", "x");
        let pw = Secret::new("account", "/etc/shadow", "0640", "y");
        let out = run(&steps, &l, &creds(&pass, &pw, true), Mode::Execute).unwrap();
        assert!(matches!(out[0], Outcome::Failed { .. }), "{out:?}");
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_chroot_command_is_one_word_to_the_shell() {
        assert_eq!(quote("apt-get purge -y live-boot"), "'apt-get purge -y live-boot'");
        // A quote inside the command must not end the quoting.
        assert_eq!(quote("echo 'hi'"), r"'echo '\''hi'\'''");
    }
}
