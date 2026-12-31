// SPDX-License-Identifier: MIT
//! Installing the running system onto a disk.
//!
//! This is the code that destroys data, so it is written as a plan first: every
//! step is produced, shown on the summary screen in the order it will run, and
//! only then executed. Nothing here touches a disk by itself.
//!
//! Two rules shape the whole module.
//!
//! The first is that a plan cannot be made for a disk that was refused. The
//! check does not live in the user interface, because a disabled control is not
//! a boundary — it is a suggestion that holds until something else builds the
//! selection. `plan` asks `disk::refusals` itself and returns an error.
//!
//! The second is that the passphrase is never an argument. It arrives on the
//! standard input of the one command that needs it. Arguments are visible in
//! /proc to every process on the machine for as long as the command runs, and
//! they end up in the summary, in logs, and in the answer file. A test asserts
//! the literal passphrase appears in no command string anywhere in the plan.

use crate::disk::{self, Disk, Refusal};

/// Where the new system is assembled while it is being installed.
pub const MOUNT: &str = "/target";

/// The name the unlocked root takes while installing, and in crypttab after.
pub const LUKS_NAME: &str = "grt-root";

/// The sizes every installation uses, in MiB. Constants rather than choices: the
/// window and the unattended path must make the same disk, and a size that
/// differs between them is a layout nobody tested.
pub const ESP_MIB: u64 = 512;
pub const BOOT_MIB: u64 = 1024;

/// Resolved at execution, not at planning: a UUID does not exist until the
/// filesystem does. The summary shows the placeholder, which is honest — it
/// says "the UUID of the root filesystem" rather than a device name that would
/// be wrong by the next boot.
pub const ROOT_UUID: &str = "{{root_uuid}}";
pub const ESP_UUID: &str = "{{esp_uuid}}";
pub const BOOT_UUID: &str = "{{boot_uuid}}";
pub const LUKS_UUID: &str = "{{luks_uuid}}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// The whole disk. Partitions are created; nothing is reused.
    pub disk: String,
    /// LUKS2 over the root filesystem. Off is a choice someone can make and
    /// the summary says what it costs.
    pub encrypt: bool,
    /// The EFI system partition, in MiB. Debian's shim, grub and a couple of
    /// kernels fit in far less; 512 is what everyone else uses and what leaves
    /// room for a second bootloader someone adds later.
    pub esp_mib: u64,
    /// A plaintext /boot, in MiB, created only when the root is encrypted.
    ///
    /// Why it exists is worth writing down, because the obvious layout is one
    /// encrypted partition with /boot inside it, and that layout can be made to
    /// work. The grub in these images does know argon2id: luks2.mod in
    /// grub 2.12-9 contains the string argon2id and the parser for its
    /// parameters, which was checked in the built chroot rather than assumed
    /// from what grub used to be able to do.
    ///
    /// The problem is not the algorithm, it is the memory. cryptsetup picks an
    /// argon2id memory cost sized for an operating system with a memory
    /// allocator and gigabytes to spend. grub is a bootloader in firmware
    /// memory. When it cannot allocate what the header asks for, the disk does
    /// not unlock, and a disk that does not unlock at the grub prompt is an
    /// installation nobody can boot or diagnose.
    ///
    /// So /boot is plaintext and the initramfs asks for the passphrase, which
    /// is what Debian's own installer does for an encrypted system. It costs
    /// the kernel version being readable by someone holding the disk. It buys a
    /// machine that starts, one passphrase prompt instead of two, and no
    /// dependency on a bootloader's cryptography.
    pub boot_mib: u64,
    /// Pass TRIM through the LUKS container.
    ///
    /// This is a real trade and not a performance tick box: with discard on,
    /// the pattern of unused blocks is visible to anyone who can read the
    /// disk, which tells them how full the filesystem is and roughly where the
    /// data is. Chik leaves it off. Snek offers it, because on a cheap SSD the
    /// write amplification is not theoretical either.
    pub discard: bool,
    pub hostname: String,
    pub username: String,
    /// The installed system's time zone, as a name under /usr/share/zoneinfo
    /// ("Europe/Rome"). Empty means UTC. The live system always runs on UTC:
    /// it says nothing about where the machine is. An installed one is asked,
    /// because up to the Full Beta it was UTC too, and the panel clock in Italy
    /// was an hour behind.
    pub timezone: String,
    /// The kernel command line of the system being installed, which is not the
    /// one that is running — see `installed_cmdline`.
    pub live_cmdline: String,
}

/// UTC, the time zone of the live system and of an installation that chose none.
pub const UTC: &str = "Etc/UTC";

/// Whether a time zone name is one this installer will write.
///
/// The name ends up in a shell line and a symlink, so it is held to the shape
/// tzdata's names have: parts of letters, digits, `_`, `+` and `-`, joined by
/// `/`, none of them `.` or `..`. Whether the zone exists is checked against
/// the installed system's own /usr/share/zoneinfo when the step runs.
pub fn timezone_is_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.split('/').all(|part| {
            !part.is_empty()
                && part.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                && part.chars().all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c))
        })
}

