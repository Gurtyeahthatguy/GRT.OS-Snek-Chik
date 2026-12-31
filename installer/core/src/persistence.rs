// SPDX-License-Identifier: MIT
//! Encrypted persistence on the USB stick the live system started from.
//!
//! The volume itself has always been made by /usr/libexec/grt/persistence-setup,
//! which erases a partition someone names. What it never did is find the
//! partition: the person had to open cfdisk on the stick they were running
//! from, add one after the image, and type its name back. This does that part:
//! it finds the stick under /run/live/medium, the free space after the image,
//! adds one partition there and hands it to persistence-setup.
//!
//! Only the stick the system started from, and only a USB one. live-boot is
//! told persistence-media=removable-usb, so a volume anywhere else would be
//! made and then never opened: worse than a refusal.

use crate::execute::Mode;
use serde::Deserialize;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;

/// The LUKS label live-boot looks for (persistence-label= on the boot entry).
pub const LABEL: &str = "grt-persistence";
/// The script that makes the volume; the window and this module only find the
/// partition it is given.
pub const SETUP: &str = "/usr/libexec/grt/persistence-setup";
/// Where the live medium is mounted.
pub const MEDIUM: &str = "/run/live/medium";
/// Less than this is not worth a home: a browser profile alone outgrows it.
pub const MIN_FREE: u64 = 1024 * 1024 * 1024;
/// Partitions start on a mebibyte, as every partitioning tool now does.
const ALIGN: u64 = 1024 * 1024;
/// Room left at the very end, for a GPT's backup header if the stick has one.
const TAIL: u64 = 1024 * 1024;
/// The passphrase, for the time it takes persistence-setup to read it twice.
/// In /run, a tmpfs: it never reaches a disk.
const KEY_FILE: &str = "/run/grt-persistence.key";

/// The command whose output `parse` reads.
pub const LSBLK: &[&str] = &[
    "lsblk", "--json", "--bytes", "--output",
    "PATH,NAME,TYPE,SIZE,START,TRAN,RM,MODEL,FSTYPE,LABEL,MOUNTPOINT",
];

#[derive(Debug, Deserialize)]
struct Out {
    blockdevices: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Node {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    start: Option<u64>,
    #[serde(default)]
    tran: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    fstype: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    mountpoint: Option<String>,
    #[serde(default)]
    children: Vec<Node>,
}

/// The stick, as far as persistence is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stick {
    pub disk: String,
    pub model: String,
    pub size_bytes: u64,
    /// The partition already holding a volume with the label, if any.
    pub existing: Option<String>,
    /// Where a new partition would start, in 512-byte sectors, and how many
    /// bytes it would have. None when there is no room at all.
    pub free: Option<(u64, u64)>,
}

/// What the page says when there is nothing to offer. Each is a sentence a
/// person can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// The system did not start from a USB stick: a DVD, a virtual machine's
    /// disk, an ISO file.
    NotUsb { from: String },
    /// No live medium at all: this is an installed system.
    NotLive,
    TooLittleRoom { disk: String, free_bytes: u64 },
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unavailable::NotUsb { from } => write!(
                f,
                "this system started from {from}, not from a USB stick; persistence lives on the stick the system starts from"
            ),
            Unavailable::NotLive => write!(f, "this system is installed on a disk, and keeps everything already"),
            Unavailable::TooLittleRoom { disk, free_bytes } => write!(
                f,
                "{disk} has {} MiB free after the image; persistence needs at least {} MiB",
                free_bytes / (1024 * 1024),
                MIN_FREE / (1024 * 1024)
            ),
        }
    }
}

/// Whether this session is running on its persistence volume: live-boot
/// mounts it under /run/live/persistence/. Read from /proc/self/mounts.
pub fn in_use(mounts: &str) -> bool {
    mounts
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .any(|target| target.starts_with("/run/live/persistence/"))
}

/// The same, for this machine.
pub fn in_use_here() -> bool {
    std::fs::read_to_string("/proc/self/mounts").map(|m| in_use(&m)).unwrap_or(false)
}

/// The free space after the last partition, aligned, as (start sector, bytes).
fn free_after(disk: &Node) -> Option<(u64, u64)> {
    let end = disk
        .children
        .iter()
        .filter_map(|c| c.start.map(|s| s * 512 + c.size))
        .max()
        .unwrap_or(0);
    let start = end.div_ceil(ALIGN) * ALIGN;
    let usable_end = disk.size.checked_sub(TAIL)?;
    let bytes = usable_end.checked_sub(start)? / ALIGN * ALIGN;
    (bytes > 0).then_some((start / 512, bytes))
}

