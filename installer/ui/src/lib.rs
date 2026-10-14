// SPDX-License-Identifier: MIT
//! The window both installers are built from.
//!
//! The two programs keep their own pages — Snek's installer never renders
//! Chik's and neither knows the other exists — but a disk chooser and a
//! software list are the same widget twice, and a widget that writes to disks
//! is not something to have two of. So the parts live here and each binary
//! composes its own `Wizard`.
//!
//! Nothing in this file decides anything. Every refusal, every command and
//! every default comes from `grt_installer_core`, which is where the tests are.
//! A user interface that makes its own judgements is a second set of rules to
//! keep in step with the first.

use grt_installer_core::answer::Secret;
use grt_installer_core::disk::{self, Disk};
use grt_installer_core::execute::Mode;
use grt_installer_core::firewall::{self, Choices, Dns, Profile, Vpn};
use grt_installer_core::install::{self, Credentials, Outcome};
use grt_installer_core::manifest::{Manifest, State};
use grt_installer_core::target::{self, Layout};
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// What differs between the two installers at the level of the window.
pub struct Branding {
    /// "GRT Snek OS" or "GRT Chik OS".
    pub os_name: &'static str,
    /// The profile name the manifest filters on, and what /etc/grt-os/profile
    /// holds on the running system.
    pub profile: &'static str,
    /// Chik encrypts by default and Snek offers it. The box is ticked
    /// accordingly, and either way the person can change it.
    pub encrypt_by_default: bool,
    /// Passing TRIM through LUKS tells anyone who can read the disk which
    /// blocks are in use. Chik says no; Snek offers it for the sake of cheap
    /// SSDs.
    pub offer_discard: bool,
}

/// How the window is run. `screenshot` exists so a page can be looked at
/// without a machine to install onto: the window renders itself to a PNG and
/// exits. That is how these pages are reviewed.
#[derive(Default)]
pub struct Options {
    pub screenshot: Option<String>,
    /// Which page to render: welcome, software, target, account, summary.
    pub page: Option<String>,
}

struct Setup {
    dns: Dns,
    vpn_name: String,
    vpn_endpoint: String,
    vpn_port: String,
    virustotal: bool,
    disk: Option<usize>,
    encrypt: bool,
    discard: bool,
    passphrase: String,
    passphrase_again: String,
    username: String,
    hostname: String,
    password: String,
    password_again: String,
    chosen: BTreeSet<String>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            // The system default is what the machine does already, and the page
            // says what it costs rather than choosing for the person.
            dns: Dns::SystemDefault,
            vpn_name: String::new(),
            vpn_endpoint: String::new(),
            vpn_port: "51820".into(),
            virustotal: false,
            disk: None,
            encrypt: false,
            discard: false,
            passphrase: String::new(),
            passphrase_again: String::new(),
            username: String::new(),
            hostname: String::new(),
            password: String::new(),
            password_again: String::new(),
            chosen: BTreeSet::new(),
        }
    }
}

impl Setup {
    /// The choices as the rule generator wants them.
    fn choices(&self, profile: Profile) -> Choices {
        let endpoint = self.vpn_endpoint.trim();
        Choices {
            profile,
            dns: self.dns.clone(),
            vpn: if endpoint.is_empty() {
                Vpn::None
            } else {
                Vpn::Provider {
                    name: if self.vpn_name.trim().is_empty() {
                        "VPN".to_string()
                    } else {
                        self.vpn_name.trim().to_string()
                    },
                    endpoint: endpoint.to_string(),
                    // An unparseable port is WireGuard's, which is what almost
                    // every provider uses, rather than a refusal in a field
                    // somebody left half-typed.
                    port: self.vpn_port.trim().parse().unwrap_or(51820),
                }
            },
            virustotal: self.virustotal,
        }
    }
}

pub struct Wizard {
    app_id: String,
    branding: Branding,
    manifest: Manifest,
    /// /proc/cmdline of the running system, which the installed system's
    /// command line is derived from.
    live_cmdline: String,
    disks: Vec<Disk>,
}

impl Wizard {
    pub fn new(
        app_id: &str,
        branding: Branding,
        manifest: Manifest,
        live_cmdline: String,
        disks: Vec<Disk>,
    ) -> Self {
        Self {
            app_id: app_id.to_string(),
            branding,
            manifest,
            live_cmdline,
            disks,
        }
    }

    pub fn run(self, options: Options) -> i32 {
        let app = gtk::Application::builder()
            .application_id(&self.app_id)
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        let me = Rc::new(self);
        let opts = Rc::new(options);
        app.connect_activate(move |app| {
            let me = me.clone();
            let opts = opts.clone();
            build(app, me, opts);
        });
        // The arguments are ours, not GTK's: it would try to open them as files.
        app.run_with_args::<&str>(&[]).into()
    }
}