/// Whether useradd will take this name.
///
/// Asked before the disk is touched: the name ends up in a shell line, and
/// useradd refusing "Anna" used to be found out after the old system was gone.
pub fn username_is_valid(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Whether a host name is one a network will take.
pub fn hostname_is_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Whether an account or a group of this name exists already in the system
/// about to be copied, the live account aside: that one is removed first.
fn username_is_taken(name: &str, live_user: &str) -> bool {
    name != live_user
        && ["/etc/passwd", "/etc/group"]
            .iter()
            .any(|f| named_in(&std::fs::read_to_string(f).unwrap_or_default(), name))
}

fn named_in(database: &str, name: &str) -> bool {
    database.lines().any(|l| l.split(':').next() == Some(name))
}

/// The time zones to offer: tzdata's own list of zones, one per region that
/// has kept its own clock since 1970, sorted, with UTC first.
pub fn timezones() -> Vec<String> {
    let mut zones: Vec<String> = std::fs::read_to_string("/usr/share/zoneinfo/zone1970.tab")
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .filter(|z| timezone_is_valid(z))
        .map(str::to_string)
        .collect();
    zones.sort();
    zones.dedup();
    zones.insert(0, UTC.to_string());
    zones
}

impl Layout {
    /// The time zone to write: the one chosen, or UTC.
    pub fn timezone(&self) -> &str {
        match self.timezone.trim() {
            "" => UTC,
            tz => tz,
        }
    }

    pub fn esp_partition(&self) -> String {
        partition(&self.disk, 1)
    }

    /// Present only on an encrypted system: without encryption /boot is just a
    /// directory on the root filesystem, and a partition for it would be a
    /// gigabyte of nothing plus a mount point to get wrong.
    pub fn boot_partition(&self) -> Option<String> {
        self.encrypt.then(|| partition(&self.disk, 2))
    }

    /// Which partition number the root lands on depends on whether /boot took
    /// number 2, and getting this wrong means formatting /boot and installing
    /// the system onto a gigabyte.
    pub fn root_partition(&self) -> String {
        partition(&self.disk, if self.encrypt { 3 } else { 2 })
    }

    /// The device the filesystem goes on: the partition itself, or the opened
    /// LUKS mapping over it.
    pub fn root_device(&self) -> String {
        if self.encrypt {
            format!("/dev/mapper/{LUKS_NAME}")
        } else {
            self.root_partition()
        }
    }
}

/// /dev/sda + 2 = /dev/sda2, but /dev/nvme0n1 + 2 = /dev/nvme0n1p2.
///
/// The `p` is not cosmetic: get it wrong on an NVMe machine and every later
/// step addresses a device that does not exist, after the partition table has
/// already been written.
pub fn partition(disk: &str, n: u32) -> String {
    let last = disk.chars().last().unwrap_or(' ');
    if last.is_ascii_digit() {
        format!("{disk}p{n}")
    } else {
        format!("{disk}{n}")
    }
}

/// What a command is fed on its standard input.
///
/// Not a boolean. There are two secrets in an installation — the disk
/// passphrase and the account password — and they go to different commands. A
/// flag that says only "this one needs a secret" leaves the executor to work
/// out which, by looking at the command string. That is the kind of guess that
/// is right until someone adds a third command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    Nothing,
    /// The LUKS passphrase, as cryptsetup --key-file - reads it.
    Passphrase,
    /// "user:password", as chpasswd reads it.
    UserPassword,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Run a command on the live system.
    Run {
        command: String,
        why: String,
        /// Shown in red on the summary: after this, the disk's contents are gone.
        destructive: bool,
        /// What arrives on its standard input.
        stdin: Feed,
    },
    /// Write a file into the new system.
    Write { path: String, body: String, mode: u32, why: String },
    /// Run a command inside the new system.
    Chroot { command: String, why: String },
}

impl Step {
    fn run(command: impl Into<String>, why: impl Into<String>) -> Self {
        Step::Run { command: command.into(), why: why.into(), destructive: false, stdin: Feed::Nothing }
    }
    fn wipe(command: impl Into<String>, why: impl Into<String>) -> Self {
        Step::Run { command: command.into(), why: why.into(), destructive: true, stdin: Feed::Nothing }
    }
    fn with_passphrase(command: impl Into<String>, why: impl Into<String>) -> Self {
        Step::Run { command: command.into(), why: why.into(), destructive: true, stdin: Feed::Passphrase }
    }

    /// What this step wants on its standard input, for the executor.
    pub fn feed(&self) -> Feed {
        match self {
            Step::Run { stdin, .. } => *stdin,
            _ => Feed::Nothing,
        }
    }
    fn chroot(command: impl Into<String>, why: impl Into<String>) -> Self {
        Step::Chroot { command: command.into(), why: why.into() }
    }

    /// One line for the summary screen, command included. Nobody has to trust
    /// a paraphrase of something that erases a disk.
    pub fn line(&self) -> String {
        match self {
            Step::Run { command, destructive, .. } => {
                if *destructive { format!("! {command}") } else { format!("  {command}") }
            }
            Step::Write { path, .. } => format!("  write {path}"),
            Step::Chroot { command, .. } => format!("  chroot {MOUNT}: {command}"),
        }
    }

