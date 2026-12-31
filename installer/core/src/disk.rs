// SPDX-License-Identifier: MIT
//! What the machine has, and which of it may be written to.
//!
//! This module reads and refuses. It does not write: the commands that destroy
//! data live in `target`, and they are only ever produced for a disk that got
//! through here.
//!
//! The source is `lsblk --json`, parsed rather than scraped. util-linux is in
//! both images already, one call gives the model, the size, the type and every
//! mountpoint, and the JSON shape has been stable for years. Walking /sys would
//! mean reassembling all of that by hand, and the part that would be
//! reassembled by hand is the part that decides whether a disk is in use.
//!
//! JSON is parsed with serde_yaml, which handles it because YAML 1.2 is a
//! superset of JSON. That is not a trick for its own sake: this crate writes to
//! disks, and every dependency it carries is something that has to be trusted
//! with that. One fewer is worth a line of explanation.

use serde::Deserialize;

/// How much disk the installed system actually needs before it is worth
/// offering. The squashfs is about 1.2 GB and unpacks to roughly 4.5 GB; a
/// system with no room for a kernel update, a log or a home directory is not an
/// installed system, it is a trap that fills up in a week.
pub const MIN_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// Anything mounted under here belongs to the running live system: the medium
/// itself at /run/live/medium, the unpacked filesystem at /run/live/rootfs, and
/// the persistence volume. Installing onto any of them would be sawing the
/// branch off.
const LIVE_PREFIX: &str = "/run/live";

#[derive(Debug, Deserialize)]
struct LsblkOutput {
    blockdevices: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Node {
    path: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    rm: bool,
    #[serde(default)]
    ro: bool,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    mountpoint: Option<String>,
    #[serde(default)]
    fstype: Option<String>,
    #[serde(default)]
    parttypename: Option<String>,
    #[serde(default)]
    children: Vec<Node>,
}

/// A whole disk, with what is on it that matters to the decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub path: String,
    pub model: Option<String>,
    pub size_bytes: u64,
    pub removable: bool,
    pub read_only: bool,
    /// Partitions with something mounted, and where. Kept as the pair because
    /// the refusal has to be able to say which one and where — "the disk is in
    /// use" is not something a person can act on.
    pub mounted: Vec<(String, String)>,
    /// Does any part of this disk belong to the live system we are running?
    pub carries_live_system: bool,
    /// Existing partitions, for the "this will erase X" sentence.
    pub partitions: Vec<Partition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub path: String,
    pub size_bytes: u64,
    pub fstype: Option<String>,
    pub part_type: Option<String>,
}

impl Disk {
    /// "931 GiB Micron_2500" — for a list someone has to choose from.
    pub fn describe(&self) -> String {
        let gib = self.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let model = self.model.clone().unwrap_or_else(|| "unknown".into());
        let removable = if self.removable { ", removable" } else { "" };
        format!("{:.0} GiB {}{}", gib, model.trim(), removable)
    }
}