fn css() {
    let provider = gtk::CssProvider::new();
    // Yellow on black, the colours of the flag on the desktop and of the boot
    // menu, kept to the chrome: a form in which every field is yellow is a form
    // nobody can read.
    provider.load_from_data(
        "
        .grt-title { font-size: 20px; font-weight: bold; }
        .grt-step  { color: #b58900; font-weight: bold; }
        .grt-warn  { color: #cb4b16; }
        .grt-mono  { font-family: monospace; }
        .grt-card  { background: alpha(currentColor, 0.04); border-radius: 8px; padding: 10px; }
        ",
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

/// The branding's profile name as the rule generator spells it.
fn fw_profile(profile: &str) -> Profile {
    if profile == "chik" {
        Profile::Chik
    } else {
        Profile::Snek
    }
}

/// Where an exception file goes. The base ruleset includes this directory, so
/// a file appearing here is a rule the next reload will apply.
const NFT_DIR: &str = "/etc/nftables.d";

fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.add_css_class("grt-title");
    l
}

fn body(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}

fn page() -> gtk::Box {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    b
}

fn build(app: &gtk::Application, w: Rc<Wizard>, opts: Rc<Options>) {
    css();
    let setup = Rc::new(RefCell::new(Setup {
        encrypt: w.branding.encrypt_by_default,
        hostname: w.branding.profile.to_string(),
        ..Default::default()
    }));

    // The window's own icon, in the task bar and the alt-tab list. GTK finds it
    // by name in the icon theme, which is why the image ships
    // hicolor/*/apps/grt-software.png: a name with no file behind it is not an
    // error, it is a blank square.
    gtk::Window::set_default_icon_name("grt-software");

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(format!("{} — install", w.branding.os_name))
        .default_width(820)
        .default_height(620)
        .build();

    let header = gtk::HeaderBar::new();
    let subtitle = gtk::Label::new(Some("nothing is written until the summary says so"));
    subtitle.add_css_class("grt-step");
    header.set_title_widget(Some(&subtitle));
    window.set_titlebar(Some(&header));

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .vexpand(true)
        .build();

    let log = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .cursor_visible(false)
        .build();

    stack.add_named(&welcome_page(&w), Some("welcome"));
    if w.branding.profile == "chik" {
        stack.add_named(&threat_page(), Some("threat"));
    }
    stack.add_named(&software_page(&w, setup.clone()), Some("software"));
    stack.add_named(&firewall_page(&w, setup.clone()), Some("firewall"));
    stack.add_named(&gpu_page(&w), Some("gpu"));
    stack.add_named(&target_page(&w, setup.clone()), Some("target"));
    stack.add_named(&account_page(setup.clone()), Some("account"));
    stack.add_named(&summary_page(&w, setup.clone(), &stack), Some("summary"));
    let (run_widget, start_button) = run_page(&w, setup.clone(), &log);
    stack.add_named(&run_widget, Some("run"));

    let nav = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .margin_bottom(14)
        .margin_start(18)
        .margin_end(18)
        .halign(gtk::Align::End)
        .build();
    let back = gtk::Button::with_label("Back");
    let next = gtk::Button::with_label("Next");
    next.add_css_class("suggested-action");
    nav.append(&back);
    nav.append(&next);

    let order: Vec<&'static str> = if w.branding.profile == "chik" {
        vec!["welcome", "threat", "software", "firewall", "gpu", "target", "account", "summary", "run"]
    } else {
        vec!["welcome", "software", "firewall", "gpu", "target", "account", "summary", "run"]
    };
    let move_by = {
        let stack = stack.clone();
        move |delta: i32| {
            let current = stack
                .visible_child_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "welcome".into());
            let i = order.iter().position(|p| *p == current).unwrap_or(0) as i32;
            let j = (i + delta).clamp(0, order.len() as i32 - 1) as usize;
            stack.set_visible_child_name(order[j]);
        }
    };
    {
        let move_by = move_by.clone();
        back.connect_clicked(move |_| move_by(-1));
    }
    {
        let move_by = move_by.clone();
        next.connect_clicked(move |_| move_by(1));
    }

    let outer = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    outer.append(&stack);
    outer.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    outer.append(&nav);
    window.set_child(Some(&outer));

    if let Some(name) = opts.page.as_deref() {
        stack.set_visible_child_name(name);
    }
    window.present();

    // A portrait of the last page with an empty log would say nothing about
    // whether the button is wired to anything, so in that one case it is
    // pressed first. It is a dry run: the checkbox on that page starts ticked.
    if opts.screenshot.is_some() && opts.page.as_deref() == Some("run") {
        start_button.emit_clicked();
    }

    // The self-portrait: render the window to a PNG once it has been mapped,
    // then leave. Reviewing a page should not need a disk to install onto.
    if let Some(path) = opts.screenshot.clone() {
        let window = window.clone();
        let app = app.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || {
            save_png(&window, &path);
            app.quit();
        });
    }
}