    pub fn why(&self) -> &str {
        match self {
            Step::Run { why, .. } | Step::Write { why, .. } | Step::Chroot { why, .. } => why,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    /// The disk was refused, with every reason.
    Refused(Vec<Refusal>),
    /// An empty user name or host name would produce a system nobody can log
    /// into, and useradd would fail halfway through the install rather than
    /// before it starts.
    Incomplete(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Refused(rs) => {
                write!(f, "that disk cannot be installed onto: ")?;
                let mut first = true;
                for r in rs {
                    if !first { write!(f, "; ")?; }
                    write!(f, "{r}")?;
                    first = false;
                }
                Ok(())
            }
            Error::Incomplete(what) => write!(f, "{what}"),
        }
    }
}

impl std::error::Error for Error {}

/// The kernel command line for the installed system.
///
/// The live one cannot be reused. `boot=live` and `components` tell live-boot
/// to look for a squashfs and a medium that will not be there, and
/// `live-config.*` configures a system that no longer exists. Everything else —
/// the hardening, the IOMMU and lockdown settings, apparmor — is exactly as
/// wanted and is kept verbatim, because a hardened live system that installs an
/// unhardened one is the kind of difference nobody notices for months.
///
/// `noapic`, from the fail-safe entry, is kept: a machine that needed it to
/// start the live system needs it to start the installed one.
pub fn installed_cmdline(live: &str) -> String {
    tokens(live)
        .into_iter()
        .filter(|t| {
            let key = t.split('=').next().unwrap_or("");
            !(key == "boot"
                // GRUB sets BOOT_IMAGE itself on every boot; the live one names
                // /live/vmlinuz, a file the installed system does not have.
                || key == "BOOT_IMAGE"
                || key == "initrd"
                || key == "components"
                || key == "quiet"
                || key == "findiso"
                || key == "toram"
                // live-tools' "remove the medium and press ENTER" at shutdown:
                // there is no live medium on an installed system.
                || key == "noeject"
                // The boot menu's check of the medium, and the parts of a
                // fail-safe start that are for one start: a memory test and a
                // single core would otherwise stay for good.
                || matches!(
                    key,
                    "verify-checksums" | "memtest" | "nosmp" | "nodma" | "nomce" | "noapm" | "nosplash" | "vga"
                )
                || key.starts_with("live-config")
                || key.starts_with("persistence")
                // One-boot instructions, never configuration: systemd.run runs a
                // command on this boot only. Carried into the installed system,
                // it would run again on every boot of it.
                || key.starts_with("systemd.run")
                || key == "systemd.unit")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The account live-config created for the live session.
///
/// Named on the command line as live-config.username, and live-config's own
/// default when it is not. Read from the command line because that is where
/// live-config read it from.
pub fn live_username(live: &str) -> String {
    tokens(live)
        .into_iter()
        .find_map(|t| {
            t.strip_prefix("live-config.username=")
                .or_else(|| t.strip_prefix("username="))
                .map(|v| v.trim_matches('"').to_string())
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "user".to_string())
}

/// Splits a kernel command line the way the kernel does: on whitespace, except
/// inside double quotes.
///
/// Splitting on whitespace alone turned live-config.user-fullname="Mario Rossi"
/// into two words, and the second — Rossi" — survived every filter and would
/// have landed in the installed system's command line as garbage.
fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The command line of the running system.
///
/// Read from /proc/cmdline rather than reconstructed from the profile, because
/// what matters is what this kernel was actually booted with — including
/// anything the person typed at the boot menu.
pub fn live_cmdline() -> String {
    std::fs::read_to_string("/proc/cmdline")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Everything that will be done, in order.
pub fn plan(layout: &Layout, target: &Disk) -> Result<Vec<Step>, Error> {
    let refusals = disk::refusals(target);
    if !refusals.is_empty() {
        return Err(Error::Refused(refusals));
    }
    if layout.username.trim().is_empty() {
        return Err(Error::Incomplete("the system needs a user name"));
    }
    if !username_is_valid(layout.username.trim()) {
        return Err(Error::Incomplete(
            "the user name must start with a lowercase letter and hold only lowercase letters, digits, - and _, 32 at most",
        ));
    }
    if username_is_taken(layout.username.trim(), &live_username(&layout.live_cmdline)) {
        return Err(Error::Incomplete("the user name is one the system uses for itself; choose another"));
    }
    if layout.hostname.trim().is_empty() {
        return Err(Error::Incomplete("the system needs a host name"));
    }
    if !hostname_is_valid(layout.hostname.trim()) {
        return Err(Error::Incomplete(
            "the host name may hold only letters, digits and -, 63 at most, and neither start nor end with -",
        ));
    }
    if !timezone_is_valid(layout.timezone()) {
        return Err(Error::Incomplete("the time zone is not a name from /usr/share/zoneinfo"));
    }

    let d = &layout.disk;
    let esp = layout.esp_partition();
    let rootpart = layout.root_partition();
    let rootdev = layout.root_device();
    let mut s = Vec::new();

    // ---- the disk ----------------------------------------------------------
    s.push(Step::wipe(
        format!("wipefs --all {d}"),
        "Removes the old signatures first. Leaving one behind leaves a disk that \
         two tools disagree about, and the one that is wrong is usually the \
         bootloader's.",
    ));
    s.push(Step::wipe(
        format!("sgdisk --zap-all {d}"),
        "Erases both GPT copies and the protective MBR. The backup table at the \
         end of the disk is the one that gets forgotten, and a stale backup is \
         what a firmware resurrects.",
    ));
    let table = if layout.encrypt {
        format!(
            "sgdisk --new=1:0:+{}M --typecode=1:ef00 --change-name=1:GRT-ESP \
             --new=2:0:+{}M --typecode=2:8300 --change-name=2:GRT-BOOT \
             --new=3:0:0 --typecode=3:8304 --change-name=3:GRT-ROOT {d}",
            layout.esp_mib, layout.boot_mib
        )
    } else {
        format!(
            "sgdisk --new=1:0:+{}M --typecode=1:ef00 --change-name=1:GRT-ESP \
             --new=2:0:0 --typecode=2:8304 --change-name=2:GRT-ROOT {d}",
            layout.esp_mib
        )
    };
    s.push(Step::wipe(
        table,
        "GPT: an EFI system partition, a plaintext /boot when the root is \
         encrypted, then the rest for the system. Type 8304 is the Linux x86-64 \
         root, which is what the discoverable-partitions specification expects \
         to find, and 8300 is a plain Linux filesystem.",
    ));
    // Every partition node checked by name, so a table the kernel has not taken
    // in fails here, with a reason, and not two steps later inside mkfs.
    let mut nodes = vec![esp.clone(), rootpart.clone()];
    if let Some(b) = layout.boot_partition() {
        nodes.insert(1, b);
    }
    let node_checks = nodes
        .iter()
        .map(|n| format!("test -b {n}"))
        .collect::<Vec<_>>()
        .join(" && ");
    s.push(Step::run(
        format!("udevadm settle; partx --update {d}; udevadm settle; {node_checks}"),
        "Makes sure the kernel has the new partitions before anything is written \
         to them. partx, not blockdev --rereadpt: blockdev asks the kernel to \
         re-read the whole table, which it refuses while anything holds a \
         partition open — and right after sgdisk, udev does. That is exactly how \
         the first real installation stopped, at this step, with \
         'BLKRRPART: Device or resource busy'. partx adds the partitions one by \
         one through BLKPG, the way partprobe does, and works on a busy disk; it \
         is in util-linux, which the image has.",
    ));

    // ---- the filesystems ---------------------------------------------------
    s.push(Step::run(
        format!("mkfs.vfat -F32 -n GRT-ESP {esp}"),
        "FAT32, because that is what UEFI firmware can read.",
    ));
    if layout.encrypt {
        s.push(Step::with_passphrase(
            format!(
                "cryptsetup luksFormat --type luks2 --cipher aes-xts-plain64 \
                 --key-size 512 --pbkdf argon2id --hash sha512 --batch-mode \
                 --key-file - {rootpart}"
            ),
            "LUKS2 with argon2id, which is memory-hard: a weaker key derivation \
             is where an offline attack on a stolen disk actually succeeds. The \
             passphrase arrives on standard input, never as an argument.",
        ));
        s.push(Step::with_passphrase(
            format!("cryptsetup open --key-file - {rootpart} {LUKS_NAME}"),
            "Opens it for the install. The same passphrase, the same way.",
        ));
    }
    if let Some(boot) = layout.boot_partition() {
        s.push(Step::run(
            format!("mkfs.ext4 -L GRT-BOOT {boot}"),
            "The plaintext /boot. ext4 because grub reads it without a module \
             that has to be loaded from somewhere first.",
        ));
    }
    s.push(Step::run(
        format!("mkfs.ext4 -L GRT-ROOT {rootdev}"),
        "ext4: the filesystem the kernel in this image supports best, and the \
         one a rescue disk from any year can read.",
    ));

    // ---- copy --------------------------------------------------------------
    s.push(Step::run(
        format!(
            "mkdir -p {MOUNT} && mount --bind {MOUNT} {MOUNT} && \
             mount --make-private {MOUNT} && mount {rootdev} {MOUNT}"
        ),
        "Mounts the new root under /target, on top of a private bind of /target \
         itself, so that nothing mounted here propagates into any other mount \
         namespace. systemd-udevd runs in one of its own, and the first complete \
         installation ended with cryptsetup refusing to close the container: \
         'still in use', and the one holder left was udevd's namespace, with \
         /target still mounted in it after the unmount here had succeeded. A \
         mount under a private parent is private, and is never copied there.",
    ));
    if let Some(boot) = layout.boot_partition() {
        s.push(Step::run(
            format!("mkdir -p {MOUNT}/boot && mount {boot} {MOUNT}/boot"),
            "Mounted before the ESP, because the ESP goes inside it: /boot/efi \
             under a /boot that is itself a mount point has to be mounted in \
             that order or the second mount lands on the wrong filesystem.",
        ));
    }
    s.push(Step::run(
        format!("mkdir -p {MOUNT}/boot/efi && mount {esp} {MOUNT}/boot/efi"),
        "The ESP goes inside it at the path the installed system will use, so \
         grub-install writes where fstab will later mount.",
    ));
    s.push(Step::run(
        format!(
            "rsync -aHAXx --numeric-ids \
             --exclude=/proc/* --exclude=/sys/* --exclude=/dev/* --exclude=/run/* \
             --exclude=/tmp/* --exclude=/media/* --exclude=/mnt/* --exclude={MOUNT} \
             / {MOUNT}/ || {{ r=$?; [ $r -eq 24 ] || exit $r; }}"
        ),
        "Copies the running system. Exit status 24 is accepted: it means a file \
         was deleted while the copy ran, which on a running desktop is ordinary. -x keeps it on the overlay mounted at /, so \
         the squashfs and the medium underneath are not copied twice; -H -A -X \
         keep hard links, ACLs and extended attributes, and the last of those is \
         where AppArmor and capabilities live.",
    ));

    // Everything below runs inside the new system, and nothing inside it works
    // without these. grub-install reads /sys to find the ESP and writes the
    // firmware boot entry through /sys/firmware/efi/efivars; update-initramfs
    // reads /proc/mounts to work out what the root filesystem is. A chroot
    // without them does not fail cleanly either: grub-install reports success
    // having written no boot entry at all.
    //
    // --rbind, not --bind: /dev and /sys have filesystems mounted inside them
    // (devpts, efivars) and a plain bind leaves them behind. --make-rslave so
    // unmounting /target later does not propagate back into the live system.
    s.push(Step::run(
        format!(
            "for fs in /dev /proc /sys /run; do \
               mount --rbind \"$fs\" {MOUNT}\"$fs\" && \
               mount --make-rslave {MOUNT}\"$fs\" || exit 1; \
             done"
        ),
        "Binds the kernel filesystems into the new system for the steps that \
         follow, and detaches them from the live session's mount propagation.",
    ));
    // ---- what makes it a different machine ---------------------------------
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/hostname"),
        body: format!("{}\n", layout.hostname.trim()),
        mode: 0o644,
        why: "The host name of the installed system, which is also what it \
              announces on every network it joins."
            .into(),
    });
    let tz = layout.timezone();
    s.push(Step::run(
        format!(
            "test -f {MOUNT}/usr/share/zoneinfo/{tz} && \
             ln -sfn /usr/share/zoneinfo/{tz} {MOUNT}/etc/localtime"
        ),
        "The time zone of the installed system: its clock, the panel's and every \
         file's time. The live system it was copied from runs on UTC.",
    ));
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/timezone"),
        body: format!("{tz}\n"),
        mode: 0o644,
        why: "The same name, where Debian's tools read it.".into(),
    });
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/fstab"),
        body: fstab(layout),
        mode: 0o644,
        why: "By UUID, never by device name: /dev/sda becomes /dev/sdb the day \
              another disk is plugged in, and a root device that moved is a \
              system that does not boot."
            .into(),
    });
    if layout.encrypt {
        s.push(Step::Write {
            path: format!("{MOUNT}/etc/crypttab"),
            body: crypttab(layout),
            mode: 0o644,
            why: if layout.discard {
                "TRIM is passed through, which the summary says leaks which \
                 blocks are in use."
            } else {
                "No discard: passing TRIM through LUKS tells anyone who can \
                 read the disk which blocks hold data and which do not."
            }
            .into(),
        });
    }
    s.push(Step::run(
        format!("rm -f {MOUNT}/etc/machine-id && : > {MOUNT}/etc/machine-id"),
        "The copied machine-id identifies this installation as the same machine \
         as every other one installed from this image, which is both a tracking \
         identifier and a DHCP collision. Emptied, not deleted: systemd \
         regenerates it on first boot only if the file exists.",
    ));

