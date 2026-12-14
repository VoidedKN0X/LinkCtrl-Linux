// SPDX-License-Identifier: GPL-3.0-only
//! Clipboard sync, both ways. Phosh doesn't tell apps in the background about the clipboard, so
//! LinkCtrl watches it with wl-paste (wl-clipboard, through the compositor's data-control
//! protocol) and sets it with wl-copy; without them (or without Wayland) it uses GTK's clipboard,
//! which only sees changes while LinkCtrl's window is in front.

use std::cell::RefCell;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use serde_json::json;

use crate::net::Packet;
use crate::ui::window::Window;

thread_local! {
    /// The clipboard's text as we last saw or set it, and when it changed (ms).
    static CURRENT: RefCell<(String, i64)> = const { RefCell::new((String::new(), 0)) };
    static WL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

fn changed_locally(text: String) {
    if text.is_empty() || CURRENT.with(|c| c.borrow().0 == text) {
        return;
    }
    CURRENT.with(|c| c.replace((text.clone(), now_ms())));
    if !crate::data::prefs::load().clipboard_send {
        return;
    }
    if let Some(w) = Window::current() {
        w.send_all(Packet::new("kdeconnect.clipboard", json!({"content": text})));
    }
}

/// Sends the clipboard to every device now (the "Send clipboard" button).
pub fn send_now(win: &Window, id: &str) {
    let w = win.clone();
    let id = id.to_string();
    read(move |text| {
        if text.is_empty() {
            w.toast(crate::i18n::t("The clipboard is empty"));
            return;
        }
        CURRENT.with(|c| c.replace((text.clone(), now_ms())));
        if w.send(&id, Packet::new("kdeconnect.clipboard", json!({"content": text}))) {
            w.toast(crate::i18n::t("Clipboard sent"));
        }
    });
}

/// Reads the clipboard's text (wl-paste when it's there, else GTK).
fn read(then: impl FnOnce(String) + 'static) {
    if WL.with(|w| w.get()) {
        if let Ok(p) = gio::Subprocess::newv(&["wl-paste".as_ref(), "--no-newline".as_ref(), "--type".as_ref(), "text".as_ref()], gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE) {
            p.communicate_utf8_async(None, gio::Cancellable::NONE, move |r| then(r.ok().and_then(|(o, _)| o).map(|s| s.to_string()).unwrap_or_default()));
            return;
        }
    }
    let Some(d) = gdk::Display::default() else { return then(String::new()) };
    d.clipboard().read_text_async(gio::Cancellable::NONE, move |r| then(r.ok().flatten().map(|s| s.to_string()).unwrap_or_default()));
}

/// Puts text on the phone's clipboard.
pub fn set(text: &str) {
    CURRENT.with(|c| c.replace((text.to_string(), now_ms())));
    if WL.with(|w| w.get()) {
        if let Ok(p) = gio::Subprocess::newv(&["wl-copy".as_ref(), "--type".as_ref(), "text/plain;charset=utf-8".as_ref()], gio::SubprocessFlags::STDIN_PIPE | gio::SubprocessFlags::STDERR_SILENCE) {
            p.communicate_utf8_async(Some(text.to_string()), gio::Cancellable::NONE, |_| {});
            return;
        }
    }
    if let Some(d) = gdk::Display::default() {
        d.clipboard().set_text(text);
    }
}

pub fn start(_win: &Window) {
    // GTK's clipboard: changes while the window is in front (and everything without wl-paste).
    if let Some(d) = gdk::Display::default() {
        d.clipboard().connect_changed(|cb| {
            if WL.with(|w| w.get()) || cb.is_local() {
                return;
            }
            cb.read_text_async(gio::Cancellable::NONE, |r| {
                if let Ok(Some(t)) = r {
                    changed_locally(t.to_string());
                }
            });
        });
    }
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some() && gdk::Display::default().is_some_and(|d| d.type_().name().contains("Wayland"));
    if !wayland || glib::find_program_in_path("wl-paste").is_none() || hook_os!("LINKCTRL_TEST_NO_WL_CLIPBOARD").is_some() {
        return;
    }
    // One line per change: the text, base64 (so newlines survive).
    let argv = ["wl-paste", "--no-newline", "--type", "text", "--watch", "sh", "-c", "base64 -w0; echo"];
    let Ok(p) = gio::Subprocess::newv(&argv.map(std::ffi::OsStr::new), gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE) else { return };
    let Some(out) = p.stdout_pipe() else { return };
    WL.with(|w| w.set(true));
    let input = gio::DataInputStream::new(&out);
    glib::MainContext::default().spawn_local(async move {
        let _keep = p;
        let mut first = true;
        loop {
            let Ok(line) = input.read_line_utf8_future(glib::Priority::DEFAULT).await else { break };
            let Some(line) = line else { break };
            let text = String::from_utf8(glib::base64_decode(line.trim())).unwrap_or_default();
            if first {
                // What was there before LinkCtrl started: known, but not news.
                first = false;
                CURRENT.with(|c| c.replace((text, 0)));
                continue;
            }
            changed_locally(text);
        }
        // wl-paste ended (no data-control in this compositor): GTK's clipboard only.
        WL.with(|w| w.set(false));
    });
}

/// On connecting, as KDE Connect: our clipboard with when it changed; the newer one wins.
pub fn connected(win: &Window, id: &str) {
    let p = crate::data::prefs::load();
    if !p.clipboard_send {
        return;
    }
    let (text, ts) = CURRENT.with(|c| c.borrow().clone());
    if text.is_empty() || ts == 0 {
        return;
    }
    if win.device(id).is_some_and(|d| d.can("kdeconnect.clipboard.connect")) {
        win.send(id, Packet::new("kdeconnect.clipboard.connect", json!({"content": text, "timestamp": ts})));
    }
}

pub fn receive(_win: &Window, _id: &str, p: &Packet) {
    let Some(text) = p.str("content").filter(|s| !s.is_empty()) else { return };
    if p.kind == "kdeconnect.clipboard.connect" {
        let ts = p.int("timestamp").unwrap_or(0);
        if ts == 0 || ts <= CURRENT.with(|c| c.borrow().1) {
            return;
        }
    }
    if CURRENT.with(|c| c.borrow().0 == text) {
        return;
    }
    set(text);
}

/// Test instances: as if you had copied `text` on the phone.
#[cfg(feature = "testhooks")]
pub fn test_local_change(text: &str) {
    changed_locally(text.to_string());
}
