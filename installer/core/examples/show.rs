// SPDX-License-Identifier: MIT
//! Prints the installation plan, so it can be read without a disk to lose.
//!
//!   cargo run -p grt-installer-core --example show
fn main() {
    let layout = grt_installer_core::target::Layout {
        disk: "/dev/sda".into(),
        encrypt: true,
        esp_mib: 512,
        boot_mib: 1024,
        discard: false,
        hostname: "chik".into(),
        username: "grt".into(),
        timezone: String::new(),
        live_cmdline: "boot=live components quiet apparmor=1 security=apparmor \
                       slab_nomerge lockdown=confidentiality live-config.username=grt"
            .into(),
    };
    let disk = grt_installer_core::disk::Disk {
        path: "/dev/sda".into(),
        model: Some("Samsung SSD 860".into()),
        size_bytes: 256 * 1024 * 1024 * 1024,
        removable: false,
        read_only: false,
        mounted: vec![],
        carries_live_system: false,
        partitions: vec![],
    };
    for (i, step) in grt_installer_core::target::plan(&layout, &disk)
        .expect("the example disk is a candidate")
        .iter()
        .enumerate()
    {
        println!("{:>2}. {}", i + 1, step.line());
    }
}
