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
use grt_installer_core::dns::Resolver;
use grt_installer_core::execute::Mode;
use grt_installer_core::firewall::Profile;
use grt_installer_core::install::{self, Credentials, Outcome};
use grt_installer_core::manifest::{Entry, Manifest, State};
use grt_installer_core::network::{self, Choices, VpnChoice};
use grt_installer_core::target::{self, Layout};
use grt_installer_core::{nvidia, persistence, record, vpn};
use std::path::PathBuf;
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

/// The VPN page's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum VpnPick {
    /// The VPN already set up stays. Offered only when there is one, and
    /// chosen by default then: reopening the installer to add a program must
    /// not take a VPN away.
    Keep,
    None,
    /// A provider's id from the manifest.
    Provider(String),
}

#[derive(Clone)]
struct Setup {
    /// None until a resolver is chosen, which on Chik is the state a fresh
    /// system is in: nothing resolves, and nothing is chosen for anyone.
    dns: Option<Resolver>,
    /// What was typed for "your own resolver", as ADDR#NAME.
    custom_dns: String,
    vpn: VpnPick,
    vpn_file: Option<PathBuf>,
    kill_switch: bool,
    virustotal: bool,
    disk: Option<usize>,
    encrypt: bool,
    discard: bool,
    passphrase: String,
    passphrase_again: String,
    username: String,
    hostname: String,
    /// A name under /usr/share/zoneinfo; UTC unless chosen.
    timezone: String,
    password: String,
    password_again: String,
    chosen: BTreeSet<String>,
    /// Make an encrypted persistence volume on the stick, with this passphrase.
    persist: bool,
    persist_pass: String,
    persist_pass_again: String,
    /// Install the proprietary NVIDIA driver (installed Snek, with a card).
    nvidia: bool,
    /// Secure Boot is on, so the driver's key needs a one-time password.
    secure_boot: bool,
    mok_pass: String,
    mok_pass_again: String,
}

impl Setup {
    /// The page's state, starting from the machine's own.
    fn new(profile: Profile) -> Self {
        let now = network::current(profile);
        Self {
            custom_dns: match &now.dns {
                Some(r @ Resolver::Custom { .. }) => {
                    let servers: Vec<String> = r
                        .servers()
                        .iter()
                        .map(|(ip, n)| format!("{ip}#{n}"))
                        .collect();
                    servers.join(" ")
                }
                _ => String::new(),
            },
            dns: now.dns,
            vpn: if now.vpn_provider.is_some() { VpnPick::Keep } else { VpnPick::None },
            vpn_file: None,
            // On by default on both systems. On Chik the box cannot be
            // unticked; on Snek it can, and the page says what that costs.
            kill_switch: true,
            virustotal: now.virustotal,
            disk: None,
            encrypt: false,
            discard: false,
            passphrase: String::new(),
            passphrase_again: String::new(),
            username: String::new(),
            hostname: String::new(),
            timezone: target::UTC.to_string(),
            password: String::new(),
            password_again: String::new(),
            chosen: BTreeSet::new(),
            persist: false,
            persist_pass: String::new(),
            persist_pass_again: String::new(),
            nvidia: false,
            secure_boot: false,
            mok_pass: String::new(),
            mok_pass_again: String::new(),
        }
    }

    /// What the pages still lack, or None. The core checks the names again;
    /// the two copies of each secret only the window has, and a passphrase
    /// typed differently twice must stop the installation, not pick one of
    /// the two.
    fn missing(&self) -> Option<&'static str> {
        if self.nvidia && self.secure_boot {
            if self.mok_pass.is_empty() {
                return Some("the NVIDIA driver's key needs a one-time password (the graphics page)");
            }
            if self.mok_pass != self.mok_pass_again {
                return Some("the two one-time passwords are not the same (the graphics page)");
            }
        }
        if self.persist {
            if self.disk.is_some() {
                return Some("persistence and an installation to disk exclude each other: an installed system keeps everything already (the persistence page)");
            }
            if self.persist_pass.is_empty() {
                return Some("persistence needs a passphrase (the persistence page)");
            }
            if self.persist_pass != self.persist_pass_again {
                return Some("the two persistence passphrases are not the same (the persistence page)");
            }
        }
        self.disk?;
        if self.encrypt && self.passphrase.is_empty() {
            return Some("the disk needs a passphrase (the disk page)");
        }
        if self.encrypt && self.passphrase != self.passphrase_again {
            return Some("the two passphrases are not the same (the disk page)");
        }
        if self.username.trim().is_empty() {
            return Some("the system needs a user name (the account page)");
        }
        if self.hostname.trim().is_empty() {
            return Some("the system needs a host name (the account page)");
        }
        if self.password.is_empty() {
            return Some("the account needs a password (the account page)");
        }
        if self.password != self.password_again {
            return Some("the two passwords are not the same (the account page)");
        }
        None
    }

    /// The choices as the network plan wants them, or why they cannot be made:
    /// a provider picked with no file, or a file that is not a usable one.
    fn choices(&self, profile: Profile, manifest: &Manifest) -> Result<Choices, String> {
        let vpn = match &self.vpn {
            VpnPick::Keep => VpnChoice::Keep,
            VpnPick::None => VpnChoice::None,
            VpnPick::Provider(id) => {
                let entry = manifest
                    .vpn_for_profile(profile.name())
                    .find(|e| &e.id == id)
                    .ok_or_else(|| format!("{id} is not in the manifest"))?;
                let file = self
                    .vpn_file
                    .clone()
                    .ok_or_else(|| format!("{}: no WireGuard file chosen yet", entry.name))?;
                let text = std::fs::read_to_string(&file)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                let tunnel = vpn::parse(&text).map_err(|e| e.to_string())?;
                VpnChoice::Import {
                    provider: entry.name.clone(),
                    file,
                    tunnel,
                    kill_switch: self.kill_switch,
                }
            }
        };
        let dns = match &self.dns {
            Some(Resolver::Custom { .. }) => Some(Resolver::custom(&self.custom_dns)?),
            other => other.clone(),
        };
        Ok(Choices { profile, dns, vpn, virustotal: self.virustotal })
    }

    /// The manifest entries to install: the programs ticked, and what the
    /// chosen VPN provider needs.
    fn entries<'a>(&self, manifest: &'a Manifest, profile: &'a str) -> Vec<&'a Entry> {
        let mut v: Vec<&Entry> = manifest
            .for_profile(profile)
            .filter(|e| self.chosen.contains(&e.id))
            .collect();
        if let VpnPick::Provider(id) = &self.vpn {
            if let Some(e) = manifest.vpn_for_profile(profile).find(|e| &e.id == id) {
                if !e.apt_packages().is_empty() && !record::is_installed(e) {
                    v.push(e);
                }
            }
        }
        v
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
    /// The stick the live system started from, or why persistence cannot be
    /// offered. Looked at once, when the window opens.
    stick: Result<persistence::Stick, persistence::Unavailable>,
    /// NVIDIA display controllers on this machine, and whether Secure Boot is
    /// on. Looked at once, when the window opens.
    gpus: Vec<nvidia::Gpu>,
    secure_boot: bool,
}