    // ---- the user ----------------------------------------------------------
    // The live session's account goes first, and this is the most important
    // block in the file. live-config creates it at boot with a known password
    // and writes "ALL=(ALL) NOPASSWD: ALL" for it into /etc/sudoers.d/live, and
    // the rsync above copies / — so without these two steps every installed
    // system, encrypted disk and all, would carry an administrator account that
    // needs no password. Read from live-config's own scripts in the image, not
    // assumed.
    let live_user = live_username(&layout.live_cmdline);
    s.push(Step::chroot(
        format!("userdel --remove {live_user} 2>/dev/null || true"),
        "Removes the live session's account and its home. It existed only so \
         the live system could log in without a password, and it has one that \
         is written down in live-config.",
    ));
    s.push(Step::run(
        format!(
            "rm -f {MOUNT}/etc/sudoers.d/live \
             {MOUNT}/usr/share/polkit-1/rules.d/sudo_on_live.rules"
        ),
        "And its two rules: passwordless sudo, and polkit's yes to every request \
         without a password. Both name that account, and would apply to an \
         installed one with the same name.",
    ));
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/hosts"),
        body: format!(
            "127.0.0.1\tlocalhost\n127.0.1.1\t{}\n::1\t\tlocalhost ip6-localhost ip6-loopback\n",
            layout.hostname.trim()
        ),
        mode: 0o644,
        why: "The new host name resolves to this machine. Without it the live \
              system's name stays in /etc/hosts, and sudo says it cannot \
              resolve its own host on every use."
            .into(),
    });
    s.push(Step::chroot(
        format!(
            "useradd --create-home --shell /bin/bash \
             --groups sudo,audio,video,plugdev,netdev {}",
            layout.username.trim()
        ),
        "A real account. The live system's user exists only because live-config \
         made it at boot and has no password worth keeping.",
    ));
    s.push(Step::Run {
        command: format!("chpasswd --root {MOUNT}"),
        why: "The password on standard input, as 'user:password'. Never an \
              argument, and never written to the answer file."
            .into(),
        destructive: false,
        stdin: Feed::UserPassword,
    });
    s.push(Step::run(
        format!(
            "rm -f {MOUNT}/etc/lightdm/lightdm.conf.d/*autologin* && \
             sed -i -E '/^[[:space:]]*autologin-user(-timeout)?[[:space:]]*=/d' {MOUNT}/etc/lightdm/lightdm.conf"
        ),
        "The live system logs in by itself, which is right for a system with no \
         password and wrong for one with an account. An installed system asks. \
         Two places: the image's own file, and lightdm.conf, where live-config \
         writes the live account's name at every boot.",
    ));

    // ---- make it bootable --------------------------------------------------
    s.push(Step::chroot(
        "apt-get purge -y live-boot live-boot-initramfs-tools live-config \
         live-config-systemd live-tools".to_string(),
        "live-boot's initramfs hook looks for a squashfs and a medium. Left \
         installed, the first boot of the installed system stops in an initramfs \
         shell looking for a USB stick that is no longer there.",
    ));
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/default/grub"),
        body: grub_default(layout),
        mode: 0o644,
        why: "The hardening on the live command line carried over. A hardened \
              live system that installs an unhardened one is a difference nobody \
              notices for months."
            .into(),
    });
    s.push(Step::Write {
        path: format!("{MOUNT}/etc/grub.d/06_grt_colours"),
        body: GRUB_COLOURS.to_string(),
        mode: 0o755,
        why: "Yellow on black, like the boot menu of the medium. Up to the Full \
              Beta the installed menu was Debian's cyan on blue: the colours were \
              set as GRUB_COLOR_NORMAL in /etc/default/grub, which Debian's \
              grub-mkconfig does not read, and its 05_debian_theme always wins."
            .into(),
    });
    s.push(Step::chroot(
        "update-initramfs -u -k all".to_string(),
        "Rebuilds the initramfs without live-boot and, when the disk is \
         encrypted, with the cryptsetup hook that asks for the passphrase.",
    ));
    s.push(Step::chroot(
        "grub-install --target=x86_64-efi --efi-directory=/boot/efi \
         --bootloader-id=GRT --uefi-secure-boot".to_string(),
        "Debian's signed shim and signed grub, so the installed system keeps the \
         Secure Boot chain the live image boots with. Without --uefi-secure-boot \
         grub-install writes its own unsigned binary and the machine stops \
         trusting its own disk.",
    ));
    s.push(Step::chroot(
        "grub-install --target=x86_64-efi --efi-directory=/boot/efi \
         --uefi-secure-boot --removable --no-nvram".to_string(),
        "The same signed shim and grub again, at EFI/BOOT/BOOTX64.EFI: the path \
         a firmware tries when it has no boot entry. Plenty of firmware loses \
         the entry the line above writes — after a battery change, an update, \
         or a move to another machine — and without this path the disk then \
         does not boot at all. Debian offers it as an option; here it is not \
         one.",
    ));
    s.push(Step::chroot(
        "update-grub".to_string(),
        "Writes the menu from the file above, which is the step that actually \
         puts the hardened command line into the boot entries.",
    ));

    // ---- finish ------------------------------------------------------------
    s.push(Step::run(
        format!("sync && umount -R {MOUNT} && (umount {MOUNT} 2>/dev/null || true)"),
        "Flushes and unmounts, in that order — the installed system and its \
         mounts, then the private bind they sat on.",
    ));
    if layout.encrypt {
        s.push(Step::run(
            format!("cryptsetup close {LUKS_NAME}"),
            "Closes the container. Left open, the passphrase-derived key stays in \
             kernel memory on a machine that is still running a live session.",
        ));
    }

    Ok(s)
}