/// Why a disk is not a candidate. Each one is a sentence someone can act on,
/// not a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The disk the live system booted from. Erasing it mid-install would take
    /// the installer with it.
    CarriesLiveSystem { path: String },
    /// Something on it is mounted. This is the common way to lose a disk: the
    /// machine has two and the wrong one looks right in a list.
    InUse { path: String, at: String },
    ReadOnly { path: String },
    TooSmall { path: String, size_bytes: u64 },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::CarriesLiveSystem { path } => write!(
                f,
                "{path} is the medium this system booted from and cannot be installed onto"
            ),
            Refusal::InUse { path, at } => write!(f, "{path} is mounted at {at}"),
            Refusal::ReadOnly { path } => write!(f, "{path} is read-only"),
            Refusal::TooSmall { path, size_bytes } => write!(
                f,
                "{path} holds {} GiB and the installed system needs {} GiB",
                size_bytes / (1024 * 1024 * 1024),
                MIN_BYTES / (1024 * 1024 * 1024)
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// The command whose output `parse` expects. Named here so the UI, the tests
/// and the summary all mean the same call.
pub const LSBLK: &[&str] = &[
    "lsblk",
    "--json",
    "--bytes",
    "--output",
    "PATH,NAME,MODEL,SIZE,RM,RO,TYPE,MOUNTPOINT,FSTYPE,PARTTYPENAME",
];

/// Runs lsblk and parses it.
///
/// An empty list on failure rather than an error: every caller's next move is
/// to say "no disk here can be installed onto", and a disk list is not a thing
/// worth a second error path. What it must never do is guess.
pub fn probe() -> Vec<Disk> {
    let Ok(out) = std::process::Command::new(LSBLK[0]).args(&LSBLK[1..]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse(&String::from_utf8_lossy(out.stdout.as_slice())).unwrap_or_default()
}

/// Reads `lsblk --json` output into whole disks.
///
/// Only `type: "disk"` survives. Loop devices are the squashfs mounts of the
/// running system, `rom` is the optical drive, and an `mdraid` or `lvm` node is
/// not something this installer is willing to repartition.
pub fn parse(json: &str) -> Result<Vec<Disk>, serde_yaml::Error> {
    let out: LsblkOutput = serde_yaml::from_str(json)?;
    Ok(out
        .blockdevices
        .into_iter()
        .filter(|n| n.kind == "disk")
        .map(|n| {
            let mut mounted = Vec::new();
            let mut partitions = Vec::new();
            let live = collect_mounts(&n, &mut mounted);
            for c in &n.children {
                if c.kind == "part" {
                    partitions.push(Partition {
                        path: c.path.clone(),
                        size_bytes: c.size,
                        fstype: non_empty(&c.fstype),
                        part_type: non_empty(&c.parttypename),
                    });
                }
            }
            Disk {
                path: n.path,
                model: non_empty(&n.model),
                size_bytes: n.size,
                removable: n.rm,
                read_only: n.ro,
                mounted,
                carries_live_system: live,
                partitions,
            }
        })
        .collect())
}

fn non_empty(v: &Option<String>) -> Option<String> {
    v.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// Everything mounted on this node and under it, at any depth, and whether any
/// of it belongs to the live system.
///
/// A LUKS container is a child of its partition, and an LVM volume inside it a
/// child of the container: Debian's own encrypted layout mounts four levels
/// down, and looking two levels down offered that disk as free. The disk
/// itself counts too, since a filesystem can sit on it with no partition.
fn collect_mounts(n: &Node, mounted: &mut Vec<(String, String)>) -> bool {
    if let Some(mp) = non_empty(&n.mountpoint) {
        let entry = (n.path.clone(), mp);
        if !mounted.contains(&entry) {
            mounted.push(entry);
        }
    }
    let mut live = is_live(n);
    for c in &n.children {
        live |= collect_mounts(c, mounted);
    }
    live
}

fn is_live(n: &Node) -> bool {
    non_empty(&n.mountpoint).is_some_and(|mp| mp == LIVE_PREFIX || mp.starts_with("/run/live/"))
}

/// May this disk be installed onto?
///
/// Every reason is collected rather than the first one returned, because a
/// person deciding between two disks is better served by the whole sentence.
pub fn refusals(disk: &Disk) -> Vec<Refusal> {
    let mut out = Vec::new();
    if disk.carries_live_system {
        out.push(Refusal::CarriesLiveSystem {
            path: disk.path.clone(),
        });
    }
    for (part, at) in &disk.mounted {
        out.push(Refusal::InUse {
            path: part.clone(),
            at: at.clone(),
        });
    }
    if disk.read_only {
        out.push(Refusal::ReadOnly {
            path: disk.path.clone(),
        });
    }
    if disk.size_bytes < MIN_BYTES {
        out.push(Refusal::TooSmall {
            path: disk.path.clone(),
            size_bytes: disk.size_bytes,
        });
    }
    out
}

/// The disks that may be offered, and the ones that may not with their reasons.
pub fn candidates(disks: &[Disk]) -> (Vec<&Disk>, Vec<(&Disk, Vec<Refusal>)>) {
    let mut ok = Vec::new();
    let mut no = Vec::new();
    for d in disks {
        let r = refusals(d);
        if r.is_empty() {
            ok.push(d);
        } else {
            no.push((d, r));
        }
    }
    (ok, no)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from `lsblk --json --bytes` on a real machine, not written by
    /// hand: a parser tested against invented input tests the invention.
    const REAL: &str = r#"
{
   "blockdevices": [
      {"path":"/dev/loop0","name":"loop0","model":null,"size":4096,"rm":false,"ro":true,
       "type":"loop","mountpoint":"/snap/bare/5","fstype":"squashfs","parttypename":null},
      {"path":"/dev/nvme0n1","name":"nvme0n1","model":"Micron_2500_MTFDKBA1T0QGN",
       "size":1024209543168,"rm":false,"ro":false,"type":"disk","mountpoint":null,
       "fstype":null,"parttypename":null,
       "children":[
         {"path":"/dev/nvme0n1p1","name":"nvme0n1p1","model":null,"size":1127219200,
          "rm":false,"ro":false,"type":"part","mountpoint":"/boot/efi","fstype":"vfat",
          "parttypename":"EFI System"},
         {"path":"/dev/nvme0n1p2","name":"nvme0n1p2","model":null,"size":1023079874560,
          "rm":false,"ro":false,"type":"part","mountpoint":"/","fstype":"ext4",
          "parttypename":"Linux filesystem"}
       ]}
   ]
}
"#;

    /// The shape the installer actually meets: booted from a USB stick, with a
    /// blank disk in the machine and persistence open on the stick.
    const LIVE: &str = r#"
{
   "blockdevices": [
      {"path":"/dev/sda","name":"sda","model":"Samsung SSD 860","size":256060514304,
       "rm":false,"ro":false,"type":"disk","mountpoint":null,"fstype":null,
       "parttypename":null},
      {"path":"/dev/sdb","name":"sdb","model":"SanDisk Ultra","size":31023001600,
       "rm":true,"ro":false,"type":"disk","mountpoint":null,"fstype":null,
       "parttypename":null,
       "children":[
         {"path":"/dev/sdb1","name":"sdb1","model":null,"size":1258291200,"rm":true,
          "ro":false,"type":"part","mountpoint":"/run/live/medium","fstype":"iso9660",
          "parttypename":"Microsoft basic data"},
         {"path":"/dev/sdb2","name":"sdb2","model":null,"size":29700000000,"rm":true,
          "ro":false,"type":"part","mountpoint":null,"fstype":"crypto_LUKS",
          "parttypename":"Linux filesystem",
          "children":[
            {"path":"/dev/mapper/grt-persistence","name":"grt-persistence","model":null,
             "size":29690000000,"rm":false,"ro":false,"type":"crypt",
             "mountpoint":"/run/live/persistence/dm-0","fstype":"ext4",
             "parttypename":null}
          ]}
       ]}
   ]
}
"#;

    #[test]
    fn only_whole_disks_are_considered() {
        let disks = parse(REAL).unwrap();
        assert_eq!(disks.len(), 1, "the loop device is the running squashfs, not a disk");
        assert_eq!(disks[0].path, "/dev/nvme0n1");
        assert_eq!(disks[0].partitions.len(), 2);
    }

    #[test]
    fn a_volume_inside_an_encrypted_container_makes_the_disk_in_use() {
        let json = r#"{"blockdevices": [
          {"path":"/dev/sda","size":256060514304,"type":"disk","children":[
            {"path":"/dev/sda3","size":255000000000,"type":"part","fstype":"crypto_LUKS","children":[
              {"path":"/dev/mapper/sda3_crypt","size":254000000000,"type":"crypt","fstype":"LVM2_member","children":[
                {"path":"/dev/mapper/vg-home","size":200000000000,"type":"lvm","mountpoint":"/media/home","fstype":"ext4"}
              ]}]}]}]}"#;
        let disks = parse(json).unwrap();
        assert_eq!(disks[0].partitions.len(), 1);
        assert_eq!(
            refusals(&disks[0]),
            vec![Refusal::InUse { path: "/dev/mapper/vg-home".into(), at: "/media/home".into() }]
        );
    }

    #[test]
    fn a_filesystem_on_the_whole_disk_makes_it_in_use() {
        let json = r#"{"blockdevices": [
          {"path":"/dev/sdc","size":256060514304,"type":"disk","mountpoint":"/media/data","fstype":"ext4"}]}"#;
        let disks = parse(json).unwrap();
        assert_eq!(
            refusals(&disks[0]),
            vec![Refusal::InUse { path: "/dev/sdc".into(), at: "/media/data".into() }]
        );
    }

    #[test]
    fn a_disk_with_the_running_system_on_it_is_refused() {
        let disks = parse(REAL).unwrap();
        let r = refusals(&disks[0]);
        // Mounted at / and at /boot/efi: two reasons, both named.
        assert!(r.iter().any(|x| matches!(x, Refusal::InUse { at, .. } if at == "/")));
        assert!(r.iter().any(|x| matches!(x, Refusal::InUse { at, .. } if at == "/boot/efi")));
    }

    #[test]
    fn the_live_medium_is_refused_even_though_only_a_partition_is_mounted() {
        let disks = parse(LIVE).unwrap();
        let stick = disks.iter().find(|d| d.path == "/dev/sdb").unwrap();
        assert!(stick.carries_live_system);
        assert!(refusals(stick)
            .iter()
            .any(|r| matches!(r, Refusal::CarriesLiveSystem { .. })));
    }

    #[test]
    fn persistence_counts_as_the_live_system_though_it_is_two_levels_down() {
        // The LUKS mapper is a child of the partition, and it is the mapper
        // that is mounted. A parser that only looked at partitions would have
        // offered to erase the person's own persistence volume.
        let disks = parse(LIVE).unwrap();
        let stick = disks.iter().find(|d| d.path == "/dev/sdb").unwrap();
        assert!(stick
            .mounted
            .iter()
            .any(|(p, _)| p == "/dev/mapper/grt-persistence"));
    }

    #[test]
    fn the_blank_disk_is_the_one_offered() {
        let disks = parse(LIVE).unwrap();
        let (ok, no) = candidates(&disks);
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].path, "/dev/sda");
        assert_eq!(no.len(), 1, "the stick we booted from, with its reason");
    }

    #[test]
    fn too_small_says_both_numbers() {
        let d = Disk {
            path: "/dev/sdc".into(),
            model: Some("tiny".into()),
            size_bytes: 8 * 1024 * 1024 * 1024,
            removable: true,
            read_only: false,
            mounted: vec![],
            carries_live_system: false,
            partitions: vec![],
        };
        let r = refusals(&d);
        assert_eq!(r.len(), 1);
        let text = r[0].to_string();
        assert!(text.contains("8 GiB"), "{text}");
        assert!(text.contains("16 GiB"), "{text}");
    }

    #[test]
    fn the_description_is_for_a_person_choosing() {
        let disks = parse(LIVE).unwrap();
        let stick = disks.iter().find(|d| d.path == "/dev/sdb").unwrap();
        assert_eq!(stick.describe(), "29 GiB SanDisk Ultra, removable");
    }
}
