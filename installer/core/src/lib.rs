// SPDX-License-Identifier: MIT
//! Shared by grt-installer-snek and grt-installer-chik.
//!
//! The two installers are separate programs with separate pages, and each ships
//! only in its own ISO. This crate is what they have in common on purpose: the
//! manifest, and the code that will write to disks. Two copies of a partitioner
//! would be two places for a bug that destroys somebody's data, each tested half
//! as much as one.

pub mod manifest;
pub mod disk;
pub mod answer;
pub mod firewall;
pub mod dns;
pub mod vpn;
pub mod network;
pub mod plan;
pub mod execute;
pub mod target;
pub mod install;
pub mod unattended;
pub mod record;
pub mod cli;
pub mod persistence;
pub mod nvidia;
pub mod permissions;

pub use manifest::{Entry, Manifest, State};
pub use disk::{Disk, Refusal};
pub use answer::{render as answer_file, Answers, Secret};
pub use firewall::Profile;
pub use network::{Choices, VpnChoice};
pub use plan::{plan, Action};
pub use execute::{run, Mode, Outcome, Status};
pub use target::{installed_cmdline, Layout, Step};

/// Where the manifest lives on an installed system.
pub const MANIFEST_PATH: &str = "/usr/share/grt/installer/software.yaml";

/// The flat apt repository on the medium. Everything the suite needs is here,
/// so installing a module works offline, behind a default-deny firewall.
pub const POOL_PATH: &str = "/usr/share/grt/pool";