fn save_png(window: &gtk::ApplicationWindow, path: &str) {
    let width = window.width().max(1);
    let height = window.height().max(1);
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, width as f64, height as f64);
    let Some(node) = snapshot.to_node() else {
        eprintln!("nothing to render");
        return;
    };
    let Some(native) = window.native() else {
        eprintln!("the window has no native surface to render with");
        return;
    };
    let Some(renderer) = native.renderer() else {
        eprintln!("no renderer");
        return;
    };
    let texture = renderer.render_texture(&node, None);
    match texture.save_to_png(path) {
        Ok(()) => println!("wrote {path}"),
        Err(e) => eprintln!("could not write {path}: {e}"),
    }
}

fn welcome_page(w: &Wizard) -> gtk::Box {
    let p = page();
    p.append(&heading(w.branding.os_name));
    p.append(&body(
        "This installs programs onto the system you are running, and can install \
         the system itself onto a disk.\n\n\
         Every program is a separate choice: there is no bundle. Everything comes \
         from a repository on this medium, so it works with no network at all.",
    ));
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    card.add_css_class("grt-card");
    card.append(&body(
        "Nothing is written to any disk until the summary page, which lists every \
         command first. Until then you can go back.",
    ));
    p.append(&card);
    p
}

/// Chik only, and first: what this system does and does not protect against.
///
/// The design is explicit that someone who needs Tails or Qubes should learn it
/// here, before installing, and not from a forum thread afterwards.
fn threat_page() -> gtk::Box {
    let p = page();
    p.append(&heading("What GRT Chik OS protects against, and what it does not"));
    p.append(&body(
        "It defends a laptop that may be lost, stolen or inspected, against software \
         that would phone home, and against the network it happens to be on. \
         Nothing leaves without an explicit rule; the disk can be encrypted; \
         programs are confined by AppArmor; the kernel runs locked down, with \
         module signing enforced, the IOMMU on and SMT off; the camera and \
         Bluetooth are absent rather than switched off; the hardware address \
         changes per network; the live system forgets everything at power-off \
         unless you choose otherwise.",
    ));
    let not = body(
        "It does not make you anonymous: traffic leaves from your connection unless \
         you choose a VPN, and a VPN moves trust rather than removing it. It cannot \
         protect a machine that is running and unlocked in someone else's hands, \
         firmware that is already compromised, or what you choose to do online. \
         And it is not built to withstand an adversary with a state's resources.",
    );
    not.add_css_class("grt-warn");
    p.append(&not);
    p.append(&body(
        "If that last adversary is yours, use Tails — amnesic, with everything \
         through Tor — or Qubes OS, which separates everything you do into virtual \
         machines. They are the right answer to that threat, and this is not.",
    ));
    p
}

/// Information, not a choice, on both systems.
///
/// The proprietary drivers are not on this medium: they come from Debian's
/// non-free archive over the network, build a kernel module, and under Secure
/// Boot need that module signed with a key you enroll yourself. A page that
/// offered them here would be a page offering a plan.
fn gpu_page(w: &Wizard) -> gtk::Box {
    let p = page();
    p.append(&heading("Graphics drivers"));
    p.append(&body(
        "This system uses the open-source drivers — amdgpu, i915, nouveau — with the \
         firmware AMD and NVIDIA graphics need, all of it on this medium.",
    ));
    if w.branding.profile == "chik" {
        let k = body(
            "The proprietary NVIDIA and AMD drivers are not installed, and this page does \
             not offer them: they are closed binaries running inside the kernel, outside \
             every sandbox this system has. That choice is made here, and shown rather \
             than asked.",
        );
        k.add_css_class("grt-warn");
        p.append(&k);
    } else {
        p.append(&body(
            "Most games on an NVIDIA card need the proprietary driver. It is not on this \
             medium and this installer does not install it: it comes from Debian's \
             non-free archive over the network, builds a kernel module, and with Secure \
             Boot on needs that module signed with a key you enroll. When you want it, \
             after installing: sudo apt install nvidia-driver, from a terminal, with the \
             non-free archive enabled — and know that it is a closed binary in the \
             kernel, covered by no sandbox.",
        ));
    }
    p
}

