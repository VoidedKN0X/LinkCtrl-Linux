// SPDX-License-Identifier: GPL-3.0-only
//! mDNS as KDE Connect 24.08+ does it (_kdeconnect._udp), through the Avahi daemon postmarketOS
//! runs: this phone is published under its device ID with its TCP port, and devices found that
//! way are connected to directly, which helps on networks that drop broadcasts.
//! Test instances never use it (Avahi is the real network).

use std::cell::RefCell;

use gtk::glib::{self, Variant};
use gtk::prelude::*;

use super::dbus;
use crate::ui::window::Window;

const AVAHI: &str = "org.freedesktop.Avahi";
const TYPE: &str = "_kdeconnect._udp";

thread_local! {
    static GROUP: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn txt(items: &[String]) -> Vec<Vec<u8>> {
    items.iter().map(|s| s.as_bytes().to_vec()).collect()
}

/// (Re)publishes this phone: after start, and when its name changes.
pub fn publish(win: &Window) {
    if crate::test_mode() || !crate::data::prefs::load().mdns {
        unpublish();
        return;
    }
    let Some(c) = dbus::system() else { return };
    let e = win.engine();
    crate::rt::spawn_local(async move {
        let port = e.tcp_port();
        if port == 0 {
            return;
        }
        let path = match GROUP.with(|g| g.borrow().clone()) {
            Some(p) => {
                let _ = dbus::call(&c, AVAHI, &p, "org.freedesktop.Avahi.EntryGroup", "Reset", None).await;
                p
            }
            None => {
                let Ok(r) = dbus::call(&c, AVAHI, "/", "org.freedesktop.Avahi.Server", "EntryGroupNew", None).await else { return };
                let Some(p) = r.child_value(0).get::<glib::variant::ObjectPath>() else { return };
                GROUP.with(|g| g.replace(Some(p.to_string())));
                p.to_string()
            }
        };
        let cfg = e.config();
        let records = txt(&[format!("id={}", e.device_id()), format!("name={}", cfg.name), format!("type={}", cfg.kind), "protocol=8".into()]);
        let args = (-1i32, -1i32, 0u32, e.device_id().to_string(), TYPE, "", "", port, records).to_variant();
        if dbus::call(&c, AVAHI, &path, "org.freedesktop.Avahi.EntryGroup", "AddService", Some(&args)).await.is_ok() {
            let _ = dbus::call(&c, AVAHI, &path, "org.freedesktop.Avahi.EntryGroup", "Commit", None).await;
        }
    });
}

fn unpublish() {
    let Some(p) = GROUP.with(|g| g.borrow_mut().take()) else { return };
    let Some(c) = dbus::system() else { return };
    crate::rt::spawn_local(async move {
        let _ = dbus::call(&c, AVAHI, &p, "org.freedesktop.Avahi.EntryGroup", "Free", None).await;
    });
}

async fn resolve(c: gtk::gio::DBusConnection, iface: i32, proto: i32, name: String, domain: String) {
    let Some(w) = Window::current() else { return };
    let e = w.engine();
    if name == e.device_id() || e.connected(&name) {
        return;
    }
    // aprotocol 0: IPv4
    let args = (iface, proto, name.as_str(), TYPE, domain.as_str(), 0i32, 0u32).to_variant();
    let Ok(r) = dbus::call(&c, AVAHI, "/", "org.freedesktop.Avahi.Server", "ResolveService", Some(&args)).await else { return };
    let addr: String = r.child_value(7).get().unwrap_or_default();
    let port: u16 = r.child_value(8).get().unwrap_or(0);
    let records: Vec<Vec<u8>> = r.child_value(9).get().unwrap_or_default();
    let protocol = records.iter().filter_map(|t| std::str::from_utf8(t).ok()).find_map(|t| t.strip_prefix("protocol=")).and_then(|v| v.parse().ok()).unwrap_or(-1);
    if let Ok(ip) = addr.parse() {
        e.discovered(ip, port, name, protocol);
    }
}

pub fn start(win: &Window) {
    if crate::test_mode() || !crate::data::prefs::load().mdns {
        return;
    }
    let Some(c) = dbus::system() else { return };
    // Publish once the TCP port is known.
    let w = win.clone();
    glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || publish(&w));
    let c2 = c.clone();
    crate::rt::spawn_local(async move {
        let args = (-1i32, -1i32, TYPE, "", 0u32).to_variant();
        let Ok(r) = dbus::call(&c2, AVAHI, "/", "org.freedesktop.Avahi.Server2", "ServiceBrowserPrepare", Some(&args)).await else { return };
        let Some(path) = r.child_value(0).get::<glib::variant::ObjectPath>() else { return };
        let path = path.to_string();
        let c3 = c2.clone();
        let sub = dbus::subscribe(&c2, Some(AVAHI), Some("org.freedesktop.Avahi.ServiceBrowser"), Some("ItemNew"), Some(&path), move |_, _, _, a: &Variant| {
            let iface: i32 = a.child_value(0).get().unwrap_or(-1);
            let proto: i32 = a.child_value(1).get().unwrap_or(-1);
            let name: String = a.child_value(2).get().unwrap_or_default();
            let domain: String = a.child_value(4).get().unwrap_or_default();
            glib::MainContext::default().spawn_local(resolve(c3.clone(), iface, proto, name, domain));
        });
        std::mem::forget(sub);
        let _ = dbus::call(&c2, AVAHI, &path, "org.freedesktop.Avahi.ServiceBrowser", "Start", None).await;
    });
}
