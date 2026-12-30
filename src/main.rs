// SPDX-License-Identifier: GPL-3.0-only
//! LinkCtrl for Linux phones: KDE Connect on GTK4/libadwaita.
//!
//!   linkctrl                     open the app
//!   linkctrl --share FILE…       send files to a paired device (also from "Open with" and share menus)
//!   linkctrl --page NAME         open a screen: touchpad, presenter, remote, settings
//!   linkctrl --background        start at login without a window and stay connected
//!   linkctrl --headless          test builds (`testhooks` feature) only: the engine driven from stdin


/// Test and measuring hooks (environment variables) exist only in builds with the `testhooks`
/// feature; in a normal build they read as unset and their names aren't in the program.
#[cfg(feature = "testhooks")]
macro_rules! hook {
    ($n:expr) => {
        std::env::var($n)
    };
}
#[cfg(not(feature = "testhooks"))]
macro_rules! hook {
    ($n:expr) => {{
        let _ = &$n;
        Err::<String, std::env::VarError>(std::env::VarError::NotPresent)
    }};
}
#[cfg(feature = "testhooks")]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {
        std::env::var_os($n)
    };
}
#[cfg(not(feature = "testhooks"))]
#[allow(unused_macros)]
macro_rules! hook_os {
    ($n:expr) => {{
        let _ = &$n;
        None::<std::ffi::OsString>
    }};
}

mod plain;
mod app;
mod data;
#[cfg(feature = "testhooks")]
mod headless;
mod haptic;
mod i18n;
mod intact;
mod picsize;
mod net;
mod plugins;
mod rt;
mod saved;
mod theme;
mod ui;


use std::sync::atomic::{AtomicBool, Ordering};

use adw::prelude::*;
use gtk::{gio, glib};

static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// LINKCTRL_TEST=1: a separate instance for testing, with its own app ID, keyring items, settings
/// folder (linkctrl-test), ports and name (LINKCTRL_TEST_UDP_PORT, _PEER_UDP_PORT, _TCP_PORT,
/// _PAYLOAD_PORT, _TARGETS, _NAME), bound to 127.0.0.1 unless LINKCTRL_TEST_NETNS=1. It never talks
/// to the LinkCtrl you use, to your network or to your real messages and contacts.
/// This program's path for the autostart entry and "Open with". While a new version is being
/// installed over a running one, Linux reports the old file as "… (deleted)": then the installed
/// copy (~/.local/bin/linkctrl) is the one to start.
pub fn stable_exe() -> String {
    let own = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let own = own.trim_end_matches(" (deleted)").to_string();
    if !own.is_empty() && std::path::Path::new(&own).is_file() {
        return own;
    }
    let installed = glib::home_dir().join(".local/bin/linkctrl");
    if installed.is_file() { installed.display().to_string() } else { "linkctrl".into() }
}

pub fn test_mode() -> bool {
    if !cfg!(feature = "testhooks") {
        return false;
    }
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| hook_os!("LINKCTRL_TEST").is_some())
}

/// The application ID (also the keyring items' "application" attribute).
pub fn app_id() -> &'static str {
    if test_mode() { "com.vknxworks.LinkCtrl.Test" } else { "com.vknxworks.LinkCtrl" }
}

const RES: &str = "/com/vknxworks/LinkCtrl";

fn action(app: &adw::Application, name: &str, ty: Option<&glib::VariantTy>, f: impl Fn(&ui::window::Window, Option<&glib::Variant>) + 'static) {
    let a = gio::SimpleAction::new(name, ty);
    a.connect_activate(move |_, v| {
        if let Some(w) = ui::window::Window::current() {
            f(&w, v);
        }
    });
    app.add_action(&a);
}

fn s(v: Option<&glib::Variant>) -> String {
    v.and_then(|v| v.get::<String>()).unwrap_or_default()
}