fn fstab(layout: &Layout) -> String {
    let mut out = String::from(
        "# Written by the GRT installer. By UUID: device names move.\n\
         # <file system> <mount point> <type> <options> <dump> <pass>\n",
    );
    out.push_str(&format!(
        "UUID={ROOT_UUID} / ext4 defaults,noatime,errors=remount-ro 0 1\n"
    ));
    if layout.boot_partition().is_some() {
        out.push_str(&format!(
            "UUID={BOOT_UUID} /boot ext4 defaults,noatime 0 2\n"
        ));
    }
    out.push_str(&format!(
        "UUID={ESP_UUID} /boot/efi vfat umask=0077,shortname=winnt 0 2\n"
    ));
    // nosuid,nodev,noexec on /tmp: cheap, and it closes the oldest trick there
    // is, which is writing a program somewhere everyone can write and running it.
    out.push_str("tmpfs /tmp tmpfs rw,nosuid,nodev,noexec,size=2G 0 0\n");
    out
}

fn crypttab(layout: &Layout) -> String {
    let opts = if layout.discard { "luks,discard" } else { "luks" };
    format!(
        "# <target> <source> <key file> <options>\n\
         {LUKS_NAME} UUID={LUKS_UUID} none {opts}\n"
    )
}

/// A grub.d script after Debian's 05_debian_theme, so its colours are the last set.
const GRUB_COLOURS: &str = "#!/bin/sh\n\
# Written by the GRT installer: the boot menu in the system's yellow and black.\n\
# After 05_debian_theme, which sets Debian's cyan on blue.\n\
cat <<'EOF'\n\
set menu_color_normal=yellow/black\n\
set menu_color_highlight=black/yellow\n\
EOF\n";