impl Wizard {
    /// Running from the live medium. An installed system has nothing to copy
    /// onto a disk and no stick to keep persistence on, so it is offered
    /// neither: reopened after an installation, the window looked like the
    /// installation starting over.
    fn live(&self) -> bool {
        self.live_cmdline.split_whitespace().any(|w| w == "boot=live")
    }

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
            stick: persistence::probe(),
            gpus: nvidia::detect_here(),
            secure_boot: nvidia::secure_boot_here(),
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
    provider.load_from_string(
        "
        .grt-title { font-size: 20px; font-weight: bold; }
        .grt-step  { color: #e6b800; font-weight: bold; }
        .grt-warn  { color: #ff7a45; }
        .grt-mono  { font-family: monospace; }
        .grt-card  { background: alpha(currentColor, 0.06); border-radius: 8px; padding: 10px; }
        /* GRT is written in Old English: UnifrakturMaguntia, the blackletter
           the image ships. The system's name, and nothing that has to be read
           quickly. */
        .grt-mark  { font-family: \"UnifrakturMaguntia\", \"Old English Text MT\", serif;
                     font-size: 40px; font-weight: normal; color: #ffcc00; }
        .grt-window-title { font-family: \"UnifrakturMaguntia\", \"Old English Text MT\", serif;
                     font-size: 17px; font-weight: normal; color: #ffcc00; }
        .grt-subtitle { font-size: 11px; }
        button.suggested-action { background: #ffcc00; color: #0d0d0d; }
        button.suggested-action:hover { background: #ffd633; }
        button.destructive-action { background: #b3261e; color: #ffffff; }
        checkbutton check:checked, checkbutton radio:checked { background: #ffcc00; color: #0d0d0d; }
        /* GTK 4's selected row is blue once the list has the focus; the
           disk chosen on the target page turned blue under yellow text. */
        row:selected, row:selected:focus, row:selected:focus-within { background: #5c4700; color: #ffcc00; }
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

/// The branding's profile name as the network code spells it.
fn fw_profile(profile: &str) -> Profile {
    Profile::from_name(profile)
}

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
        // The live system's own name, and the same on every GRT system: a
        // default of "snek" or "chik" told every network which system it was.
        hostname: "grt".to_string(),
        secure_boot: w.secure_boot,
        ..Setup::new(fw_profile(w.branding.profile))
    }));

    // The window's own icon, in the task bar and the alt-tab list. GTK finds it
    // by name in the icon theme, which is why the image ships
    // hicolor/*/apps/grt-software.png: a name with no file behind it is not an
    // error, it is a blank square.
    gtk::Window::set_default_icon_name("grt-software");

    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(format!("{} — {}", w.branding.os_name, if w.live() { "install" } else { "software" }))
        .default_width(820)
        .default_height(620)
        .build();

    // The window's title, in the blackletter every window title on the system
    // is written in — this window draws its own bar, so xfwm4's title font
    // never reaches it — and under it, in a face that can be read at a
    // glance, the one promise the installer makes.
    let header = gtk::HeaderBar::new();
    let titles = gtk::Box::new(gtk::Orientation::Vertical, 0);
    titles.set_valign(gtk::Align::Center);
    let title = gtk::Label::new(Some(&format!("{} — {}", w.branding.os_name, if w.live() { "install" } else { "software" })));
    title.add_css_class("grt-window-title");
    let subtitle = gtk::Label::new(Some("nothing is written until the summary says so"));
    subtitle.add_css_class("grt-step");
    subtitle.add_css_class("grt-subtitle");
    titles.append(&title);
    titles.append(&subtitle);
    header.set_title_widget(Some(&titles));
    window.set_titlebar(Some(&header));

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .vexpand(true)
        .build();

    // Wrapped: a long line went off the right edge, and the last line of an
    // installation — the one that says to detach the ISO — was cut in half.
    let log = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();

    stack.add_named(&welcome_page(&w), Some("welcome"));
    if w.branding.profile == "chik" {
        stack.add_named(&threat_page(), Some("threat"));
    }
    stack.add_named(&software_page(&w, setup.clone()), Some("software"));
    stack.add_named(&dns_page(&w, setup.clone()), Some("dns"));
    stack.add_named(&vpn_page(&w, setup.clone(), &window), Some("vpn"));
    stack.add_named(&gpu_page(&w, setup.clone()), Some("gpu"));
    stack.add_named(&target_page(&w, setup.clone()), Some("target"));
    stack.add_named(&account_page(setup.clone()), Some("account"));
    stack.add_named(&persistence_page(&w, setup.clone()), Some("persistence"));
    stack.add_named(&summary_page(&w, setup.clone(), &stack), Some("summary"));
    let back = gtk::Button::with_label("Back");
    let next = gtk::Button::with_label("Next");
    let (run_widget, start_button) = run_page(&w, setup.clone(), &log, &[back.clone(), next.clone()]);
    stack.add_named(&run_widget, Some("run"));

    let nav = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .margin_bottom(14)
        .margin_start(18)
        .margin_end(18)
        .halign(gtk::Align::End)
        .build();
    next.add_css_class("suggested-action");
    nav.append(&back);
    nav.append(&next);

    let mut order: Vec<&'static str> = if w.branding.profile == "chik" {
        vec!["welcome", "threat", "software", "dns", "vpn", "gpu", "target", "account", "persistence", "summary", "run"]
    } else {
        vec!["welcome", "software", "dns", "vpn", "gpu", "target", "account", "persistence", "summary", "run"]
    };
    if !w.live() {
        order.retain(|p| !matches!(*p, "target" | "account" | "persistence"));
    }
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
    // pressed first. It is a dry run: the box on that page starts ticked.
    if opts.screenshot.is_some() && opts.page.as_deref() == Some("run") {
        start_button.emit_clicked();
    }

    // The self-portrait: render the window to a PNG once it has been mapped,
    // then leave. Reviewing a page should not need a disk to install onto.
    if let Some(path) = opts.screenshot.clone() {
        let window = window.clone();
        let app = app.clone();
        // Long enough for a first frame on a slow display. At 900 ms a
        // headless Broadway session rendered one page in three and printed
        // "nothing to render" for the rest.
        glib::timeout_add_local_once(std::time::Duration::from_millis(2500), move || {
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
    let name = heading(w.branding.os_name);
    name.remove_css_class("grt-title");
    name.add_css_class("grt-mark");
    p.append(&name);
    p.append(&body(if w.live() {
        "This installs programs onto the system you are running, and can install \
         the system itself onto a disk.\n\n\
         Every program is a separate choice: there is no bundle. Everything comes \
         from a repository on this medium, so it works with no network at all."
    } else {
        "This system is installed. Here you add or remove programs and change the \
         network settings; installing to a disk is done from the live medium.\n\n\
         Every program is a separate choice: there is no bundle. Everything comes \
         from the repository carried over from the medium, so it works with no \
         network at all."
    }));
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

/// Information on Chik and on a live system; on an installed Snek with an
/// NVIDIA card, the proprietary driver as a choice.
///
/// The driver is not on this medium: it comes from Debian's non-free archive
/// over the network, builds a kernel module, and under Secure Boot needs that
/// module signed with a key enrolled at the next start (grt_installer_core::nvidia).
fn gpu_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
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
        return p;
    }
    if let Err(why) = nvidia::availability(w.branding.profile, w.live(), &w.gpus) {
        p.append(&body(&format!(
            "Most games on an NVIDIA card need the proprietary driver. It is not offered \
             here: {why}. On an installed system with an NVIDIA card this page installs it, \
             from Debian's non-free archive, over the network."
        )));
        return p;
    }
    let cards = w.gpus.iter().map(|g| g.slot.as_str()).collect::<Vec<_>>().join(", ");
    p.append(&body(&format!(
        "This machine has an NVIDIA card ({cards}). Most games on it need the proprietary \
         driver. It comes from Debian's non-free archive, over the network; Debian's \
         nvidia-detect picks the package for the card, and the module is built here."
    )));
    let cost = body(
        "What it costs: a closed binary inside the kernel, covered by no sandbox; and a \
         signing key on this disk that root can use to sign any kernel module the \
         firmware will then accept.",
    );
    cost.add_css_class("grt-warn");
    p.append(&cost);
    let check = gtk::CheckButton::with_label("Install the proprietary NVIDIA driver (needs the network)");
    p.append(&check);

    let s = setup.clone();
    if !w.secure_boot {
        p.append(&body("Secure Boot is off, so there is no key to enroll: restart afterwards and the driver is used."));
        check.connect_toggled(move |c| s.borrow_mut().nvidia = c.is_active());
        return p;
    }
    p.append(&body(
        "Secure Boot is on. The module is signed with a key that has to be enrolled at \
         the next start: choose a one-time password now. Restarting, a blue screen \
         appears and waits: choose Enroll MOK, Continue, Yes, type this password, then \
         Reboot. It is used that once.",
    ));
    let pass = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("One-time password")
        .sensitive(false)
        .build();
    let again = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("One-time password again")
        .sensitive(false)
        .build();
    p.append(&pass);
    p.append(&again);
    let mismatch = body("The two passwords are not the same.");
    mismatch.add_css_class("grt-warn");
    mismatch.set_visible(false);
    p.append(&mismatch);
    let (a, b) = (pass.clone(), again.clone());
    check.connect_toggled(move |c| {
        s.borrow_mut().nvidia = c.is_active();
        a.set_sensitive(c.is_active());
        b.set_sensitive(c.is_active());
    });
    let s = setup.clone();
    let (a, b, m) = (pass.clone(), again.clone(), mismatch.clone());
    let update = move || {
        let mut st = s.borrow_mut();
        st.mok_pass = a.text().to_string();
        st.mok_pass_again = b.text().to_string();
        m.set_visible(!st.mok_pass_again.is_empty() && st.mok_pass != st.mok_pass_again);
    };
    let u1 = update.clone();
    pass.connect_changed(move |_| u1());
    again.connect_changed(move |_| update());
    p
}

fn software_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("Programs"));
    p.append(&body(
        "Every program is a separate choice, and every one is on this medium: \
         nothing here needs the network to install unless its note says so. \
         The first GRT program you pick brings WebKitGTK and eighteen other \
         packages with it — a browser engine, on a system that forbids runtime \
         code generation everywhere else. That is the suite's architecture, and \
         it is said here rather than after the fact.",
    ));

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();

    // The sections in the order the manifest gives them, each under its own
    // heading, so a browser is not looked for among the spreadsheets.
    let sections: [(&str, &[Entry]); 6] = [
        ("Browsers", &w.manifest.browser),
        ("GRT office suite", &w.manifest.office),
        ("Reading", &w.manifest.reading),
        ("Antivirus", &w.manifest.antivirus),
        ("Tools", &w.manifest.tools),
        ("Gaming", &w.manifest.gaming),
    ];
    for (title, entries) in sections {
        let shown: Vec<&Entry> = entries
            .iter()
            .filter(|e| e.profile.as_deref().is_none_or(|p| p == w.branding.profile))
            .collect();
        if shown.is_empty() {
            continue;
        }
        let h = gtk::Label::new(Some(title));
        h.set_xalign(0.0);
        h.add_css_class("grt-step");
        h.set_margin_top(8);
        list.append(&h);
        for entry in shown {
            list.append(&program_row(entry, setup.clone()));
        }
    }

    let vt = gtk::CheckButton::with_label(
        "Let GRT Sentry look hashes up at VirusTotal (sends a hash of each unknown file)",
    );
    vt.set_active(setup.borrow().virustotal);
    vt.set_margin_top(10);
    list.append(&vt);
    let vt_note = body(
        "Off unless you turn it on, and it only matters if Sentry is installed. \
         Everything else Sentry does — hashing, the process and socket monitor, \
         offline GeoIP — needs no network at all.",
    );
    vt_note.add_css_class("dim-label");
    list.append(&vt_note);
    {
        let setup = setup.clone();
        vt.connect_toggled(move |c| setup.borrow_mut().virustotal = c.is_active());
    }

    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&list)
            .build(),
    );
    p
}

fn program_row(entry: &Entry, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let row = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(4)
        .margin_bottom(4)
        .margin_start(8)
        .margin_end(8)
        .build();
    let ready = entry.state == State::Available;
    let installed = ready && record::is_installed(entry);
    let label = if installed {
        format!("{}  (installed)", entry.name)
    } else {
        entry.name.clone()
    };
    let check = gtk::CheckButton::with_label(&label);
    // Something already installed is shown ticked and cannot be unticked:
    // this installs, it does not remove, and a box that looked like it would
    // remove a program would be a box that lies.
    check.set_active(installed);
    check.set_sensitive(ready && !installed);
    row.append(&check);
    if !ready {
        // Red alone is not enough: the word is here too, and the control is
        // disabled, so the state survives colour blindness and a screen
        // reader both.
        let tag = gtk::Label::new(Some("not ready"));
        tag.set_xalign(0.0);
        tag.add_css_class("grt-warn");
        row.append(&tag);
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
    check.connect_toggled(move |c| {
        let mut s = setup.borrow_mut();
        if c.is_active() && c.is_sensitive() {
            s.chosen.insert(id.clone());
        } else {
            s.chosen.remove(&id);
        }
    });
    row
}

fn dns_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let profile = fw_profile(w.branding.profile);
    let p = page();
    p.append(&heading("Who answers this machine's DNS"));
    p.append(&body(
        "Every name this machine looks up — every site, every update — is a \
         question to a resolver. Whoever answers sees all of them, and anyone \
         between here and there sees them too unless they are encrypted. Only \
         the system's resolver may send these questions: the firewall refuses \
         any other program that tries.",
    ));

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    let mut group: Option<gtk::CheckButton> = None;
    let current = setup.borrow().dns.clone();
    let mut choices: Vec<Resolver> = Resolver::all()
        .into_iter()
        .filter(|r| r.offered_on(profile))
        .collect();
    choices.push(Resolver::Custom { addrs: vec![], tls_name: "your own".into() });

    let custom_entry = gtk::Entry::builder()
        .placeholder_text("address#name, e.g. 9.9.9.9#dns.quad9.net")
        .text(setup.borrow().custom_dns.clone())
        .build();
    let custom_error = body("");
    custom_error.add_css_class("grt-warn");
    custom_error.set_visible(false);

    for r in choices {
        let is_custom = matches!(r, Resolver::Custom { .. });
        let label = if is_custom { "Your own DNS-over-TLS resolver".to_string() } else { r.label() };
        let b = gtk::CheckButton::with_label(&label);
        if let Some(g) = &group {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        let selected = if is_custom {
            matches!(current, Some(Resolver::Custom { .. }))
        } else {
            current.as_ref() == Some(&r)
        };
        b.set_active(selected);
        list.append(&b);
        let n = body(r.note());
        n.add_css_class("dim-label");
        n.set_margin_start(28);
        list.append(&n);
        if is_custom {
            custom_entry.set_margin_start(28);
            custom_error.set_margin_start(28);
            list.append(&custom_entry);
            list.append(&custom_error);
            custom_entry.set_sensitive(selected);
        }
        let setup = setup.clone();
        let entry = custom_entry.clone();
        b.connect_toggled(move |b| {
            if !b.is_active() {
                return;
            }
            setup.borrow_mut().dns = Some(r.clone());
            entry.set_sensitive(is_custom);
        });
    }
    {
        let setup = setup.clone();
        let err = custom_error.clone();
        custom_entry.connect_changed(move |e| {
            let text = e.text().to_string();
            let check = Resolver::custom(&text);
            err.set_visible(check.is_err() && !text.is_empty());
            if let Err(why) = check {
                err.set_text(&why);
            }
            setup.borrow_mut().custom_dns = text;
        });
    }
    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(&list)
            .build(),
    );

    let portal = body(
        "A network that wants you to sign in through a web page first — hotels, \
         trains — finds that page through its own resolver. With an encrypted one \
         chosen here, that page cannot be reached.",
    );
    portal.add_css_class("dim-label");
    p.append(&portal);
    if profile == Profile::Chik {
        let k = body(
            "The network's own resolver is not offered here: it answers in plaintext, \
             and this system puts nothing on the wire in plaintext. Until a resolver is \
             chosen, no name resolves at all.",
        );
        k.add_css_class("grt-warn");
        p.append(&k);
    }
    p
}

fn vpn_page(w: &Wizard, setup: Rc<RefCell<Setup>>, window: &gtk::ApplicationWindow) -> gtk::Box {
    let profile = fw_profile(w.branding.profile);
    let p = page();
    p.append(&heading("VPN"));
    p.append(&body(
        "A VPN moves who can see your traffic from the network you are on to the \
         VPN provider: it does not remove that someone, it chooses them. Each \
         provider gives its customers a WireGuard file; it is imported here and \
         becomes the connection grt-vpn, started at every boot. Its private key \
         goes to NetworkManager, readable by root alone.",
    ));

    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    let now = network::current(profile);
    let current = setup.borrow().vpn.clone();
    let mut group: Option<gtk::CheckButton> = None;
    let file_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_start(28)
        .build();

    let mut options: Vec<(VpnPick, String, String, Option<String>)> = Vec::new();
    if let Some(provider) = &now.vpn_provider {
        options.push((
            VpnPick::Keep,
            format!("Keep the VPN set up now: {provider}"),
            format!(
                "Nothing about it changes. Its kill switch is {}.",
                if now.kill_switch { "on" } else { "off" }
            ),
            None,
        ));
    }
    options.push((
        VpnPick::None,
        "No VPN".into(),
        "Traffic leaves from the network you are on, as itself. A first-class choice, not a missing one.".into(),
        None,
    ));
    for e in w.manifest.vpn_for_profile(w.branding.profile) {
        if e.state.selectable() {
            options.push((VpnPick::Provider(e.id.clone()), e.name.clone(), e.note.clone(), e.wireguard.clone()));
        }
    }

    for (pick, label, note, url) in options {
        let b = gtk::CheckButton::with_label(&label);
        if let Some(g) = &group {
            b.set_group(Some(g));
        } else {
            group = Some(b.clone());
        }
        b.set_active(pick == current);
        list.append(&b);
        let n = body(&note);
        n.add_css_class("dim-label");
        n.set_margin_start(28);
        list.append(&n);
        if let Some(url) = url {
            // Shown and selectable, never opened: the installer does not go to
            // the network on anyone's behalf, and this page may be the one
            // deciding whether there will be a network at all.
            let u = gtk::Label::new(Some(&url));
            u.set_xalign(0.0);
            u.set_selectable(true);
            u.add_css_class("grt-mono");
            u.set_margin_start(28);
            list.append(&u);
        }
        let setup = setup.clone();
        let fb = file_box.clone();
        let is_provider = matches!(pick, VpnPick::Provider(_));
        b.connect_toggled(move |b| {
            if b.is_active() {
                setup.borrow_mut().vpn = pick.clone();
                fb.set_sensitive(is_provider);
            }
        });
    }

    let choose = gtk::Button::with_label("Choose the WireGuard file…");
    choose.set_halign(gtk::Align::Start);
    let chosen = body("No file chosen.");
    chosen.add_css_class("grt-mono");
    file_box.append(&choose);
    file_box.append(&chosen);
    file_box.set_sensitive(matches!(current, VpnPick::Provider(_)));
    {
        let setup = setup.clone();
        let window = window.clone();
        let chosen = chosen.clone();
        choose.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder()
                .title("The WireGuard file from your VPN provider")
                .modal(true)
                .build();
            let setup = setup.clone();
            let chosen = chosen.clone();
            dialog.open(Some(&window), gtk::gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else { return };
                let Some(path) = file.path() else { return };
                // Read and checked now, so a wrong file is said on this page
                // and not discovered on the last one.
                let verdict = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|t| vpn::parse(&t).map_err(|e| e.to_string()));
                match verdict {
                    Ok(t) => {
                        let eps: Vec<String> = t.endpoints.iter().map(|e| e.to_string()).collect();
                        chosen.set_text(&format!("{}\nserver {}", path.display(), eps.join(", ")));
                        chosen.remove_css_class("grt-warn");
                        setup.borrow_mut().vpn_file = Some(path);
                    }
                    Err(why) => {
                        chosen.set_text(&format!("{}: {why}", path.display()));
                        chosen.add_css_class("grt-warn");
                        setup.borrow_mut().vpn_file = None;
                    }
                }
            });
        });
    }