/// Reads `lsblk --json` and finds the stick holding the live medium.
pub fn parse(json: &str) -> Result<Result<Stick, Unavailable>, serde_yaml::Error> {
    let out: Out = serde_yaml::from_str(json)?;
    let carries = |n: &Node| n.mountpoint.as_deref() == Some(MEDIUM);
    let Some(disk) = out
        .blockdevices
        .iter()
        .find(|d| carries(d) || d.children.iter().any(carries))
    else {
        return Ok(Err(Unavailable::NotLive));
    };
    if disk.tran.as_deref() != Some("usb") || disk.kind != "disk" {
        let what = match (disk.kind.as_str(), disk.tran.as_deref()) {
            ("rom", _) => format!("a DVD or an ISO file ({})", disk.path),
            (_, Some(t)) if !t.is_empty() => format!("{} on {t}", disk.path),
            _ => disk.path.clone(),
        };
        return Ok(Err(Unavailable::NotUsb { from: what }));
    }
    let existing = disk
        .children
        .iter()
        .find(|c| c.fstype.as_deref() == Some("crypto_LUKS") && c.label.as_deref() == Some(LABEL))
        .map(|c| c.path.clone());
    let free = free_after(disk);
    let stick = Stick {
        disk: disk.path.clone(),
        model: disk.model.clone().unwrap_or_default().trim().to_string(),
        size_bytes: disk.size,
        existing,
        free,
    };
    if stick.existing.is_none() {
        let room = stick.free.map(|(_, b)| b).unwrap_or(0);
        if room < MIN_FREE {
            return Ok(Err(Unavailable::TooLittleRoom { disk: stick.disk, free_bytes: room }));
        }
    }
    Ok(Ok(stick))
}

/// Runs lsblk and parses it.
pub fn probe() -> Result<Stick, Unavailable> {
    let out = Command::new(LSBLK[0]).args(&LSBLK[1..]).output();
    match out {
        Ok(o) if o.status.success() => parse(&String::from_utf8_lossy(&o.stdout))
            .unwrap_or(Err(Unavailable::NotLive)),
        _ => Err(Unavailable::NotLive),
    }
}

/// The steps, as the summary shows them and in the order they run.
pub fn plan(stick: &Stick) -> Vec<String> {
    let Some((start, _)) = stick.free else { return Vec::new() };
    vec![
        format!("! printf '{start},,L\\n' | sfdisk --append --no-reread {}", stick.disk),
        format!("  partx --add {}  (the new partition, if the kernel has not seen it)", stick.disk),
        format!("! {SETUP} --batch --yes --passphrase-file {KEY_FILE} <the new partition>"),
    ]
}

/// "14.2 GiB free on /dev/sdb, SanDisk Cruzer".
pub fn describe(stick: &Stick) -> String {
    let gib = |b: u64| b as f64 / (1024.0 * 1024.0 * 1024.0);
    let free = stick.free.map(|(_, b)| gib(b)).unwrap_or(0.0);
    let model = if stick.model.is_empty() { String::new() } else { format!(", {}", stick.model) };
    format!("{free:.1} GiB free on {}{model}", stick.disk)
}