fn software_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("Programs"));
    p.append(&body(
        "The first GRT program you pick brings WebKitGTK and eighteen other \
         packages from the medium — a browser engine, on a system that forbids \
         runtime code generation everywhere else. That is the suite's \
         architecture, and it is said here rather than after the fact. Pick none \
         and none of it arrives. Firefox, at the top, is the system's browser; \
         nothing here needs the network unless its note says so.",
    ));

    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    list.add_css_class("boxed-list");

    for entry in w.manifest.for_profile(w.branding.profile) {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        let ready = entry.state == State::Available;
        let check = gtk::CheckButton::with_label(&entry.name);
        check.set_sensitive(ready);
        if !ready {
            // Red alone is not enough: the word is here too, and the control is
            // disabled, so the state survives colour blindness and a screen
            // reader both.
            let tag = gtk::Label::new(Some("not ready"));
            tag.set_xalign(0.0);
            tag.add_css_class("grt-warn");
            row.append(&check);
            row.append(&tag);
        } else {
            row.append(&check);
        }
        if !entry.note.is_empty() {
            let n = body(&entry.note);
            n.add_css_class("dim-label");
            row.append(&n);
        }
        if entry.flatpak.is_some() {
            let n = body("Needs the network: this one is a Flatpak, not on the medium.");
            n.add_css_class("grt-warn");
            row.append(&n);
        }

        let id = entry.id.clone();
        let setup = setup.clone();
        check.connect_toggled(move |c| {
            let mut s = setup.borrow_mut();
            if c.is_active() {
                s.chosen.insert(id.clone());
            } else {
                s.chosen.remove(&id);
            }
        });
        list.append(&row);
    }

    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&list)
            .build(),
    );
    p
}

fn firewall_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("Where this machine may talk"));
    p.append(&body(
        "Both directions are refused by default, and every exception is a file of \
         its own. These choices write those files; until they do, the image has \
         only the base one.",
    ));

    p.append(&body("Name resolution"));
    // There is no choice of resolver here, deliberately. This page used to offer
    // Quad9, Cloudflare and Mullvad, and choosing one changed a firewall rule
    // and nothing else: the image has no resolver that speaks DNS over TLS, so
    // the system went on asking the network's own server in plaintext while the
    // record said "encrypted". A choice that does nothing is worse than none.
    // It comes back when systemd-resolved is in the image and doing DoT.
    p.append(&body(
        "Names are resolved by the server the network hands out, over plaintext \
         port 53: anyone on the same network can see which names this machine \
         looks up.",
    ));
    let dns_note = body(
        "Encrypted DNS is not built yet. The resolvers the design names — Quad9, \
         Cloudflare, Mullvad — are not offered here until choosing one really \
         changes how this machine resolves names, rather than only a firewall rule.",
    );
    dns_note.add_css_class("grt-warn");
    p.append(&dns_note);

    p.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    p.append(&body("VPN. Leave the endpoint empty for none."));
    let grid = gtk::Grid::builder().row_spacing(6).column_spacing(10).build();
    let name = gtk::Entry::builder().placeholder_text("Provider name").build();
    let endpoint = gtk::Entry::builder()
        .placeholder_text("Endpoint host or address")
        .hexpand(true)
        .build();
    let port = gtk::Entry::builder().text("51820").max_width_chars(6).build();
    grid.attach(&name, 0, 0, 1, 1);
    grid.attach(&endpoint, 1, 0, 1, 1);
    grid.attach(&port, 2, 0, 1, 1);
    p.append(&grid);

    if firewall::kill_switch_required(fw_profile(w.branding.profile)) {
        let k = body(
            "A kill switch comes with it and cannot be turned off here: if the \
             tunnel is down, nothing leaves at all. A VPN that leaks quietly when \
             it drops is worse than no VPN, because you would believe you were \
             covered.",
        );
        k.add_css_class("grt-warn");
        p.append(&k);
    }

    p.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let vt = gtk::CheckButton::with_label(
        "Let GRT Sentry look hashes up at VirusTotal (sends a hash of each unknown file)",
    );
    p.append(&vt);
    p.append(&body(
        "Off unless you turn it on, and it only matters if you install Sentry. \
         Everything else Sentry does — hashing, the process and socket monitor, \
         offline GeoIP — needs no network at all.",
    ));

    {
        let setup = setup.clone();
        let (n, e, pt, v) = (name.clone(), endpoint.clone(), port.clone(), vt.clone());
        let update = move || {
            let mut s = setup.borrow_mut();
            s.vpn_name = n.text().to_string();
            s.vpn_endpoint = e.text().to_string();
            s.vpn_port = pt.text().to_string();
            s.virustotal = v.is_active();
        };
        let u1 = update.clone();
        name.connect_changed(move |_| u1());
        let u2 = update.clone();
        endpoint.connect_changed(move |_| u2());
        let u3 = update.clone();
        port.connect_changed(move |_| u3());
        let u4 = update.clone();
        vt.connect_toggled(move |_| u4());
    }
    p
}

