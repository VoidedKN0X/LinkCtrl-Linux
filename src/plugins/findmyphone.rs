// SPDX-License-Identifier: GPL-3.0-only
//! Find my phone: a paired device rings this phone (feedbackd's incoming-call feedback, through
//! silent mode, until you tap "Found it"); and ringing the other device from here.

use std::cell::Cell;

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::json;

use super::dbus;
use crate::i18n::{f, t};
use crate::net::Packet;
use crate::ui::window::Window;

thread_local! {
    static RINGING: Cell<Option<u32>> = const { Cell::new(None) };
    static SHOWN: std::cell::RefCell<Option<adw::Dialog>> = const { std::cell::RefCell::new(None) };
}

const FEEDBACK: &str = "org.sigxcpu.Feedback";

pub fn start(_win: &Window) {}

/// Test instances use a short tick instead of the ringtone.
fn event() -> &'static str {
    if crate::test_mode() { "button-pressed" } else { "phone-incoming-call" }
}

pub fn ring(win: &Window, id: &str) {
    let name = win.device(id).map(|d| d.name).unwrap_or_default();
    if RINGING.with(|r| r.get()).is_none() {
        if let Some(conn) = dbus::session() {
            crate::rt::spawn_local(async move {
                let hints = glib::VariantDict::new(None);
                hints.insert_value("profile", &"full".to_variant());
                hints.insert_value("important", &true.to_variant());
                let timeout: i32 = if crate::test_mode() { 2 } else { -1 };
                let r = dbus::call(&conn, FEEDBACK, "/org/sigxcpu/Feedback", FEEDBACK, "TriggerFeedback", Some(&(crate::app_id(), event(), hints.end(), timeout).to_variant())).await;
                if let Ok(v) = r {
                    RINGING.with(|r| r.set(v.child_value(0).get::<u32>()));
                }
            });
        }
    }
    // A full-width "Found it" over the app, and a notification for the lock screen.
    let n = gio::Notification::new(&f("{name} is looking for this phone", &[("name", &name)]));
    n.set_priority(gio::NotificationPriority::Urgent);
    n.set_default_action("app.found-it");
    n.add_button(t("Found it"), "app.found-it");
    win.app().send_notification(Some("findmyphone"), &n);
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
    if let Some(id) = RINGING.with(|r| r.take()) {
        if let Some(conn) = dbus::session() {
            crate::rt::spawn_local(async move {
                let _ = dbus::call(&conn, FEEDBACK, "/org/sigxcpu/Feedback", FEEDBACK, "EndFeedback", Some(&(id,).to_variant())).await;
            });
        }
    }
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