fn run(cmd: &mut Command) -> Result<String, String> {
    match cmd.output() {
        Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(o) => Err(format!(
            "exit {}: {}",
            o.status.code().map(|c| c.to_string()).unwrap_or_else(|| "signal".into()),
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(e.to_string()),
    }
}

/// The partition of `disk` that starts at `start` (sectors), by its path.
fn partition_at(disk: &str, start: u64) -> Option<String> {
    let name = disk.trim_start_matches("/dev/");
    let dir = std::fs::read_dir(format!("/sys/class/block/{name}")).ok()?;
    for e in dir.flatten() {
        let part = e.file_name().to_string_lossy().into_owned();
        if !part.starts_with(name) {
            continue;
        }
        let Ok(s) = std::fs::read_to_string(e.path().join("start")) else { continue };
        if s.trim().parse::<u64>().ok() == Some(start) {
            return Some(format!("/dev/{part}"));
        }
    }
    None
}

/// Makes the partition and the volume. One line per step, as it finishes; the
/// first failure stops the rest. In a dry run, the lines that would run.
pub fn create(stick: &Stick, passphrase: &str, mode: Mode, mut line: impl FnMut(&str)) -> bool {
    let Some((start, _)) = stick.free else {
        line("refused: no free space on the stick");
        return false;
    };
    if stick.existing.is_some() {
        line("refused: the stick already has a persistence volume");
        return false;
    }
    if passphrase.is_empty() {
        line("refused: persistence needs a passphrase");
        return false;
    }
    if mode == Mode::DryRun {
        for l in plan(stick) {
            line(&format!("would run  {l}"));
        }
        return true;
    }

    // 1. The partition, in the free space after the image. --no-reread
    //    because the image's own partition is mounted; sfdisk then tells the
    //    kernel about the new partition alone.
    let step = format!("! sfdisk --append --no-reread {}  (from sector {start})", stick.disk);
    let mut child = match Command::new("sfdisk")
        .args(["--append", "--no-reread", "-q", &stick.disk])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            line(&format!("FAILED     {step}\n           {e}"));
            return false;
        }
    };
    if let Some(mut i) = child.stdin.take() {
        let _ = writeln!(i, "{start},,L");
    }
    match child.wait_with_output() {
        Ok(o) if o.status.success() => line(&format!("ok         {step}")),
        Ok(o) => {
            line(&format!("FAILED     {step}\n           {}", String::from_utf8_lossy(&o.stderr).trim()));
            return false;
        }
        Err(e) => {
            line(&format!("FAILED     {step}\n           {e}"));
            return false;
        }
    }

    // 2. Its device node. sfdisk normally adds it; partx when it did not.
    let _ = run(Command::new("udevadm").arg("settle"));
    let mut part = partition_at(&stick.disk, start);
    if part.is_none() {
        let _ = run(Command::new("partx").args(["--add", &stick.disk]));
        let _ = run(Command::new("udevadm").arg("settle"));
        part = partition_at(&stick.disk, start);
    }
    let Some(part) = part else {
        line(&format!("FAILED     the kernel shows no partition at sector {start} of {}", stick.disk));
        line("           the partition table was changed; nothing else was");
        return false;
    };
    line(&format!("ok         the new partition is {part}"));

    // 3. The volume, by the script that has always made it. The passphrase
    //    goes in a file it reads twice, 0600 and in /run, removed whatever
    //    happens.
    let _ = std::fs::remove_file(KEY_FILE);
    let key = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(KEY_FILE)
        .and_then(|mut f| f.write_all(passphrase.as_bytes()));
    if let Err(e) = key {
        let _ = std::fs::remove_file(KEY_FILE);
        line(&format!("FAILED     could not hand the passphrase over: {e}"));
        return false;
    }
    let step = format!("! {SETUP} --batch --yes --passphrase-file {KEY_FILE} {part}");
    let r = run(Command::new(SETUP).args(["--batch", "--yes", "--passphrase-file", KEY_FILE, &part]));
    let _ = std::fs::remove_file(KEY_FILE);
    match r {
        Ok(_) => {
            line(&format!("ok         {step}"));
            true
        }
        Err(e) => {
            line(&format!("FAILED     {step}\n           {e}"));
            false
        }
    }
}