fn grub_default(layout: &Layout) -> String {
    let cmdline = installed_cmdline(&layout.live_cmdline);
    format!(
        "# Written by the GRT installer.\n\
         GRUB_DEFAULT=0\n\
         GRUB_TIMEOUT=5\n\
         # The system's own name, from its os-release: the menu said \"GRT\n\
         # GNU/Linux\", and now says which of the two systems it starts.\n\
         GRUB_DISTRIBUTOR=`( . /etc/os-release && echo \"$NAME\" )`\n\
         GRUB_CMDLINE_LINUX_DEFAULT=\"quiet\"\n\
         GRUB_CMDLINE_LINUX=\"{cmdline}\"\n\
         # The firmware's text console, not GRUB's graphics. With gfxterm GRUB\n\
         # switched the screen to its own mode and the kernel was handed a\n\
         # framebuffer that no longer matched it: on QEMU's standard VGA every\n\
         # line after \"Loading initial ramdisk\", the passphrase prompt\n\
         # included, was unreadable (the full test of the guide, 9-02).\n\
         GRUB_TERMINAL=console\n\
         # The menu's colours are in /etc/grub.d/06_grt_colours: Debian's\n\
         # grub-mkconfig has no GRUB_COLOR_* settings.\n\
         # No GRUB_ENABLE_CRYPTODISK: /boot is plaintext, so grub reads the\n\
         # kernel without unlocking anything, and the initramfs asks for the\n\
         # passphrase once. See Layout::boot_mib for why that is the layout.\n"
    )
}

