// SPDX-License-Identifier: GPL-3.0-only
//! Find my phone: a paired device rings this phone (feedbackd's incoming-call feedback, through
//! silent mode, until you tap "Found it"); and ringing the other device from here.

use std::cell::RefCell;

use adw::prelude::*;
use gtk::gio;
use serde_json::json;

use super::feedback::Signal;
use crate::i18n::{f, t};
use crate::net::Packet;
use crate::ui::window::Window;

thread_local! {
    static RINGING: RefCell<Option<Signal>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Option<adw::Dialog>> = const { RefCell::new(None) };
}

/// Rings on until "Found it", but no longer than this.
const RING_S: i32 = 300;

pub fn start(_win: &Window) {}

pub fn ring(win: &Window, id: &str) {
    let name = win.device(id).map(|d| d.name).unwrap_or_default();
    // (Asked again while it rings: the five minutes start again.)
    let s = Signal::start(crate::app_id(), "phone-incoming-call", &[("profile", "full".to_variant()), ("important", true.to_variant())], RING_S);
    RINGING.with(|r| r.replace(Some(s)));
    // A full-width "Found it" over the app, and a notification for the lock screen.
    let n = gio::Notification::new(&f("{name} is looking for this phone", &[("name", &name)]));
    n.set_priority(gio::NotificationPriority::Urgent);
    n.set_default_action("app.found-it");
    n.add_button(t("Found it"), "app.found-it");
    win.notify(Some("findmyphone"), &n);
    if SHOWN.with(|s| s.borrow().is_some()) {
        return;
    }
    let col = gtk::Box::new(gtk::Orientation::Vertical, 18);
    col.set_margin_top(28);
    col.set_margin_bottom(28);
    col.set_margin_start(20);
    col.set_margin_end(20);
    let icon = gtk::Image::from_icon_name("find-location-symbolic");
    icon.set_pixel_size(72);
    icon.add_css_class("ring-icon");
    col.append(&icon);
    col.append(&gtk::Label::builder().label(f("{name} is looking for this phone", &[("name", &name)])).wrap(true).justify(gtk::Justification::Center).css_classes(["title-2"]).build());
    let found = gtk::Button::builder().label(t("Found it")).css_classes(["accent-button", "pill"]).build();
    found.connect_clicked(|_| stop());
    col.append(&found);
    let d = adw::Dialog::builder().child(&col).can_close(false).content_width(360).build();
    SHOWN.with(|s| s.replace(Some(d.clone())));
    win.present();
    d.present(Some(win.widget()));
}

/// "Found it": stop ringing.
pub fn stop() {
    RINGING.with(|r| r.take());
    if let Some(w) = Window::current() {
        w.app().withdraw_notification("findmyphone");
    }
    if let Some(d) = SHOWN.with(|s| s.borrow_mut().take()) {
        d.force_close();
    }
}

/// Rings the other device.
pub fn ring_remote(win: &Window, id: &str) {
    if win.send(id, Packet::new("kdeconnect.findmyphone.request", json!({}))) {
        let name = win.device(id).map(|d| d.name).unwrap_or_default();
        win.toast(&f("Ringing {name}", &[("name", &name)]));
    }
}
