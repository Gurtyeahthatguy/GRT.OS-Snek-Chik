// SPDX-License-Identifier: MIT
//! GRT Settings: what each program may do, what the firewall lets out and
//! why, the camera and the microphone — on one page, for both systems.
//!
//! It shows everything and changes only what is safe to change from a window:
//! the microphone, which is the person's own. Everything else is changed where
//! it is decided: the network exceptions in GRT Software, which writes them
//! and shows the commands first; Flatpak permissions in Flatseal. AppArmor
//! profiles are never edited from here: a window that can loosen a program's
//! confinement is a window malware can click.
//!
//! It runs as the person, with no privileges and no network.
//!
//!     grt-settings [--screenshot FILE]

use grt_installer_core::permissions::{self, Camera};
use gtk::glib;
use gtk::prelude::*;
use std::path::Path;
use std::rc::Rc;

fn profile() -> String {
    std::fs::read_to_string("/etc/grt-os/profile").unwrap_or_default().trim().to_string()
}

fn os_name(profile: &str) -> &'static str {
    if profile == "chik" { "GRT Chik OS" } else { "GRT Snek OS" }
}

fn css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(
        "
        .grt-title { font-size: 20px; font-weight: bold; }
        .grt-section { font-size: 15px; font-weight: bold; color: #e6b800; }
        .grt-warn  { color: #ff7a45; }
        .grt-ok    { color: #9fd36b; }
        .grt-mono  { font-family: monospace; }
        .grt-card  { background: alpha(currentColor, 0.06); border-radius: 8px; padding: 10px; }
        .grt-window-title { font-family: \"UnifrakturMaguntia\", \"Old English Text MT\", serif;
                     font-size: 17px; font-weight: normal; color: #ffcc00; }
        .grt-subtitle { font-size: 11px; color: #e6b800; }
        button.suggested-action { background: #ffcc00; color: #0d0d0d; }
        ",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
}

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}

fn section(page: &gtk::Box, title: &str, intro: &str) -> gtk::Box {
    let h = label(title);
    h.add_css_class("grt-section");
    page.append(&h);
    if !intro.is_empty() {
        page.append(&label(intro));
    }
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    card.add_css_class("grt-card");
    page.append(&card);
    card
}

fn row(card: &gtk::Box, name: &str, what: &str, warn: bool) {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let n = label(name);
    n.set_width_chars(22);
    n.set_wrap(false);
    n.add_css_class("grt-mono");
    let w = label(what);
    w.set_hexpand(true);
    if warn {
        w.add_css_class("grt-warn");
    }
    b.append(&n);
    b.append(&w);
    card.append(&b);
}

fn programs_section(page: &gtk::Box) {
    let card = section(
        page,
        "Programs",
        "What each GRT program may do, read from its AppArmor profile in /etc/apparmor.d. \
         The profiles are enforced by the kernel and are not changed from here.",
    );
    // The image carries every GRT program's profile before the program is
    // installed; only the installed ones are listed.
    let progs: Vec<_> = permissions::programs(Path::new("/etc/apparmor.d"), Path::new("/usr/bin"))
        .into_iter()
        .filter(|p| p.installed)
        .collect();
    if progs.is_empty() {
        row(&card, "—", "no GRT program is installed (GRT Software installs them)", false);
    }
    for p in progs {
        let mut what = Vec::new();
        what.push(if p.no_network {
            "no network".to_string()
        } else {
            "may use the network: what leaves is what the firewall, below, lets out".to_string()
        });
        if !p.writes.is_empty() {
            what.push(format!("saves only in {}", p.writes.join(" and ")));
        }
        if p.reads_home {
            what.push("reads every home folder, to scan it".into());
        }
        if p.writes_home {
            what.push("may move a file anywhere in your home (its quarantine)".into());
        }
        row(&card, &p.name, &what.join("; "), !p.no_network);
    }
}

fn network_section(page: &gtk::Box) {
    let card = section(
        page,
        "What this machine may send out",
        "The firewall refuses everything it is not told to let out. Each file below is one \
         reason, in its own words. Change them in GRT Software: it writes these files, and \
         shows every command first.",
    );
    let ex = permissions::exceptions(Path::new("/etc/nftables.d"));
    if ex.is_empty() {
        row(&card, "—", "no exception files: nothing may leave", false);
    }
    for e in ex {
        row(&card, &e.file, &e.reason, false);
    }
    let open = gtk::Button::with_label("Change in GRT Software…");
    open.set_halign(gtk::Align::Start);
    open.connect_clicked(|_| {
        let _ = std::process::Command::new("/usr/libexec/grt/launch-installer").spawn();
    });
    page.append(&open);
}

fn devices_section(page: &gtk::Box, profile: &str) {
    let card = section(page, "Camera and microphone", "");
    match permissions::camera(Path::new("/etc/modprobe.d"), Path::new("/dev")) {
        Camera::Blocked { by } => row(
            &card,
            "camera",
            &format!("off: the USB camera driver cannot load on this system ({by})"),
            false,
        ),
        Camera::Devices(d) if d.is_empty() => row(&card, "camera", "none connected", false),
        Camera::Devices(d) => row(
            &card,
            "camera",
            &format!(
                "{} — any program you run can use it; Flatpak programs only with the device permission",
                d.join(", ")
            ),
            true,
        ),
    }
    let mic_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let n = label("microphone");
    n.set_width_chars(22);
    n.set_wrap(false);
    n.add_css_class("grt-mono");
    let state = label("");
    state.set_hexpand(true);
    let toggle = gtk::Button::new();
    mic_row.append(&n);
    mic_row.append(&state);
    mic_row.append(&toggle);
    card.append(&mic_row);
    let chik = profile == "chik";
    let refresh: Rc<dyn Fn()> = {
        let (state, toggle) = (state.clone(), toggle.clone());
        Rc::new(move || match permissions::mic_muted() {
            Some(true) => {
                state.set_text(if chik { "muted (as at every start on this system)" } else { "muted" });
                state.remove_css_class("grt-warn");
                toggle.set_label("Unmute");
                toggle.set_sensitive(true);
            }
            Some(false) => {
                state.set_text("live: any program you run can hear it");
                state.add_css_class("grt-warn");
                toggle.set_label("Mute");
                toggle.set_sensitive(true);
            }
            None => {
                state.set_text("none found");
                state.remove_css_class("grt-warn");
                toggle.set_label("Mute");
                toggle.set_sensitive(false);
            }
        })
    };
    refresh();
    let r = refresh.clone();
    toggle.connect_clicked(move |b| {
        let mute = b.label().as_deref() == Some("Mute");
        if let Err(e) = permissions::set_mic_muted(mute) {
            eprintln!("grt-settings: {e}");
        }
        r();
    });
}

fn flatpak_section(page: &gtk::Box) {
    let card = section(
        page,
        "Flatpak programs",
        "Their permissions as Flatpak applies them, the system's restrictions included. \
         Change them in Flatseal.",
    );
    let apps = permissions::flatpak_apps();
    if apps.is_empty() {
        row(&card, "—", "no Flatpak program installed", false);
    }
    for a in apps {
        let l = label(&format!("{}\n{}", a.id, a.permissions));
        l.add_css_class("grt-mono");
        l.set_selectable(true);
        card.append(&l);
    }
    let flatseal = "com.github.tchx84.Flatseal";
    let installed = permissions::flatpak_apps().iter().any(|a| a.id == flatseal);
    let open = gtk::Button::with_label(if installed { "Open Flatseal" } else { "Flatseal is not installed (GRT Software offers it)" });
    open.set_halign(gtk::Align::Start);
    open.set_sensitive(installed);
    open.connect_clicked(move |_| {
        let _ = std::process::Command::new("flatpak").args(["run", flatseal]).spawn();
    });
    page.append(&open);
}

fn build(app: &gtk::Application, profile: &str, screenshot: Option<String>) {
    css();
    let name = os_name(profile);
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(format!("{name} — settings"))
        .default_width(820)
        .default_height(620)
        .build();
    let header = gtk::HeaderBar::new();
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    titles.set_valign(gtk::Align::Center);
    let title = gtk::Label::new(Some(&format!("{name} — settings")));
    title.add_css_class("grt-window-title");
    let subtitle = gtk::Label::new(Some("shows everything; changes only what is safe from here"));
    subtitle.add_css_class("grt-subtitle");
    titles.append(&title);
    titles.append(&subtitle);
    header.set_title_widget(Some(&titles));
    window.set_titlebar(Some(&header));

    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    let h = label("Permissions");
    h.add_css_class("grt-title");
    page.append(&h);
    programs_section(&page);
    network_section(&page);
    devices_section(&page, profile);
    if profile == "snek" {
        flatpak_section(&page);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&page)
        .build();
    window.set_child(Some(&scroll));
    window.present();

    if let Some(path) = screenshot {
        let window = window.clone();
        let app = app.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(2500), move || {
            save_png(&window, &path);
            app.quit();
        });
    }
}

fn save_png(window: &gtk::ApplicationWindow, path: &str) {
    let (w, h) = (window.width().max(1), window.height().max(1));
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let (Some(node), Some(native)) = (snapshot.to_node(), window.native()) else {
        eprintln!("nothing to render");
        return;
    };
    let Some(renderer) = native.renderer() else {
        eprintln!("no renderer");
        return;
    };
    match renderer.render_texture(&node, None).save_to_png(path) {
        Ok(()) => println!("wrote {path}"),
        Err(e) => eprintln!("could not write {path}: {e}"),
    }
}

fn main() -> glib::ExitCode {
    let mut screenshot = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--screenshot" => screenshot = args.next(),
            "--help" | "-h" => {
                println!("usage: grt-settings [--screenshot FILE]");
                return glib::ExitCode::SUCCESS;
            }
            other => {
                eprintln!("grt-settings: unknown argument {other}");
                return glib::ExitCode::FAILURE;
            }
        }
    }
    let profile = profile();
    let app = gtk::Application::builder()
        .application_id(format!("org.grt.settings.{}", if profile.is_empty() { "unknown" } else { &profile }))
        .build();
    app.connect_activate(move |app| build(app, &profile, screenshot.clone()));
    app.run_with_args::<&str>(&[])
}