/// The command line's way in: `grt-software --persistence --passphrase-file
/// FILE [--execute]`. The same steps as the window, for a serial console and
/// for the test that proves them.
pub fn run_cli(passphrase_file: Option<&std::path::Path>, execute: bool) -> bool {
    let stick = match probe() {
        Ok(s) => s,
        Err(why) => {
            eprintln!("persistence: {why}");
            return false;
        }
    };
    if let Some(p) = &stick.existing {
        println!("persistence: {} already has a volume, {p}; nothing to do", stick.disk);
        return true;
    }
    let Some(path) = passphrase_file else {
        eprintln!("persistence: --passphrase-file FILE is needed; a passphrase is never taken as an argument");
        return false;
    };
    let pass = match std::fs::read_to_string(path) {
        Ok(s) => s.strip_suffix('\n').unwrap_or(&s).to_string(),
        Err(e) => {
            eprintln!("persistence: {}: {e}", path.display());
            return false;
        }
    };
    println!("Persistence on {}", describe(&stick));
    let mode = if execute { Mode::Execute } else { Mode::DryRun };
    let ok = create(&stick, &pass, mode, |l| println!("{l}"));
    if ok && !execute {
        println!("Nothing was changed: add --execute to do it.");
    }
    ok
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_session_on_its_persistence_volume_knows_it() {
        let on = "/dev/loop0 /run/live/rootfs/filesystem.squashfs squashfs ro 0 0\n\
                  /dev/mapper/sda3 /run/live/persistence/sda3 ext4 rw,noatime 0 0\n";
        let off = "/dev/loop0 /run/live/rootfs/filesystem.squashfs squashfs ro 0 0\n\
                   tmpfs /run/live/overlay tmpfs rw 0 0\n";
        assert!(super::in_use(on));
        assert!(!super::in_use(off));
        assert!(!super::in_use(""));
    }

    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A 16 GiB stick with the 1.6 GB image written to it, as dd leaves it:
    /// the ISO9660 partition from sector 0 and the image's small ESP inside it.
    fn stick_json(extra: &str) -> String {
        format!(
            r#"{{"blockdevices":[
              {{"path":"/dev/sda","name":"sda","type":"disk","size":{size},"start":null,"tran":"usb","rm":true,
                "model":"Cruzer Blade ","fstype":"iso9660","label":"d-live","mountpoint":null,"children":[
                {{"path":"/dev/sda1","name":"sda1","type":"part","size":1607467008,"start":0,"tran":null,"rm":true,
                  "model":null,"fstype":"iso9660","label":"d-live","mountpoint":"/run/live/medium"}},
                {{"path":"/dev/sda2","name":"sda2","type":"part","size":3145728,"start":4256,"tran":null,"rm":true,
                  "model":null,"fstype":"vfat","label":"d-live","mountpoint":null}}{extra}
              ]}},
              {{"path":"/dev/nvme0n1","name":"nvme0n1","type":"disk","size":512110190592,"start":null,"tran":"nvme",
                "rm":false,"model":"Micron","fstype":null,"label":null,"mountpoint":null}}
            ]}}"#,
            size = 16 * GIB
        )
    }

    #[test]
    fn the_free_space_after_the_image_is_offered_aligned_and_short_of_the_end() {
        let s = parse(&stick_json("")).unwrap().expect("a stick");
        assert_eq!(s.disk, "/dev/sda");
        assert_eq!(s.model, "Cruzer Blade");
        assert!(s.existing.is_none());
        let (start, bytes) = s.free.unwrap();
        assert_eq!(start * 512 % ALIGN, 0, "on a mebibyte");
        assert!(start * 512 >= 1607467008, "after the image, never inside it");
        assert_eq!(start * 512 + bytes, 16 * GIB - TAIL, "to the end, less the GPT's room");
    }

    #[test]
    fn an_existing_volume_is_found_and_not_made_again() {
        let extra = r#",{"path":"/dev/sda3","name":"sda3","type":"part","size":8000000000,"start":3141632,
            "tran":null,"rm":true,"model":null,"fstype":"crypto_LUKS","label":"grt-persistence","mountpoint":null}"#;
        let s = parse(&stick_json(extra)).unwrap().expect("a stick");
        assert_eq!(s.existing.as_deref(), Some("/dev/sda3"));
        let mut lines = Vec::new();
        assert!(!create(&s, "x", Mode::DryRun, |l| lines.push(l.to_string())));
        assert!(lines[0].contains("already has"));
    }

    #[test]
    fn a_dvd_or_a_virtual_disk_is_said_to_be_one() {
        let json = r#"{"blockdevices":[{"path":"/dev/sr0","name":"sr0","type":"rom","size":1607467008,
            "start":null,"tran":"sata","rm":true,"model":"QEMU DVD-ROM","fstype":"iso9660","label":"d-live",
            "mountpoint":"/run/live/medium"}]}"#;
        match parse(json).unwrap() {
            Err(Unavailable::NotUsb { from }) => assert!(from.contains("DVD"), "{from}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_installed_system_has_no_live_medium() {
        let json = r#"{"blockdevices":[{"path":"/dev/vda","name":"vda","type":"disk","size":21474836480,
            "start":null,"tran":"virtio","rm":false,"model":null,"fstype":null,"label":null,"mountpoint":null}]}"#;
        assert_eq!(parse(json).unwrap(), Err(Unavailable::NotLive));
    }

    #[test]
    fn a_stick_the_image_fills_is_refused_with_its_numbers() {
        let json = stick_json("").replace(&(16 * GIB).to_string(), &(2 * GIB).to_string());
        match parse(&json).unwrap() {
            Err(Unavailable::TooLittleRoom { disk, free_bytes }) => {
                assert_eq!(disk, "/dev/sda");
                assert!(free_bytes < MIN_FREE);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_dry_run_names_the_disk_the_sector_and_the_script_and_no_passphrase() {
        let s = parse(&stick_json("")).unwrap().unwrap();
        let mut lines = Vec::new();
        assert!(create(&s, "correct horse", Mode::DryRun, |l| lines.push(l.to_string())));
        let all = lines.join("\n");
        assert!(all.contains("sfdisk --append --no-reread /dev/sda"));
        assert!(all.contains(&format!("{},,L", s.free.unwrap().0)));
        assert!(all.contains(SETUP));
        assert!(!all.contains("correct horse"), "the passphrase never appears in a line");
    }

    #[test]
    fn no_passphrase_no_volume() {
        let s = parse(&stick_json("")).unwrap().unwrap();
        let mut lines = Vec::new();
        assert!(!create(&s, "", Mode::Execute, |l| lines.push(l.to_string())));
        assert!(lines[0].starts_with("refused"));
    }
}