fn s3(v: Option<&glib::Variant>) -> (String, String, String) {
    v.and_then(|v| v.get::<(String, String, String)>()).unwrap_or_default()
}

/// Shows a screen, after the app lock when it's on.
fn show(w: &ui::window::Window, target: &str) {
    w.present();
    if w.locked() {
        ui::lock::open_after_unlock(target);
    } else {
        ui::open_target(w, target);
    }
}

fn open_page(w: &ui::window::Window, page: &str) {
    match page {
        "devices" | "remote" | "settings" => {
            w.present();
            if !w.locked() {
                w.nav().pop_to_tag("home");
            }
            ui::home::select_tab(page);
        }
        "touchpad" | "presenter" => {
            let id = ui::remote::target(w).unwrap_or_default();
            if id.is_empty() {
                w.present();
                ui::home::select_tab("devices");
                w.toast(i18n::t("No paired device is connected"));
            } else {
                show(w, &format!("{page}:{id}"));
            }
        }
        other => show(w, other),
    }
}

fn startup(app: &adw::Application) {
    app::set(app);
    // The phone locks its screen or goes to sleep: LinkCtrl locks with it.
    data::guard::on_screen_lock(|| {
        if data::lock::enabled() && data::lock::is_open() {
            ui::lock::lock_now();
        }
    });
    let p = data::prefs::load();
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::IconTheme::for_display(&display).add_resource_path(&format!("{RES}/icons"));
    }
    // Test hook: LINKCTRL_TEST_FONT / CTRL_FONT_SCALE=1.25 scales every text like the phone's text size setting.
    #[cfg(feature = "testhooks")]
    ui::soak::font("LINKCTRL_TEST_FONT");
    theme::init(RES, &p.theme, p.system_accent, p.reduce_transparency);
    // Test instances leave these alone, unless LINKCTRL_TEST_AUTOSTART says to (with a temp HOME).
    if !test_mode() || hook!("LINKCTRL_TEST_AUTOSTART").is_ok() {
        data::integration::set_open_with(p.open_with);
        data::prefs::set_autostart(p.background);
    }

    // The engine runs from the start: connections don't wait for the window.
    // Until the keyring has given this phone's identity, nothing goes on the network: paired devices
    // must never see another one.
    let identity = data::identity::start(
        |id, saved| {
            if let Some(w) = ui::window::Window::current() {
                w.i().identity_saved.set(saved);
                w.engine().go_on(id);
                w.changed(ui::window::Changed::Listening);
            }
        },
        || {
            if let Some(w) = ui::window::Window::current() {
                w.changed(ui::window::Changed::Listening);
            }
        },
    );
    let saved = identity.as_ref().is_none_or(|(_, saved)| *saved);
    let (tx, rx) = async_channel::unbounded();
    let engine = {
        let _g = rt::rt().enter();
        let (cfg, trusted) = (data::prefs::engine_config(&p), data::devices::trusted());
        match identity {
            Some((id, _)) => net::Engine::start(cfg, id, trusted, tx),
            None => net::Engine::hold(cfg, net::tls::Identity::generate().expect("certificate"), trusted, tx),
        }
    };
    let win = ui::window::Window::new(app, engine, saved);
    rt::spawn_local(async move {
        while let Ok(ev) = rx.recv().await {
            if let Some(w) = ui::window::Window::current() {
                if let net::Event::Listening(Ok(_)) = &ev {
                    plugins::avahi::publish(&w);
                }
                w.handle(ev);
            }
        }
    });
    plugins::start(&win);
    #[cfg(feature = "testhooks")]
    ui::testhooks::start();
    // A new network (Wi-Fi joined, hotspot): announce again. No timers otherwise.
    let monitor = gio::NetworkMonitor::default();
    monitor.connect_network_changed(|_, available| {
        if available {
            if let Some(w) = ui::window::Window::current() {
                w.engine().announce();
                plugins::avahi::publish(&w);
                w.changed(ui::window::Changed::Listening);
            }
        }
    });
    if data::lock::enabled() && !data::lock::is_open() {
        ui::lock::lock_screen(&win);
    }
    ui::window::tell_unreadable(win.widget());
    let me = win.clone();
    saved::on_failure(move || {
        let now = me.widget().is_visible() && !(data::lock::enabled() && !data::lock::is_open());
        if now {
            me.toast(i18n::t("This couldn't be saved. Is this phone's storage full?"));
        }
        now
    });
    saved::later();
    if p.background {
        ui::settings::set_hold(app, true);
    }

    let quit = gio::SimpleAction::new("quit", None);
    let a = app.clone();
    quit.connect_activate(move |_, _| a.quit());
    app.add_action(&quit);
    let st = Some(glib::VariantTy::STRING);
    let s3t = glib::VariantTy::new("(sss)").ok();
    // (Only the question with the key: accepting is a tap there.)
    action(app, "show-pair", st, |w, v| show(w, &format!("pair:{}", s(v))));
    action(app, "pair-reject", st, |w, v| w.reject_pair(&s(v)));
    action(app, "show-device", st, |w, v| show(w, &format!("device:{}", s(v))));
    action(app, "open-page", st, |w, v| open_page(w, &s(v)));
    action(app, "open-uri", st, |w, v| plugins::share::open_uri(w, &s(v)));
    action(app, "cancel-transfer", st, |w, v| w.engine().cancel_transfer(&s(v)));
    action(app, "copy-text", st, |w, v| {
        if let Ok(text) = String::from_utf8(glib::base64_decode(&s(v))) {
            plugins::clipboard::set(&text);
            w.toast(i18n::t("Copied"));
        }
    });
    action(app, "notif-action", s3t.as_deref(), |w, v| {
        let (dev, key, act) = s3(v);
        plugins::notifications::action(w, &dev, &key, &act);
    });
    action(app, "notif-reply", s3t.as_deref(), |w, v| {
        let (dev, rid, _) = s3(v);
        show(w, &format!("reply:{dev}:{rid}"));
    });
    action(app, "found-it", None, |_, _| plugins::findmyphone::stop());
    action(app, "share", None, |w, _| ui::sharesheet::open(w, vec![]));
    app.connect_shutdown(|_| {
        if let Some(w) = ui::window::Window::current() {
            if test_mode() {
                w.withdraw_all();
            }
            w.engine().shutdown();
        }
    });
}