fn target_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("Install this system to a disk"));
    p.append(&body(
        "Optional. Skip this page to keep using the live system and only install \
         programs.",
    ));

    let (ok, refused) = disk::candidates(&w.disks);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    list.add_css_class("boxed-list");

    // The indices are into the whole list, which is what Setup stores: the
    // candidate list is a filtered view and storing its index would select the
    // wrong disk the moment something becomes a candidate.
    let mut index_of_row: Vec<usize> = Vec::new();
    for d in &ok {
        let whole = w.disks.iter().position(|x| x.path == d.path).unwrap_or(0);
        index_of_row.push(whole);
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        let title = gtk::Label::new(Some(&format!("{}  —  {}", d.path, d.describe())));
        title.set_xalign(0.0);
        row.append(&title);
        let what = if d.partitions.is_empty() {
            "empty".to_string()
        } else {
            format!(
                "{} existing partition(s), all of which will be erased",
                d.partitions.len()
            )
        };
        let sub = body(&what);
        sub.add_css_class("dim-label");
        row.append(&sub);
        list.append(&row);
    }

    let scroller = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .child(&list)
        .build();
    if ok.is_empty() {
        // Hidden rather than empty: an empty box that fills the page looks like
        // something that failed to load, and what happened is that every disk
        // in this machine was refused — which the reasons below say.
        scroller.set_visible(false);
        let none = body("No disk here can be installed onto.");
        none.add_css_class("grt-warn");
        p.append(&none);
    }
    p.append(&scroller);

    {
        let setup = setup.clone();
        let map = index_of_row.clone();
        list.connect_row_selected(move |_, row| {
            let mut s = setup.borrow_mut();
            s.disk = row
                .and_then(|r| map.get(r.index() as usize).copied());
        });
    }

    for (d, reasons) in &refused {
        let title = body(&format!("{} — {}", d.path, d.describe()));
        title.add_css_class("grt-warn");
        p.append(&title);
        for r in reasons {
            // The reason names the partition itself, so the disk is said once,
            // above, rather than repeated in front of every line.
            let l = body(&format!("    {r}"));
            l.add_css_class("dim-label");
            p.append(&l);
        }
    }

    let enc = gtk::CheckButton::with_label("Encrypt the system (LUKS2, argon2id)");
    enc.set_active(setup.borrow().encrypt);
    p.append(&enc);

    let pass = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Passphrase")
        .build();
    let again = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Passphrase again")
        .build();
    p.append(&pass);
    p.append(&again);
    let mismatch = body("The two passphrases are not the same.");
    mismatch.add_css_class("grt-warn");
    mismatch.set_visible(false);
    p.append(&mismatch);

    p.append(&body(
        "/boot stays unencrypted and the passphrase is asked once, at boot, by the \
         initramfs. The kernel version is readable by someone holding the disk; \
         everything else is not.",
    ));

    if w.branding.offer_discard {
        let discard = gtk::CheckButton::with_label(
            "Pass TRIM through to the disk (faster on SSDs, and reveals which blocks are in use)",
        );
        let setup = setup.clone();
        discard.connect_toggled(move |c| setup.borrow_mut().discard = c.is_active());
        p.append(&discard);
    }

    {
        let setup = setup.clone();
        let pass2 = pass.clone();
        let again2 = again.clone();
        let mismatch2 = mismatch.clone();
        let update = move || {
            let mut s = setup.borrow_mut();
            s.passphrase = pass2.text().to_string();
            s.passphrase_again = again2.text().to_string();
            mismatch2.set_visible(
                !s.passphrase_again.is_empty() && s.passphrase != s.passphrase_again,
            );
        };
        let u1 = update.clone();
        pass.connect_changed(move |_| u1());
        let u2 = update.clone();
        again.connect_changed(move |_| u2());
    }
    {
        let setup = setup.clone();
        let pass = pass.clone();
        let again = again.clone();
        enc.connect_toggled(move |c| {
            setup.borrow_mut().encrypt = c.is_active();
            pass.set_sensitive(c.is_active());
            again.set_sensitive(c.is_active());
        });
    }
    pass.set_sensitive(enc.is_active());
    again.set_sensitive(enc.is_active());
    p
}