    // As tall as the providers when the window has room: a shorter scroller
    // cut the last description in half at the default window size, and
    // nothing said there was more below.
    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .propagate_natural_height(true)
            .child(&list)
            .build(),
    );
    // Outside the list, so the button is on screen whichever provider is
    // picked, rather than at the bottom of something that has to be scrolled.
    file_box.set_margin_start(0);
    p.append(&file_box);

    let kill = gtk::CheckButton::with_label(
        "Kill switch: if the tunnel is down, nothing leaves this machine",
    );
    kill.set_active(true);
    p.append(&kill);
    if vpn::kill_switch_required(profile) {
        kill.set_sensitive(false);
        let k = body(
            "It comes with any VPN here and cannot be turned off: a VPN that leaks \
             quietly when it drops is worse than no VPN, because you would believe \
             you were covered.",
        );
        k.add_css_class("grt-warn");
        p.append(&k);
    } else {
        p.append(&body(
            "Without it, when the tunnel drops — a server restart, a flaky \
             network — traffic carries on outside it, from your own address, and \
             nothing tells you.",
        ));
        let setup = setup.clone();
        kill.connect_toggled(move |c| setup.borrow_mut().kill_switch = c.is_active());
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
        let setup2 = setup.clone();
        discard.connect_toggled(move |c| setup2.borrow_mut().discard = c.is_active());
        p.append(&discard);
        // TRIM through LUKS is the trade; without encryption there is nothing to
        // pass it through, the setting changes nothing, and fstrim runs weekly
        // anyway. Offered only when it means something.
        discard.set_sensitive(enc.is_active());
        let setup3 = setup.clone();
        enc.connect_toggled(move |c| {
            discard.set_sensitive(c.is_active());
            if !c.is_active() {
                discard.set_active(false);
                setup3.borrow_mut().discard = false;
            }
        });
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
    // No placeholder that looks like an answer. It used to be a grey "grt",
    // which beta testers read as a name already filled in; the box was empty,
    // and the installation was refused at the last page.
    let user = gtk::Entry::builder()
        .placeholder_text("required: a name in lowercase, such as anna")
        .build();
    let host = gtk::Entry::builder()
        .text(setup.borrow().hostname.clone())
        .build();
    let pw = gtk::PasswordEntry::builder().show_peek_icon(true).build();
    let pw2 = gtk::PasswordEntry::builder().show_peek_icon(true).build();
    // Every zone tzdata lists, UTC first; typing in the open list finds one.
    let zones = target::timezones();
    let zone_names: Vec<&str> = zones.iter().map(String::as_str).collect();
    let zone = gtk::DropDown::from_strings(&zone_names);
    zone.set_enable_search(true);
    // Anywhere in the name, not only at its start: "Rome" finds Europe/Rome.
    // With GTK's default, prefix matching, it found nothing (GTK 4.12 and later;
    // the image has 4.18).
    zone.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    zone.set_expression(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    )));
    if let Some(i) = zones.iter().position(|z| *z == setup.borrow().timezone) {
        zone.set_selected(i as u32);
    }

    let label = |t: &str| {
        let l = gtk::Label::new(Some(t));
        l.set_xalign(1.0);
        l
    };
    grid.attach(&label("User name"), 0, 0, 1, 1);
    grid.attach(&user, 1, 0, 1, 1);
    grid.attach(&label("Host name"), 0, 1, 1, 1);
    grid.attach(&host, 1, 1, 1, 1);
    grid.attach(&label("Time zone"), 0, 2, 1, 1);
    grid.attach(&zone, 1, 2, 1, 1);
    grid.attach(&label("Password"), 0, 3, 1, 1);
    grid.attach(&pw, 1, 3, 1, 1);
    grid.attach(&label("Password again"), 0, 4, 1, 1);
    grid.attach(&pw2, 1, 4, 1, 1);
    user.set_hexpand(true);
    p.append(&grid);

    let mismatch = body("The two passwords are not the same.");
    mismatch.add_css_class("grt-warn");
    mismatch.set_visible(false);
    p.append(&mismatch);
    p.append(&body(
        "The host name is also what this machine announces on every network it \
         joins. The default, grt, is the same on every GRT system and says nothing \
         about this one.",
    ));
    p.append(&body(
        "The time zone sets the installed system's clock and every file's time. \
         UTC, the default, says nothing about where you are; your own zone shows \
         the hour you expect. The live system always runs on UTC.",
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
    let s = setup.clone();
    zone.connect_selected_notify(move |dd| {
        if let Some(z) = zones.get(dd.selected() as usize) {
            s.borrow_mut().timezone = z.clone();
        }
    });
    p
}

/// Encrypted persistence on the stick the live system started from. It used to
/// be a command and a partitioning tool; this finds the stick and the free
/// space after the image, and the core does the rest.
fn persistence_page(w: &Wizard, setup: Rc<RefCell<Setup>>) -> gtk::Box {
    let p = page();
    p.append(&heading("Keep your files on this stick"));
    p.append(&body(
        "The live system forgets everything when it is switched off. Persistence \
         keeps your home folder (documents, settings, the programs you chose) in \
         an encrypted volume on the USB stick the system started from. Only the \
         home: the system itself is rebuilt from the image at every start, so \
         nothing that got in can stay.",
    ));
    let cost = body(&format!(
        "What it costs: the stick now carries evidence that the sessions \
         happened, and the passphrase is all that stands between someone holding \
         it and everything on it.{}",
        if w.branding.profile == "chik" {
            " On GRT Chik OS this is the largest single reduction in what the system promises."
        } else {
            ""
        }
    ));
    cost.add_css_class("grt-warn");
    p.append(&cost);

    let stick = match &w.stick {
        Err(why) => {
            p.append(&body(&format!("Not available here: {why}.")));
            return p;
        }
        Ok(s) => s,
    };
    if let Some(part) = &stick.existing {
        // Said differently from inside it: beta testing found the page telling
        // someone already running on the volume to go and choose it at boot.
        p.append(&body(&if persistence::in_use_here() {
            format!(
                "This session is running on this stick's persistence volume, {part}: \
                 your home folder is kept. There is nothing to set up."
            )
        } else {
            format!(
                "This stick already has a persistence volume, {part}. To use it, choose \
                 \"Start with encrypted persistence\" at the boot menu."
            )
        }));
        return p;
    }

    let make = gtk::CheckButton::with_label(&format!(
        "Create encrypted persistence: {}",
        persistence::describe(stick)
    ));
    p.append(&make);
    let pass = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Passphrase")
        .sensitive(false)
        .build();
    let again = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .placeholder_text("Passphrase again")
        .sensitive(false)
        .build();
    p.append(&pass);
    p.append(&again);
    let mismatch = body("The two passphrases are not the same.");
    mismatch.add_css_class("grt-warn");
    mismatch.set_visible(false);
    p.append(&mismatch);
    p.append(&body(
        "Nothing on the stick is touched until the last page. The new partition \
         goes in the free space after the image; the image itself is left alone. \
         To use the volume, choose \"Start with encrypted persistence\" at the boot \
         menu: the default entry ignores it, so a normal start still leaves no \
         trace. Not together with an installation to disk, which keeps \
         everything already.",
    ));

    {
        let s = setup.clone();
        let (pass, again) = (pass.clone(), again.clone());
        make.connect_toggled(move |c| {
            s.borrow_mut().persist = c.is_active();
            pass.set_sensitive(c.is_active());
            again.set_sensitive(c.is_active());
        });
    }
    let update = {
        let s = setup.clone();
        let (a, b, m) = (pass.clone(), again.clone(), mismatch.clone());
        move || {
            let mut st = s.borrow_mut();
            st.persist_pass = a.text().to_string();
            st.persist_pass_again = b.text().to_string();
            m.set_visible(!st.persist_pass_again.is_empty() && st.persist_pass != st.persist_pass_again);
        }
    };
    let u1 = update.clone();
    pass.connect_changed(move |_| u1());
    again.connect_changed(move |_| update());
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

    // What stops it, if anything, where it cannot be missed. A refusal used
    // to be one indented line in the middle of the list below.
    let blocker = body("");
    blocker.add_css_class("grt-warn");
    blocker.add_css_class("heading");
    blocker.set_visible(false);
    p.append(&blocker);

    let view = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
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
        let blocker = blocker.clone();
        let disks = w.disks.clone();
        let stick = w.stick.clone();
        let manifest_text = w.manifest.clone();
        let profile = w.branding.profile;
        let cmdline = w.live_cmdline.clone();
        let live = w.live();
        let esp = target::ESP_MIB;
        let boot = target::BOOT_MIB;
        move || {
            let s = setup.borrow();
            let mut text = String::new();
            let mut stop: Option<String> = s.missing().map(str::to_string);

            text.push_str("Network:\n");
            match s.choices(fw_profile(profile), &manifest_text) {
                Ok(c) => {
                    match &c.dns {
                        Some(d) => text.push_str(&format!("    resolver: {}\n", d.label())),
                        None => text.push_str("    resolver: none chosen — no name will resolve\n"),
                    }
                    for line in network::describe(&network::plan(&c)) {
                        text.push_str(&format!("    {line}\n"));
                    }
                }
                Err(e) => {
                    text.push_str(&format!("    cannot be set up: {e}\n"));
                    stop.get_or_insert(e.to_string());
                }
            }
            text.push('\n');

            let chosen = s.entries(&manifest_text, profile);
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
                    Err(e) => {
                        text.push_str(&format!("    cannot be installed: {e}\n"));
                        stop.get_or_insert(e.to_string());
                    }
                }
            }

            text.push('\n');
            if s.nvidia {
                text.push_str("The NVIDIA driver:\n");
                for st in nvidia::steps(&nvidia::Driver::Detect, s.secure_boot) {
                    text.push_str(&format!("    {}\n", st.line));
                }
                text.push('\n');
            }
            if s.persist {
                text.push_str("Persistence:\n");
                match &stick {
                    Ok(st) => {
                        text.push_str(&format!("    {}\n", persistence::describe(st)));
                        for l in persistence::plan(st) {
                            text.push_str(&format!("    {l}\n"));
                        }
                    }
                    Err(why) => text.push_str(&format!("    cannot be made: {why}\n")),
                }
                text.push('\n');
            }
            match s.disk.and_then(|i| disks.get(i)) {
                None if live => text.push_str("No disk chosen: the system stays live and nothing is written to any disk.\n"),
                None => {}
                Some(d) => {
                    let layout = Layout {
                        disk: d.path.clone(),
                        encrypt: s.encrypt,
                        esp_mib: esp,
                        boot_mib: boot,
                        discard: s.discard,
                        hostname: s.hostname.clone(),
                        username: s.username.clone(),
                        timezone: s.timezone.clone(),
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
                        Err(e) => {
                            text.push_str(&format!("    {e}\n"));
                            stop.get_or_insert(e.to_string());
                        }
                    }
                }
            }
            view.buffer().set_text(&text);
            match stop {
                Some(why) => {
                    blocker.set_text(&format!("Cannot be done yet: {why}. Go Back and give it; until then the last page refuses."));
                    blocker.set_visible(true);
                }
                None => blocker.set_visible(false),
            }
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
    w: &Rc<Wizard>,
    setup: Rc<RefCell<Setup>>,
    log: &gtk::TextView,
    nav: &[gtk::Button],
) -> (gtk::Box, gtk::Button) {
    let p = page();
    p.append(&heading("Doing it"));
    p.append(&body(
        "First a dry run: with the box ticked, every command is printed and none \
         is run. Read it, then untick the box and press Install. Each step is \
         shown as it finishes. If one fails, the rest are not run and the reason \
         is printed here.",
    ));

    let dry = gtk::CheckButton::with_label(
        "Dry run: print every command and run none of them",
    );
    // Ticked, deliberately: the first press of the button shows what would
    // happen, and writing to a disk takes a second, separate decision.
    dry.set_active(true);
    p.append(&dry);

    // The button says what it will do. One "Start" for both used to sit under
    // a ticked box, and after the dry run it stayed greyed out for good: the
    // real installation could not be started at all without closing the
    // window and answering every page again.
    let start = gtk::Button::new();
    start.set_halign(gtk::Align::Start);
    p.append(&start);
    let label = {
        let start = start.clone();
        move |dry_run: bool| {
            if dry_run {
                start.set_label("Dry run");
                start.remove_css_class("destructive-action");
            } else {
                start.set_label("Install");
                start.add_css_class("destructive-action");
            }
        }
    };
    label(true);
    dry.connect_toggled(move |c| label(c.is_active()));

    p.append(
        &gtk::ScrolledWindow::builder()
            .vexpand(true)
            .child(log)
            .build(),
    );

    let log = log.clone();
    let w = w.clone();
    let nav = nav.to_vec();
    let dry_box = dry.clone();
    start.connect_clicked(move |button| {
        let mode = if dry_box.is_active() { Mode::DryRun } else { Mode::Execute };

        // While it runs nothing else can be pressed. The log is drawn by
        // letting GTK handle events between steps, and those include clicks:
        // a second press would start a second installation over the first,
        // and Back would let the choices change under a running one.
        button.set_sensitive(false);
        dry_box.set_sensitive(false);
        for b in &nav {
            b.set_sensitive(false);
        }

        // A copy of the choices, for the same reason: a borrow held across
        // those events would make any page that records a choice panic.
        let s = setup.borrow().clone();
        log.buffer().set_text("");
        let finished = perform(&log, &s, &w, mode);

        match mode {
            Mode::DryRun => {
                append_and_draw(
                    &log,
                    if finished {
                        "— dry run finished: nothing was changed. To do it, untick the box above and press Install. —"
                    } else {
                        "— the dry run stopped: nothing was changed. Go Back, change the choice it names, and try again. —"
                    },
                );
                button.set_sensitive(true);
                dry_box.set_sensitive(true);
                for b in &nav {
                    b.set_sensitive(true);
                }
            }
            // After a real run, nothing is offered again: whether it finished
            // or stopped half way, the next thing to do is not on this page.
            Mode::Execute => append_and_draw(
                &log,
                match (finished, s.disk.is_some(), s.persist) {
                    (true, true, _) => "— finished. Shut down, then remove the USB stick or DVD; in a virtual machine, detach the ISO. Start from the disk: if this installer comes back instead, the medium is still attached or comes first in the boot order. —",
                    (true, false, true) => "— finished. To use persistence, restart and choose \"Start with encrypted persistence\" at the boot menu. —",
                    (true, false, false) if w.live() => "— finished. The choices apply to this session; no disk was written. —",
                    (true, false, false) => "— finished. —",
                    (false, _, _) => "— stopped. The reason is above. Close this window; nothing after the failed step was run. —",
                },
            ),
        }
    });
    (p, start)
}