fn activate(app: &adw::Application) {
    let Some(w) = ui::window::Window::current() else { return };
    if BACKGROUND.swap(false, Ordering::SeqCst) {
        // Started at login: only stays when "Run in the background" is on (not from a stale entry).
        if !data::prefs::load().background {
            app.quit();
        }
        return;
    }
    w.present();
    // LINKCTRL_TEST_SAVE=5,7: saves the settings after so many seconds (a folder that can't be written says it).
    #[cfg(feature = "testhooks")]
    for secs in hook!("LINKCTRL_TEST_SAVE").unwrap_or_default().split(',').filter_map(|v| v.parse::<u32>().ok()) {
        glib::timeout_add_seconds_local_once(secs, || data::prefs::save(&data::prefs::load()));
    }
    // LINKCTRL_TEST_CLOSE=<s>: closes the window after <s> seconds, as the close button would.
    #[cfg(feature = "testhooks")]
    if let Some(secs) = hook!("LINKCTRL_TEST_CLOSE").ok().and_then(|v| v.parse::<u32>().ok()) {
        let win = w.widget().clone();
        glib::timeout_add_seconds_local_once(secs, move || win.close());
    }
    // For checking screens on a device: LINKCTRL_PAGE=device:ID|touchpad:ID|presenter:ID|you|…
    if let Ok(p) = hook!("LINKCTRL_PAGE") {
        let w = w.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || ui::open_target(&w, &p));
    }
    // Long runs and large text (LINKCTRL_TEST_SOAK, LINKCTRL_TEST_FONT / CTRL_FONT_SCALE);
    // LINKCTRL_TEST_SOAK_DEVICE=ID adds that (paired) device's screens.
    #[cfg(feature = "testhooks")]
    {
        let mut steps: Vec<ui::soak::Step> = vec![];
        for tab in ["devices", "remote", "settings"] {
            steps.push((tab, std::rc::Rc::new(move || ui::home::select_tab(tab))));
        }
        let mut pages: Vec<(&'static str, String)> = ["you", "notifications", "commands-local", "pin", "share"].iter().map(|p| (*p, p.to_string())).collect();
        if let Ok(id) = hook!("LINKCTRL_TEST_SOAK_DEVICE") {
            for p in ["device", "touchpad", "presenter", "commands", "volume", "plugins"] {
                pages.push((p, format!("{p}:{id}")));
            }
        }
        for (name, target) in pages {
            let w = w.clone();
            steps.push((name, std::rc::Rc::new(move || ui::open_target(&w, &target))));
        }
        ui::soak::start(w.widget(), "LINKCTRL_TEST_SOAK", "LINKCTRL_TEST_FONT", steps);
    }
}