fn account_page(setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("The account on the installed system"));
    p.append(&body(
        "The live system logs in by itself with no password, which is right for a \
         system anyone can pick up and wrong for one on a disk. The installed \
         system asks.",
    ));

    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(10)
        .build();
    let user = gtk::Entry::builder().placeholder_text("grt").build();
    let host = gtk::Entry::builder()
        .text(setup.borrow().hostname.clone())
        .build();
    let pw = gtk::PasswordEntry::builder().show_peek_icon(true).build();
    let pw2 = gtk::PasswordEntry::builder().show_peek_icon(true).build();

    let label = |t: &str| {
        let l = gtk::Label::new(Some(t));
        l.set_xalign(1.0);
        l
    };
    grid.attach(&label("User name"), 0, 0, 1, 1);
    grid.attach(&user, 1, 0, 1, 1);
    grid.attach(&label("Host name"), 0, 1, 1, 1);
    grid.attach(&host, 1, 1, 1, 1);
    grid.attach(&label("Password"), 0, 2, 1, 1);
    grid.attach(&pw, 1, 2, 1, 1);
    grid.attach(&label("Password again"), 0, 3, 1, 1);
    grid.attach(&pw2, 1, 3, 1, 1);
    user.set_hexpand(true);
    p.append(&grid);

    let mismatch = body("The two passwords are not the same.");
    mismatch.add_css_class("grt-warn");
    mismatch.set_visible(false);
    p.append(&mismatch);
    p.append(&body(
        "The host name is also what this machine announces on every network it \
         joins.",
    ));

    let s = setup.clone();
    let (u, h, a, b, m) = (user.clone(), host.clone(), pw.clone(), pw2.clone(), mismatch.clone());
    let update = move || {
        let mut st = s.borrow_mut();
        st.username = u.text().to_string();
        st.hostname = h.text().to_string();
        st.password = a.text().to_string();
        st.password_again = b.text().to_string();
        m.set_visible(!st.password_again.is_empty() && st.password != st.password_again);
    };
    let u1 = update.clone();
    user.connect_changed(move |_| u1());
    let u2 = update.clone();
    host.connect_changed(move |_| u2());
    let u3 = update.clone();
    pw.connect_changed(move |_| u3());
    let u4 = update.clone();
    pw2.connect_changed(move |_| u4());
    p
}

/// Everything that will happen, with the commands, before anything happens.
fn summary_page(w: &Wizard, setup: Rc<RefCell<Setup>>, stack: &gtk::Stack) -> gtk::Box {
    let p = page();
    p.append(&heading("What will be done"));
    let note = body(
        "Read it. The lines beginning with ! destroy data, and they are the first \
         ones to run.",
    );
    note.add_css_class("grt-warn");
    p.append(&note);

    let view = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .cursor_visible(false)
        .build();
    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&view)
            .build(),
    );

    // Recomputed every time the page is shown: it is a view of the choices, and
    // a summary that can be stale is worse than no summary.
    let refresh = {
        let setup = setup.clone();
        let view = view.clone();
        let disks = w.disks.clone();
        let manifest_text = w.manifest.clone();
        let profile = w.branding.profile;
        let cmdline = w.live_cmdline.clone();
        let esp = target::ESP_MIB;
        let boot = target::BOOT_MIB;
        move || {
            let s = setup.borrow();
            let mut text = String::new();

            let chosen: Vec<_> = manifest_text
                .for_profile(profile)
                .filter(|e| s.chosen.contains(&e.id))
                .collect();
            if chosen.is_empty() {
                text.push_str("No programs chosen.\n");
            } else {
                text.push_str("Programs:\n");
                match grt_installer_core::plan::plan(&chosen) {
                    Ok(actions) => {
                        for a in actions {
                            text.push_str(&format!("    {}\n", a.command()));
                        }
                    }
                    Err(e) => text.push_str(&format!("    cannot be installed: {e}\n")),
                }
            }

            text.push('\n');
            match s.disk.and_then(|i| disks.get(i)) {
                None => text.push_str("No disk chosen: the system stays live and nothing is written to any disk.\n"),
                Some(d) => {
                    let layout = Layout {
                        disk: d.path.clone(),
                        encrypt: s.encrypt,
                        esp_mib: esp,
                        boot_mib: boot,
                        discard: s.discard,
                        hostname: s.hostname.clone(),
                        username: s.username.clone(),
                        live_cmdline: cmdline.clone(),
                    };
                    text.push_str(&format!("Install onto {} — {}\n", d.path, d.describe()));
                    match target::plan(&layout, d) {
                        Ok(steps) => {
                            for (i, st) in steps.iter().enumerate() {
                                text.push_str(&format!("{:>3}. {}\n", i + 1, st.line()));
                                text.push_str(&format!("     {}\n", st.why()));
                            }
                        }
                        Err(e) => text.push_str(&format!("    {e}\n")),
                    }
                }
            }
            view.buffer().set_text(&text);
        }
    };
    refresh();
    {
        let refresh = refresh.clone();
        stack.connect_visible_child_notify(move |s| {
            if s.visible_child_name().map(|n| n.to_string()).as_deref() == Some("summary") {
                refresh();
            }
        });
    }
    p
}