/// Does the installation, or in a dry run prints it. True when it ran to the
/// end; false when a step failed or was refused, and everything after it was
/// left alone.
fn perform(log: &gtk::TextView, s: &Setup, w: &Wizard, mode: Mode) -> bool {
    let profile = w.branding.profile;
    let manifest = &w.manifest;

    // Everything that can refuse is asked first, before anything is changed.
    // The disk used to be planned last, so a missing user name stopped the
    // installation after the network had already been set: half of it done.
    if let Some(why) = s.missing() {
        append_and_draw(log, &format!("refused: {why}"));
        append_and_draw(log, "stopped here: nothing was changed");
        return false;
    }
    let target = match s.disk.and_then(|i| w.disks.get(i)) {
        None => None,
        Some(disk) => {
            let layout = Layout {
                disk: disk.path.clone(),
                encrypt: s.encrypt,
                esp_mib: target::ESP_MIB,
                boot_mib: target::BOOT_MIB,
                discard: s.discard,
                hostname: s.hostname.clone(),
                username: s.username.clone(),
                timezone: s.timezone.clone(),
                live_cmdline: w.live_cmdline.clone(),
            };
            match target::plan(&layout, disk) {
                Ok(steps) => Some((layout, steps)),
                Err(e) => {
                    append_and_draw(log, &format!("refused: {e}"));
                    append_and_draw(log, "stopped here: nothing was changed");
                    return false;
                }
            }
        }
    };

    let chosen = s.entries(manifest, profile);
    let programs = match grt_installer_core::plan::plan(&chosen) {
        Ok(actions) => actions,
        Err(e) => {
            append_and_draw(log, &format!("refused: {e}"));
            append_and_draw(log, "stopped here: nothing was changed");
            return false;
        }
    };

    // The network first, and before the disk deliberately: the copy to the
    // new system is an rsync of /, so the resolver, the VPN and the rules set
    // now are what the installed system wakes up with. Set after it, they
    // would exist only on the live session, which ends at the next reboot.
    append_and_draw(log, "— network —");
    let choices = match s.choices(fw_profile(profile), manifest) {
        Ok(c) => c,
        Err(e) => {
            append_and_draw(log, &format!("refused: {e}"));
            append_and_draw(log, "stopped here: nothing was changed");
            return false;
        }
    };
    let net = network::plan(&choices);
    match mode {
        Mode::DryRun => {
            for line in network::describe(&net) {
                append_and_draw(log, &format!("would {line}"));
            }
        }
        Mode::Execute => {
            for (line, r) in network::apply(&net) {
                match r {
                    Ok(()) => append_and_draw(log, &format!("ok         {line}")),
                    Err(e) => {
                        append_and_draw(log, &format!("FAILED     {line}"));
                        if !e.is_empty() {
                            append_and_draw(log, &format!("           {e}"));
                        }
                        append_and_draw(log, "stopped here: nothing after this was run");
                        return false;
                    }
                }
            }
            // For encrypted persistence: the choice, so the next boot can
            // make it again from the image.
            let file = matches!(s.vpn, VpnPick::Provider(_)).then_some(s.vpn_file.as_deref()).flatten();
            match record::remember_network(fw_profile(profile), manifest, file) {
                Ok(p) => append_and_draw(log, &format!("ok         remembered the network choice in {}", p.display())),
                Err(e) => append_and_draw(log, &format!("note       the network choice will not come back after a reboot: {e}")),
            }
        }
    }

    let mut programs_ok = true;
    if !programs.is_empty() {
        append_and_draw(log, "— programs —");
        for outcome in grt_installer_core::execute::run(&programs, mode) {
            append_and_draw(log, &describe_software(&outcome));
            programs_ok &= !matches!(outcome.status, grt_installer_core::execute::Status::Failed { .. });
        }
    }

    // The record: /etc/grt-os/install.yaml, written from the machine as it
    // now is and before the copy to disk, so the installed system carries it.
    // It names every secret that was given and where it went, and never a
    // value — the core renders it and a test proves no secret gets in.
    match mode {
        Mode::DryRun => append_and_draw(log, &format!("would write {}", record::ANSWER_FILE)),
        Mode::Execute => {
            let mut answers = record::answers_now(w.branding.os_name, fw_profile(profile), manifest);
            if s.disk.is_some() {
                if s.encrypt {
                    answers.secrets.push(Secret::new("disk passphrase", "the LUKS header", "n/a", ""));
                }
                answers.secrets.push(Secret::new(
                    &format!("password for {}", s.username.trim()),
                    "/etc/shadow on the installed system",
                    "0640",
                    "",
                ));
            }
            let text = grt_installer_core::answer::render(&answers);
            match record::write_answer_file(&text) {
                Ok(()) => append_and_draw(log, &format!("ok         wrote {}", record::ANSWER_FILE)),
                Err(e) => append_and_draw(log, &format!("FAILED     {e}")),
            }
            let installed = record::installed(manifest, profile);
            if !installed.is_empty() {
                match record::remember_selection(&installed) {
                    Ok(p) => append_and_draw(log, &format!("ok         remembered the programs in {}", p.display())),
                    Err(e) => append_and_draw(log, &format!("note       the programs will not come back after a reboot: {e}")),
                }
            }
        }
    }

    // After the record, which lists the programs that did arrive, and before
    // the disk: a failed program used to be followed by the whole installation
    // and "finished".
    if !programs_ok {
        append_and_draw(log, "stopped here: nothing after this was run");
        return false;
    }

    if s.nvidia {
        append_and_draw(log, "— the NVIDIA driver —");
        if let Err(why) = nvidia::availability(profile, w.live(), &w.gpus) {
            append_and_draw(log, &format!("refused: {why}"));
            return false;
        }
        let pass = s.secure_boot.then_some(s.mok_pass.as_str());
        if !nvidia::install(&nvidia::Driver::Detect, s.secure_boot, pass, mode, |l| append_and_draw(log, l)) {
            append_and_draw(log, "stopped here: nothing after this was run");
            return false;
        }
    }

    if s.persist {
        append_and_draw(log, "— persistence —");
        let Ok(stick) = &w.stick else {
            append_and_draw(log, "refused: persistence cannot be made on this system");
            return false;
        };
        if !persistence::create(stick, &s.persist_pass, mode, |l| append_and_draw(log, l)) {
            append_and_draw(log, "stopped here: nothing after this was run");
            return false;
        }
    }

    let Some((layout, steps)) = target else {
        if w.live() {
            append_and_draw(log, "— no disk chosen: nothing was written to any disk —");
        }
        return true;
    };
    append_and_draw(log, "— the system —");
    let (passphrase, password) =
        credentials(&s.username, s.encrypt.then_some(s.passphrase.as_str()), &s.password);
    let creds = Credentials {
        passphrase: passphrase.as_ref(),
        password: &password,
        username: &s.username,
    };
    execute_into(log, &steps, &layout, &creds, mode)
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
    // Follow the newest line. Without this an installation that ran past the
    // bottom of the view looked stopped at whatever line still fitted.
    let mark = buffer
        .mark("grt-end")
        .unwrap_or_else(|| buffer.create_mark(Some("grt-end"), &buffer.end_iter(), false));
    buffer.move_mark(&mark, &buffer.end_iter());
    log.scroll_mark_onscreen(&mark);
    while glib::MainContext::default().iteration(false) {}
}

/// Runs an installation plan into the log view. True when every step was
/// run, or in a dry run printed.
pub fn execute_into(
    log: &gtk::TextView,
    steps: &[target::Step],
    layout: &Layout,
    creds: &Credentials,
    mode: Mode,
) -> bool {
    if let Err(e) = install::credentials_complete(steps, creds) {
        append_and_draw(log, &format!("refused: {e}"));
        return false;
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
                return false;
            }
        }
    }
    true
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