fn main() -> glib::ExitCode {
    let mut args: Vec<String> = std::env::args().collect();
    #[cfg(feature = "testhooks")]
    if let Some(i) = args.iter().position(|a| a == "--headless") {
        std::process::exit(headless::run(&args[i + 1..]));
    }
    // The main thread owns the main context from here on: a thread that is ready before run() starts would take it otherwise, and the app wouldn't open.
    let context = gtk::glib::MainContext::default();
    let _main = context.acquire();
    data::guard::harden_process();
    let _ = rt::rt();
    // How the lock's file is, before anything is written.
    data::lock::init();
    // "Forgot PIN?" that was cut off is finished before anything shows.
    if data::reset::pending() {
        data::reset::run();
    }
    // The app lock's state in the keyring and in the app's files are brought in line, off the start
    // path (it asks the keyring). A lock that was taken off by deleting a file comes back on.
    std::thread::spawn(|| {
        let turned_on = data::lock::reconcile();
        gtk::glib::MainContext::default().invoke(move || ui::lock::settled(turned_on));
    });
    gio::resources_register_include!("linkctrl.gresource").expect("bundled resources");
    let app = adw::Application::builder().application_id(app_id()).flags(gio::ApplicationFlags::HANDLES_OPEN).build();
    app.connect_startup(startup);
    app.connect_activate(activate);
    // Files to send ("Open with", share menus, `linkctrl --share FILE…`).
    app.connect_open(|app, files, _| {
        BACKGROUND.store(false, Ordering::SeqCst);
        let paths: Vec<_> = files.iter().filter_map(|f| f.path()).collect();
        activate(app);
        if let Some(w) = ui::window::Window::current() {
            if !w.locked() {
                w.nav().pop_to_tag("home");
            }
            let w2 = w.clone();
            // Give a just-started engine a moment to reconnect.
            let delay = if w.reachable().is_empty() { 2500 } else { 0 };
            glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || ui::sharesheet::open(&w2, paths));
        }
    });
    if let Some(i) = args.iter().position(|a| a == "--background") {
        args.remove(i);
        BACKGROUND.store(true, Ordering::SeqCst);
    }
    if let Some(i) = args.iter().position(|a| a == "--page") {
        let page = args.get(i + 1).cloned().unwrap_or_default();
        args.drain(i..(i + 2).min(args.len()));
        if app.register(gio::Cancellable::NONE).is_ok() {
            app.activate();
            app.activate_action("open-page", Some(&page.to_variant()));
            if app.is_remote() {
                return glib::ExitCode::SUCCESS;
            }
        }
    }
    args.retain(|a| a != "--share");
    app.run_with_args(&args)
}