fn run_page(
    w: &Wizard,
    setup: Rc<RefCell<Setup>>,
    log: &gtk::TextView,
) -> (gtk::Box, gtk::Button) {
    let p = page();
    p.append(&heading("Doing it"));
    p.append(&body(
        "Each step is shown as it finishes. If one fails, the rest are not run \
         and the reason is printed here.",
    ));

    let dry = gtk::CheckButton::with_label(
        "Dry run: print every command and run none of them",
    );
    // Ticked, deliberately. This installer has never written to a real disk,
    // and the first person to find out should be someone who chose to.
    dry.set_active(true);
    p.append(&dry);

    let start = gtk::Button::with_label("Start");
    start.add_css_class("destructive-action");
    start.set_halign(gtk::Align::Start);
    p.append(&start);

    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(log)
            .build(),
    );

    let log = log.clone();
    let disks = w.disks.clone();
    let manifest = w.manifest.clone();
    let profile = w.branding.profile;
    let os_name = w.branding.os_name;
    let cmdline = w.live_cmdline.clone();
    start.connect_clicked(move |button| {
        // Once only: a second press in the middle of an install would start a
        // second one over the top of it.
        button.set_sensitive(false);
        let mode = if dry.is_active() { Mode::DryRun } else { Mode::Execute };
        let s = setup.borrow();

        // The record of what was asked for, first: /etc/grt-os/install.yaml,
        // written before the copy to disk so the installed system carries it.
        // It names every secret that was given and where it went, and never a
        // value — the core renders it and a test proves no secret gets in.
        {
            let disk_chosen = s.disk.is_some();
            let mut secrets = Vec::new();
            if disk_chosen {
                if s.encrypt {
                    secrets.push(Secret::new("disk passphrase", "the LUKS header", "n/a", ""));
                }
                secrets.push(Secret::new(
                    &format!("password for {}", s.username.trim()),
                    "/etc/shadow on the installed system",
                    "0640",
                    "",
                ));
            }
            let answers = grt_installer_core::answer::Answers {
                os_name: os_name.to_string(),
                choices: s.choices(fw_profile(profile)),
                // The browser the person ticked, by name, or "none" — the record
                // says what happened, not what the design offers.
                browser: if s.chosen.contains("firefox-esr") {
                    "Firefox ESR".into()
                } else {
                    "none".into()
                },
                proprietary_gpu_driver: false,
                persistence: false,
                software: s.chosen.iter().cloned().collect(),
                secrets,
            };
            let text = grt_installer_core::answer::render(&answers);
            match mode {
                Mode::DryRun => append_and_draw(&log, "would write /etc/grt-os/install.yaml"),
                Mode::Execute => match std::fs::create_dir_all("/etc/grt-os")
                    .and_then(|_| std::fs::write("/etc/grt-os/install.yaml", &text))
                {
                    Ok(()) => append_and_draw(&log, "ok         wrote /etc/grt-os/install.yaml"),
                    Err(e) => append_and_draw(&log, &format!("FAILED     /etc/grt-os/install.yaml: {e}")),
                },
            }
        }

        // The firewall first, and before the disk deliberately: the copy to the
        // new system is an rsync of /, so rules written now are the rules the
        // installed system wakes up with. Written after it, they would exist
        // only on the live session, which ends at the next reboot.
        append_and_draw(&log, "— firewall —");
        let files = firewall::generate(&s.choices(fw_profile(profile)));
        for file in &files {
            let path = format!("{NFT_DIR}/{}", file.name);
            match mode {
                Mode::DryRun => {
                    append_and_draw(&log, &format!("would write {path}"));
                    for line in file.body.lines().filter(|l| !l.trim_start().starts_with('#')) {
                        if !line.trim().is_empty() {
                            append_and_draw(&log, &format!("             {line}"));
                        }
                    }
                }
                Mode::Execute => match std::fs::write(&path, &file.body) {
                    Ok(()) => append_and_draw(&log, &format!("ok         wrote {path}")),
                    Err(e) => append_and_draw(&log, &format!("FAILED     {path}: {e}")),
                },
            }
        }
        if mode == Mode::Execute {
            // Reloading is the whole point: a file in that directory changes
            // nothing until the ruleset is read again.
            match std::process::Command::new("nft")
                .args(["-f", "/etc/nftables.conf"])
                .output()
            {
                Ok(o) if o.status.success() => append_and_draw(&log, "ok         nft -f /etc/nftables.conf"),
                Ok(o) => append_and_draw(
                    &log,
                    &format!(
                        "FAILED     nft -f /etc/nftables.conf\n           {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ),
                ),
                Err(e) => append_and_draw(&log, &format!("FAILED     nft: {e}")),
            }
        }

        let chosen: Vec<_> = manifest
            .for_profile(profile)
            .filter(|e| s.chosen.contains(&e.id))
            .collect();
        if !chosen.is_empty() {
            append_and_draw(&log, "— programs —");
            match grt_installer_core::plan::plan(&chosen) {
                Ok(actions) => {
                    for outcome in grt_installer_core::execute::run(&actions, mode) {
                        append_and_draw(&log, &describe_software(&outcome));
                    }
                }
                Err(e) => append_and_draw(&log, &format!("refused: {e}")),
            }
        }

        let Some(disk) = s.disk.and_then(|i| disks.get(i)) else {
            append_and_draw(&log, "— no disk chosen: nothing was written to any disk —");
            return;
        };
        append_and_draw(&log, "— the system —");
        let layout = Layout {
            disk: disk.path.clone(),
            encrypt: s.encrypt,
            esp_mib: target::ESP_MIB,
            boot_mib: target::BOOT_MIB,
            discard: s.discard,
            hostname: s.hostname.clone(),
            username: s.username.clone(),
            live_cmdline: cmdline.clone(),
        };
        let steps = match target::plan(&layout, disk) {
            Ok(steps) => steps,
            Err(e) => {
                append_and_draw(&log, &format!("refused: {e}"));
                return;
            }
        };
        let (passphrase, password) =
            credentials(&s.username, s.encrypt.then_some(s.passphrase.as_str()), &s.password);
        let creds = Credentials {
            passphrase: passphrase.as_ref(),
            password: &password,
            username: &s.username,
        };
        execute_into(&log, &steps, &layout, &creds, mode);
    });
    (p, start)
}