/// The whole plan as the summary screen shows it.
pub fn render(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| s.line())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_disk() -> Disk {
        Disk {
            path: "/dev/sda".into(),
            model: Some("Samsung SSD 860".into()),
            size_bytes: 256 * 1024 * 1024 * 1024,
            removable: false,
            read_only: false,
            mounted: vec![],
            carries_live_system: false,
            partitions: vec![],
        }
    }

    fn chik() -> Layout {
        Layout {
            disk: "/dev/sda".into(),
            encrypt: true,
            esp_mib: 512,
            boot_mib: 1024,
            discard: false,
            hostname: "chik".into(),
            username: "grt".into(),
            timezone: String::new(),
            live_cmdline: "BOOT_IMAGE=/live/vmlinuz-6.12 boot=live components quiet apparmor=1 security=apparmor \
                           slab_nomerge init_on_alloc=1 lockdown=confidentiality \
                           live-config.username=grt noeject mitigations=auto,nosmt"
                .into(),
        }
    }

    #[test]
    fn the_time_zone_is_written_and_defaults_to_utc() {
        let lines = |l: &Layout| -> Vec<String> {
            plan(l, &blank_disk()).unwrap().iter().map(|s| s.line()).collect()
        };
        let utc = lines(&chik());
        assert!(utc.iter().any(|l| l.contains("ln -sfn /usr/share/zoneinfo/Etc/UTC /target/etc/localtime")), "{utc:?}");
        assert!(utc.iter().any(|l| l.contains("/target/etc/timezone")));

        let mut rome = chik();
        rome.timezone = "Europe/Rome".into();
        let r = lines(&rome);
        assert!(r.iter().any(|l| l.contains("test -f /target/usr/share/zoneinfo/Europe/Rome")));
        assert!(r.iter().any(|l| l.contains("ln -sfn /usr/share/zoneinfo/Europe/Rome /target/etc/localtime")));
    }

    #[test]
    fn a_time_zone_that_is_not_a_zone_name_is_refused() {
        for bad in ["../../etc/shadow", "Europe/Rome; rm -rf /", "/Europe/Rome", "Europe//Rome", "Europe/.", "Europe/Rome x", "$(id)"] {
            assert!(!timezone_is_valid(bad), "{bad}");
            let mut l = chik();
            l.timezone = bad.into();
            assert!(plan(&l, &blank_disk()).is_err(), "{bad}");
        }
        for good in ["Etc/UTC", "Europe/Rome", "America/Argentina/Buenos_Aires", "Etc/GMT+5", "America/Port-au-Prince"] {
            assert!(timezone_is_valid(good), "{good}");
        }
    }

    #[test]
    fn a_name_useradd_would_refuse_is_refused_before_the_disk_is_touched() {
        for bad in ["Anna", "anna rossi", "1anna", "-anna", "anna;reboot", "$(id)", "anna:x", "àda", "root", "daemon"] {
            let mut l = chik();
            l.username = bad.into();
            assert!(plan(&l, &blank_disk()).is_err(), "{bad}");
        }
        // "grt" is the live account's own name, which is removed first.
        for good in ["grt", "anna", "anna-2", "a_b"] {
            let mut l = chik();
            l.username = good.into();
            assert!(plan(&l, &blank_disk()).is_ok(), "{good}");
        }
    }

    #[test]
    fn a_host_name_no_network_would_take_is_refused() {
        for bad in ["my laptop", "-grt", "grt-", "a.b", "grt;id"] {
            let mut l = chik();
            l.hostname = bad.into();
            assert!(plan(&l, &blank_disk()).is_err(), "{bad}");
        }
        assert!(hostname_is_valid("grt-2"));
    }

    #[test]
    fn a_refused_disk_cannot_be_planned_for() {
        let mut d = blank_disk();
        d.carries_live_system = true;
        let err = plan(&chik(), &d).unwrap_err();
        match err {
            Error::Refused(rs) => assert!(rs
                .iter()
                .any(|r| matches!(r, Refusal::CarriesLiveSystem { .. }))),
            other => panic!("expected a refusal, got {other}"),
        }
    }

    #[test]
    fn the_passphrase_is_never_in_a_command() {
        // The one test that would have to keep passing even if everything else
        // in this file were rewritten.
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let secret = "correct horse battery staple";
        let text = steps
            .iter()
            .map(|s| format!("{}{}", s.line(), s.why()))
            .collect::<String>();
        assert!(!text.contains(secret));
        // And the commands that need it say so, so the caller knows to feed it.
        let secret_steps: Vec<_> = steps
            .iter()
            .filter(|s| s.feed() != Feed::Nothing)
            .collect();
        assert_eq!(secret_steps.len(), 3, "luksFormat, open, and the password");
        assert_eq!(
            secret_steps
                .iter()
                .filter(|s| s.feed() == Feed::Passphrase)
                .count(),
            2,
            "the disk passphrase goes to cryptsetup twice and nowhere else"
        );
        for s in secret_steps {
            assert!(s.line().contains("--key-file -") || s.line().contains("chpasswd"));
        }
    }

    #[test]
    fn nvme_partitions_get_the_p() {
        assert_eq!(partition("/dev/sda", 2), "/dev/sda2");
        assert_eq!(partition("/dev/nvme0n1", 2), "/dev/nvme0n1p2");
        assert_eq!(partition("/dev/mmcblk0", 1), "/dev/mmcblk0p1");
    }

    #[test]
    fn grub_boots_quietly_on_the_firmware_console() {
        let g = grub_default(&chik());
        assert!(g.contains("GRUB_TERMINAL=console"), "{g}");
        assert!(g.contains("GRUB_CMDLINE_LINUX_DEFAULT=\"quiet\""), "{g}");
        assert!(!g.contains("BOOT_IMAGE"), "{g}");
        assert!(g.contains("GRUB_DISTRIBUTOR=`( . /etc/os-release && echo \"$NAME\" )`"), "{g}");
        assert!(!g.lines().any(|l| l.starts_with("GRUB_COLOR_")), "Debian ignores these: {g}");
    }

    #[test]
    fn the_boot_menu_is_yellow_on_black_after_debians_theme() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let i = steps.iter().position(|s| s.line().contains("/target/etc/grub.d/06_grt_colours")).expect("colours written");
        let j = steps.iter().position(|s| s.line().contains("update-grub")).expect("update-grub");
        assert!(i < j, "the colours must exist before update-grub runs");
        assert!(GRUB_COLOURS.starts_with("#!/bin/sh\n"));
        assert!(GRUB_COLOURS.contains("set menu_color_normal=yellow/black\n"));
        assert!(GRUB_COLOURS.contains("set menu_color_highlight=black/yellow\n"));
    }

    #[test]
    fn the_installed_command_line_drops_the_live_parts_and_keeps_the_hardening() {
        let line = installed_cmdline(&chik().live_cmdline);
        for gone in ["boot=live", "components", "live-config.username=grt", "quiet", "BOOT_IMAGE", "/live/", "noeject"] {
            assert!(!line.contains(gone), "{gone} should not survive: {line}");
        }
        for kept in [
            "apparmor=1",
            "security=apparmor",
            "slab_nomerge",
            "init_on_alloc=1",
            "lockdown=confidentiality",
            "mitigations=auto,nosmt",
        ] {
            assert!(line.contains(kept), "{kept} must survive: {line}");
        }
    }

    #[test]
    fn a_fail_safe_or_checking_start_leaves_nothing_behind_but_what_the_machine_needs() {
        let old = "boot=live components memtest noapic noapm nodma nomce nosmp nosplash vga=788";
        assert_eq!(installed_cmdline(old), "noapic");
        assert_eq!(installed_cmdline("boot=live components noapic nosplash vga=788 apparmor=1"), "noapic apparmor=1");
        assert_eq!(installed_cmdline("boot=live components apparmor=1 verify-checksums"), "apparmor=1");
    }

    #[test]
    fn fstab_and_crypttab_name_uuids_and_never_devices() {
        let l = chik();
        let f = fstab(&l);
        assert!(f.contains("UUID={{root_uuid}} /"));
        assert!(!f.contains("/dev/"), "a device name in fstab is a system that stops booting");
        let c = crypttab(&l);
        assert!(c.contains("UUID={{luks_uuid}}"));
        assert!(!c.contains("/dev/"));
    }

    #[test]
    fn chik_does_not_pass_trim_through_the_container() {
        assert!(!crypttab(&chik()).contains("discard"));
        let mut snek = chik();
        snek.discard = true;
        assert!(crypttab(&snek).contains("luks,discard"));
    }

    #[test]
    fn encryption_changes_the_root_device_and_nothing_else_about_booting() {
        let mut l = chik();
        assert_eq!(l.root_device(), "/dev/mapper/grt-root");
        l.encrypt = false;
        assert_eq!(l.root_device(), "/dev/sda2");
        let steps = plan(&l, &blank_disk()).unwrap();
        assert!(!steps.iter().any(|s| s.line().contains("cryptsetup")));
        assert!(!steps.iter().any(|s| matches!(s, Step::Write { path, .. } if path.ends_with("crypttab"))),
                "no crypttab for a system with nothing to unlock");
    }

    #[test]
    fn the_destructive_steps_come_first_and_are_marked() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let marked: Vec<String> = steps
            .iter()
            .filter(|s| matches!(s, Step::Run { destructive: true, .. }))
            .map(|s| s.line())
            .collect();
        assert!(marked[0].contains("wipefs"), "{marked:?}");
        assert!(marked.iter().all(|m| m.starts_with('!')));
    }

    #[test]
    fn the_live_system_is_taken_out_of_the_installed_one() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let text = render(&steps);
        assert!(text.contains("purge -y live-boot"), "{text}");
        assert!(text.contains("update-initramfs"));
        assert!(text.contains("--uefi-secure-boot"), "Secure Boot has to survive the install");
        assert!(text.contains("machine-id"), "a copied machine-id identifies the image, not the machine");
        assert!(text.contains("autologin"), "an installed system asks for a password");
    }

    #[test]
    fn the_kernel_filesystems_are_bound_before_anything_runs_in_the_chroot() {
        // Ordering is the whole of it: grub-install in a chroot with no /sys
        // writes no boot entry and still exits 0, so this cannot be caught by
        // checking whether the step ran.
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let bind = steps
            .iter()
            .position(|s| s.line().contains("--make-rslave"))
            .expect("the kernel filesystems are never bound");
        let first_chroot = steps
            .iter()
            .position(|s| matches!(s, Step::Chroot { .. }))
            .expect("nothing runs in the chroot");
        assert!(bind < first_chroot, "bind at {bind}, first chroot at {first_chroot}");
    }

    #[test]
    fn the_plan_only_calls_tools_the_image_has() {
        // Each of these was checked against the package manifest of a built
        // image. parted and partprobe are deliberately absent from the list.
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let text = render(&steps);
        assert!(!text.contains("partprobe"), "parted is not in the image");
        assert!(!text.contains("--rereadpt"), "BLKRRPART fails on a disk udev is probing");
        for tool in ["wipefs", "sgdisk", "partx", "mkfs.vfat", "mkfs.ext4",
                     "cryptsetup", "rsync", "grub-install", "update-initramfs"] {
            assert!(text.contains(tool), "{tool} is in the plan but was not found");
        }
    }

    #[test]
    fn an_encrypted_system_gets_a_plaintext_boot_and_the_root_moves_to_three() {
        let l = chik();
        assert_eq!(l.boot_partition().as_deref(), Some("/dev/sda2"));
        assert_eq!(l.root_partition(), "/dev/sda3");
        let steps = plan(&l, &blank_disk()).unwrap();
        let text = render(&steps);
        assert!(text.contains("--change-name=2:GRT-BOOT"), "{text}");
        assert!(text.contains("mkfs.ext4 -L GRT-BOOT /dev/sda2"));
        assert!(text.contains("luksFormat"), "the root, and only the root, is encrypted");
        assert!(text.contains("/dev/sda3"), "luksFormat has to address partition three");
        assert!(fstab(&l).contains("/boot ext4"));
    }

    #[test]
    fn without_encryption_there_is_no_boot_partition_at_all() {
        let mut l = chik();
        l.encrypt = false;
        assert_eq!(l.boot_partition(), None);
        assert_eq!(l.root_partition(), "/dev/sda2");
        let text = render(&plan(&l, &blank_disk()).unwrap());
        assert!(!text.contains("GRT-BOOT"));
        assert!(!fstab(&l).contains("/boot ext4"));
    }

    #[test]
    fn boot_is_mounted_before_the_esp_that_sits_inside_it() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let boot = steps.iter().position(|s| s.line().contains("mount /dev/sda2 /target/boot")).unwrap();
        let esp = steps.iter().position(|s| s.line().contains("/target/boot/efi")).unwrap();
        assert!(boot < esp, "mounting the ESP first puts it on the root filesystem, \
                             and then /boot mounts over the top and hides it");
    }

    #[test]
    fn grub_is_not_asked_to_do_cryptography() {
        // It can: luks2.mod in grub 2.12-9 carries argon2id. It is not asked to,
        // because the memory cost cryptsetup chooses is sized for an operating
        // system and grub has firmware memory.
        let g = grub_default(&chik());
        assert!(!g.contains("GRUB_ENABLE_CRYPTODISK=\"y\""), "{g}");
    }

    #[test]
    fn quoted_values_stay_whole_and_one_boot_instructions_are_dropped() {
        let live = r#"boot=live components live-config.user-fullname="Mario Rossi" apparmor=1 systemd.run="/bin/sh -c 'echo hi'" systemd.run_success_action=poweroff lockdown=confidentiality"#;
        let line = installed_cmdline(live);
        assert_eq!(line, "apparmor=1 lockdown=confidentiality", "{line}");
        assert!(!line.contains("Rossi"), "a fragment of a quoted value survived: {line}");
    }

    #[test]
    fn the_disk_boots_without_its_firmware_entry() {
        let text = render(&plan(&chik(), &blank_disk()).unwrap());
        assert!(text.contains("--removable --no-nvram"), "{text}");
        assert!(text.matches("grub-install").count() == 2);
    }

    #[test]
    fn the_live_account_and_its_passwordless_sudo_do_not_survive_the_install() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let text = render(&steps);
        assert!(text.contains("userdel --remove grt"), "{text}");
        assert!(text.contains("rm -f /target/etc/sudoers.d/live"), "{text}");
        assert!(text.contains("/target/usr/share/polkit-1/rules.d/sudo_on_live.rules"), "{text}");
        assert!(text.contains("/target/etc/lightdm/lightdm.conf"), "live-config writes the autologin there too");
        let del = steps.iter().position(|s| s.line().contains("userdel")).unwrap();
        let add = steps.iter().position(|s| s.line().contains("useradd")).unwrap();
        assert!(del < add, "a real account named like the live one would be deleted again");
        assert_eq!(live_username("boot=live live-config.username=grt"), "grt");
        assert_eq!(live_username("boot=live"), "user", "live-config's own default");
    }

    #[test]
    fn the_target_is_mounted_where_no_other_namespace_can_hold_it() {
        let steps = plan(&chik(), &blank_disk()).unwrap();
        let mount = steps
            .iter()
            .find(|s| s.line().contains("mount /dev/mapper/grt-root /target"))
            .expect("the root is mounted");
        let line = mount.line();
        let private = line.find("--make-private").expect("a private bind first");
        let root = line.find("mount /dev/mapper").unwrap();
        assert!(private < root, "{line}");
        let close = steps.iter().position(|s| s.line().contains("cryptsetup close")).unwrap();
        let umount = steps.iter().position(|s| s.line().contains("umount -R")).unwrap();
        assert!(umount < close, "the container is closed after everything on it is unmounted");
    }

    #[test]
    fn nothing_is_planned_without_a_user() {
        let mut l = chik();
        l.username = "  ".into();
        assert!(matches!(plan(&l, &blank_disk()), Err(Error::Incomplete(_))));
    }

    #[test]
    fn every_step_says_why() {
        // The summary screen is the last thing between a person and an erased
        // disk, and a step with no reason is a line nobody can judge.
        for s in plan(&chik(), &blank_disk()).unwrap() {
            assert!(s.why().len() > 20, "{}", s.line());
        }
    }
}
