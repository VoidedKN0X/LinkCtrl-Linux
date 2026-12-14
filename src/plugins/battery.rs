// SPDX-License-Identifier: GPL-3.0-only
//! Battery: this phone's charge and whether it's charging (UPower's display device) to paired
//! devices whenever it changes, and theirs on the device screens.

use std::cell::Cell;

use adw::prelude::*;
use gtk::glib;
use serde_json::json;

use super::dbus;
use crate::net::Packet;
use crate::ui::window::{Changed, Window};

thread_local! {
    /// (charge %, charging), -1 when unknown.
    static STATE: Cell<(i64, bool)> = const { Cell::new((-1, false)) };
}

const UPOWER: &str = "org.freedesktop.UPower";
const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE: &str = "org.freedesktop.UPower.Device";

/// KDE Connect's low-battery event below 15 %.
fn packet() -> Option<Packet> {
    let (charge, charging) = STATE.with(|s| s.get());
    if charge < 0 {
        return None;
    }
    let low = charge < 15 && !charging;
    Some(Packet::new("kdeconnect.battery", json!({"currentCharge": charge, "isCharging": charging, "thresholdEvent": if low { 1 } else { 0 }})))
}

pub fn send_to(win: &Window, id: &str) {
    if !crate::data::prefs::load().battery {
        return;
    }
    if let (Some(p), Some(d)) = (packet(), win.device(id)) {
        if d.can(&p.kind) {
            win.send(id, p);
        }
    }
}

fn from_sysfs() -> Option<(i64, bool)> {
    for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let p = e.path();
        if std::fs::read_to_string(p.join("type")).ok()?.trim() != "Battery" {
            continue;
        }
        let cap = std::fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        return Some((cap, matches!(status.trim(), "Charging" | "Full")));
    }
    None
}

async fn read(conn: &gtk::gio::DBusConnection) {
    let state = match dbus::props(conn, UPOWER, DISPLAY, DEVICE).await {
        Some(d) if dbus::dict_get::<bool>(&d, "IsPresent").unwrap_or(false) => {
            let pct = dbus::dict_get::<f64>(&d, "Percentage").unwrap_or(-1.0).round() as i64;
            // 1 charging, 4 fully charged, 5 pending charge
            let st = dbus::dict_get::<u32>(&d, "State").unwrap_or(0);
            Some((pct, matches!(st, 1 | 4 | 5)))
        }
        _ => from_sysfs(),
    };
    let Some(state) = state else { return };
    if STATE.with(|s| s.replace(state)) != state {
        if let Some(w) = Window::current() {
            if crate::data::prefs::load().battery {
                if let Some(p) = packet() {
                    w.send_all(p);
                }
            }
        }
    }
}

pub fn start(_win: &Window) {
    let Some(conn) = dbus::system() else {
        STATE.with(|s| s.set(from_sysfs().unwrap_or((-1, false))));
        return;
    };
    let c = conn.clone();
    crate::rt::spawn_local(async move { read(&c).await });
    let c = conn.clone();
    let sub = dbus::subscribe(&conn, Some(UPOWER), Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), Some(DISPLAY), move |_, _, _, _| {
        let c = c.clone();
        glib::MainContext::default().spawn_local(async move { read(&c).await });
    });
    std::mem::forget(sub);
}

/// A paired device's battery.
pub fn remote(win: &Window, id: &str, p: &Packet) {
    let charge = p.int("currentCharge").unwrap_or(-1);
    let charging = p.bool("isCharging");
    if let Some(d) = win.i().devices.borrow_mut().get_mut(id) {
        d.battery = if charge >= 0 { Some((charge, charging)) } else { None };
    }
    if p.int("thresholdEvent") == Some(1) {
        let name = win.device(id).map(|d| d.name).unwrap_or_default();
        let n = gtk::gio::Notification::new(&crate::i18n::f("{name}: battery low", &[("name", &name)]));
        n.set_body(Some(&format!("{charge} %")));
        win.app().send_notification(Some(&format!("battery-{id}")), &n);
    }
    win.changed(Changed::Device(id.to_string()));
    win.changed(Changed::Devices);
}