fn describe_software(outcome: &grt_installer_core::execute::Outcome) -> String {
    use grt_installer_core::execute::Status;
    let command = outcome.action.command();
    match &outcome.status {
        Status::Planned => format!("would run  {command}"),
        Status::Succeeded => format!("ok         {command}"),
        Status::SucceededUnconfined { profile, reason } => format!(
            "ok         {command}\n           NOTE {profile} is installed but not confined\n           {reason}"
        ),
        Status::Failed { code, output } => format!(
            "FAILED     {command}\n           exit {:?}\n           {output}",
            code
        ),
    }
}

/// Appends a line and lets GTK draw it before the next step starts.
///
/// A plain loop would run the whole installation with a frozen window and then
/// show the finished log, which is indistinguishable from a hang on the step
/// that takes several minutes.
pub fn append_and_draw(log: &gtk::TextView, line: &str) {
    let buffer = log.buffer();
    let mut end = buffer.end_iter();
    buffer.insert(&mut end, line);
    buffer.insert(&mut end, "\n");
    while glib::MainContext::default().iteration(false) {}
}

/// Runs an installation plan into the log view.
pub fn execute_into(
    log: &gtk::TextView,
    steps: &[target::Step],
    layout: &Layout,
    creds: &Credentials,
    mode: Mode,
) {
    if let Err(e) = install::credentials_complete(steps, creds) {
        append_and_draw(log, &format!("refused: {e}"));
        return;
    }
    for step in steps {
        match install::step_once(step, layout, creds, mode) {
            Outcome::Planned(l) => append_and_draw(log, &format!("would run  {l}")),
            Outcome::Done(l) => append_and_draw(log, &format!("ok         {l}")),
            Outcome::NotReached(l) => append_and_draw(log, &format!("not run    {l}")),
            Outcome::Failed { line, code, output } => {
                append_and_draw(log, &format!("FAILED     {line}"));
                if let Some(c) = code {
                    append_and_draw(log, &format!("           exit {c}"));
                }
                if !output.is_empty() {
                    append_and_draw(log, &format!("           {output}"));
                }
                append_and_draw(log, "stopped here: nothing after this was run");
                return;
            }
        }
    }
}

/// The two secrets, as the core wants them.
pub fn credentials(username: &str, passphrase: Option<&str>, password: &str) -> (Option<Secret>, Secret) {
    (
        passphrase.map(|p| Secret::new("disk passphrase", "the LUKS header", "n/a", p)),
        Secret::new(
            &format!("password for {username}"),
            "/etc/shadow on the installed system",
            "0640",
            password,
        ),
    )
}
