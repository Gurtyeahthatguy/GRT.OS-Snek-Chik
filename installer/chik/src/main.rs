// SPDX-License-Identifier: MIT
//! The GRT Chik OS installer.
//!
//! A separate program from the other system's: separate pages, separate
//! manifest view, and it ships only in the GRT Chik OS ISO. The GTK4 front end is not
//! written yet; this is the part that can already be exercised without a
//! display, so that the manifest and the plan are under test before any pixel
//! is drawn.

use grt_installer_core::{manifest::Manifest, plan, MANIFEST_PATH};

const PROFILE: &str = "chik";
const OS_NAME: &str = "GRT Chik OS";

fn main() -> std::process::ExitCode {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| MANIFEST_PATH.to_string());

    let manifest = match Manifest::load(std::path::Path::new(&path)) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{OS_NAME} installer: {e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    println!("{OS_NAME} — software");
    println!();
    for entry in manifest.for_profile(PROFILE) {
        let mark = if entry.state.selectable() { "[ ]" } else { "[—]" };
        let tail = if entry.state.selectable() {
            String::new()
        } else {
            // Never colour alone: the words carry the state for anyone who
            // cannot see the red, on a monochrome screen, or through a reader.
            "  (not ready)".to_string()
        };
        println!("  {mark} {:<18}{}{}", entry.name, entry.note, tail);
    }

    // What ticking every available box would do, shown as the commands
    // themselves rather than a paraphrase of them.
    let chosen: Vec<_> = manifest
        .for_profile(PROFILE)
        .filter(|e| e.state.selectable())
        .collect();
    match plan(&chosen) {
        Ok(actions) => {
            println!();
            println!("selecting all of the above would run:");
            for a in &actions {
                let net = if a.needs_network() { "  [needs network]" } else { "" };
                println!("  {}{}", a.command(), net);
            }
        }
        Err(e) => {
            eprintln!("cannot plan: {e}");
            return std::process::ExitCode::FAILURE;
        }
    }

    std::process::ExitCode::SUCCESS
}
