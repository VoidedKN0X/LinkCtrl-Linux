// SPDX-License-Identifier: GPL-3.0-only
//! Notifications, both ways:
//! - this phone's notifications go to paired devices. Phosh has no API for reading other apps'
//!   notifications, so LinkCtrl listens on the session bus (a D-Bus monitor connection) for
//!   org.freedesktop.Notifications.Notify calls and their replies, and for NotificationClosed.
//!   Only apps you allowed are sent (an allow-list; every app starts off). Dismissing one on the
//!   computer closes it on the phone.
//! - paired devices' notifications show as phone notifications, with their icon, action buttons
//!   and a reply field when the other side offers one.

use std::cell::RefCell;
use std::collections::HashMap;

use adw::prelude::*;
use gtk::{gio, glib};
use serde_json::json;

use super::dbus;
use crate::i18n::{f, t};
use crate::net::{Packet, Payload};
use crate::ui::window::Window;

/// A phone notification we know of.
#[derive(Clone, Debug)]
struct Local {
    id: u32,
    app: String,
    title: String,
    body: String,
    time: i64,
}

enum Seen {
    /// A Notify call: its serial, sender and arguments.
    Call { serial: u32, sender: String, app: String, replaces: u32, summary: String, body: String, desktop: String },
    /// The reply to a Notify call: its reply serial, destination and the new ID.
    Reply { serial: u32, dest: String, id: u32 },
    Closed(u32),
}

thread_local! {
    static ACTIVE: RefCell<HashMap<u32, Local>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<HashMap<(String, u32), Local>> = RefCell::new(HashMap::new());
    /// Notifications paired devices showed on the phone, by (device, their ID).
    static SHOWN: RefCell<HashMap<(String, String), Shown>> = RefCell::new(HashMap::new());
}

/// What a device's notification offers here. Its buttons come back over the bus, where any program can press them:
/// only what is shown now goes to the device, and once.
struct Shown {
    /// Our notification ID.
    nid: String,
    title: String,
    actions: Vec<String>,
    reply: Option<String>,
}

impl Shown {
    fn take_action(&mut self, action: &str) -> bool {
        let known = self.actions.iter().any(|a| a == action);
        if known {
            self.actions.clear();
        }
        known
    }
}

/// The reply field [rid] of a notification of [dev]: its title, and with [take] it's used up.
fn reply_field(dev: &str, rid: &str, take: bool) -> Option<String> {
    SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        let (_, n) = s.iter_mut().find(|((d, _), n)| d == dev && n.reply.as_deref() == Some(rid))?;
        if take {
            n.reply = None;
        }
        Some(n.title.clone())
    })
}

fn paired(win: &Window, dev: &str) -> bool {
    win.device(dev).is_some_and(|d| d.paired)
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

/// Whether this app's notifications may go out (and remember apps we haven't seen yet).
fn app_allowed(app: &str) -> bool {
    let p = crate::data::prefs::load();
    match p.notif_apps.get(app) {
        Some(v) => *v,
        None => {
            let a = app.to_string();
            crate::data::prefs::update(|p| {
                p.notif_apps.insert(a, false);
            });
            false
        }
    }
}

fn packet(n: &Local, silent: bool) -> Packet {
    let with_body = crate::data::prefs::load().notif_body;
    let text = if with_body { n.body.clone() } else { String::new() };
    let ticker = if text.is_empty() { n.title.clone() } else { format!("{}: {}", n.title, text) };
    Packet::new(
        "kdeconnect.notification",
        json!({
            "id": n.id.to_string(),
            "appName": n.app,
            "title": n.title,
            "text": text,
            "ticker": ticker,
            "isClearable": true,
            "time": n.time.to_string(),
            "silent": silent,
        }),
    )
}

fn send_out(n: &Local, silent: bool) {
    let p = crate::data::prefs::load();
    if !p.notif_send || !app_allowed(&n.app) {
        return;
    }
    if let Some(w) = Window::current() {
        w.send_all(packet(n, silent));
    }
}

fn seen(s: Seen) {
    if crate::test_mode() {
        eprintln!("LINKCTRL-TEST notification seen");
    }
    match s {
        Seen::Call { serial, sender, app, replaces, summary, body, desktop } => {
            // Our own notifications (and the ones paired devices asked us to show) stay here.
            if desktop == crate::app_id() || app == "LinkCtrl" || app == crate::app_id() {
                return;
            }
            let app = if app.is_empty() { desktop } else { app };
            let n = Local { id: replaces, app, title: summary, body: strip_markup(&body), time: now_ms() };
            PENDING.with(|p| {
                let mut p = p.borrow_mut();
                if p.len() > 64 {
                    p.clear();
                }
                p.insert((sender, serial), n);
            });
        }
        Seen::Reply { serial, dest, id } => {
            let Some(mut n) = PENDING.with(|p| p.borrow_mut().remove(&(dest, serial))) else { return };
            let update = n.id != 0 && n.id == id;
            n.id = id;
            ACTIVE.with(|a| a.borrow_mut().insert(id, n.clone()));
            send_out(&n, update);
        }
        Seen::Closed(id) => {
            if let Some(n) = ACTIVE.with(|a| a.borrow_mut().remove(&id)) {
                let p = crate::data::prefs::load();
                if p.notif_send && p.notif_apps.get(&n.app).copied().unwrap_or(false) {
                    if let Some(w) = Window::current() {
                        w.send_all(Packet::new("kdeconnect.notification", json!({"id": id.to_string(), "isCancel": true})));
                    }
                }
            }
        }
    }
}

/// Notification bodies may carry a little markup (<b>, <i>, <a>): plain text for the other side.
fn strip_markup(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

fn parse(msg: &gio::DBusMessage) -> Option<Seen> {
    match msg.message_type() {
        gio::DBusMessageType::MethodCall if msg.member().as_deref() == Some("Notify") => {
            let b = msg.body()?;
            let app: String = b.child_value(0).get()?;
            let replaces: u32 = b.child_value(1).get()?;
            let summary: String = b.child_value(3).get()?;
            let body: String = b.child_value(4).get()?;
            let hints = glib::VariantDict::new(Some(&b.child_value(6)));
            let desktop = dbus::dict_str(&hints, "desktop-entry").unwrap_or_default();
            Some(Seen::Call { serial: msg.serial(), sender: msg.sender()?.to_string(), app, replaces, summary, body, desktop })
        }
        gio::DBusMessageType::MethodReturn => {
            let b = msg.body()?;
            if b.n_children() != 1 {
                return None;
            }
            let id: u32 = b.child_value(0).get()?;
            Some(Seen::Reply { serial: msg.reply_serial(), dest: msg.destination()?.to_string(), id })
        }
        gio::DBusMessageType::Signal if msg.member().as_deref() == Some("NotificationClosed") => {
            let id: u32 = msg.body()?.child_value(0).get()?;
            Some(Seen::Closed(id))
        }
        _ => None,
    }
}

pub fn start(_win: &Window) {
    if hook_os!("LINKCTRL_TEST_NO_MONITOR").is_some() {
        return;
    }
    let Some(addr) = gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE).ok() else { return };
    let (tx, rx) = async_channel::unbounded::<Seen>();
    glib::MainContext::default().spawn_local(async move {
        while let Ok(s) = rx.recv().await {
            seen(s);
        }
    });
    glib::MainContext::default().spawn_local(async move {
        let flags = gio::DBusConnectionFlags::AUTHENTICATION_CLIENT | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION;
        let conn = match gio::DBusConnection::for_address_future(&addr, flags, None::<&gio::DBusAuthObserver>).await {
            Ok(c) => c,
            Err(e) => {
                eprintln!("linkctrl: no bus connection for watching notifications: {e}");
                return;
            }
        };
        // Only the notification server's messages: Notify calls, its replies and its signals.
        let owner = dbus::call(&conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner", Some(&("org.freedesktop.Notifications",).to_variant())).await.ok().and_then(|v| v.child_value(0).get::<String>());
        let mut rules = vec![
            "type='method_call',interface='org.freedesktop.Notifications',member='Notify'".to_string(),
            "type='signal',interface='org.freedesktop.Notifications',member='NotificationClosed'".to_string(),
        ];
        match owner {
            Some(o) => rules.push(format!("type='method_return',sender='{o}'")),
            None => rules.push("type='method_return',sender='org.freedesktop.Notifications'".to_string()),
        }
        conn.add_filter(move |_, msg, incoming| {
            if !incoming {
                // Our own BecomeMonitor call must go out.
                return Some(msg.clone());
            }
            if let Some(s) = parse(msg) {
                let _ = tx.try_send(s);
            }
            // The BecomeMonitor reply is the one incoming message GDBus must see.
            if msg.message_type() == gio::DBusMessageType::MethodReturn && msg.sender().as_deref() == Some("org.freedesktop.DBus") {
                return Some(msg.clone());
            }
            None
        });
        let r = dbus::call(&conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus.Monitoring", "BecomeMonitor", Some(&(rules, 0u32).to_variant())).await;
        if let Err(e) = r {
            eprintln!("linkctrl: can't watch notifications: {e}");
            return;
        }
        if crate::test_mode() {
            eprintln!("LINKCTRL-TEST monitoring notifications (server {:?})", r.is_ok());
        }
        // The connection stays open (and monitoring) for as long as LinkCtrl runs.
        std::mem::forget(conn);
    });
}

/// A paired device asks for our notifications, or dismissed one of them.
pub fn request(win: &Window, id: &str, p: &Packet) {
    if p.bool("request") {
        let list: Vec<Local> = ACTIVE.with(|a| a.borrow().values().cloned().collect());
        let prefs = crate::data::prefs::load();
        for n in list {
            if prefs.notif_apps.get(&n.app).copied().unwrap_or(false) {
                win.send(id, packet(&n, true));
            }
        }
    }
    if let Some(cancel) = p.str("cancel") {
        if let Ok(nid) = cancel.parse::<u32>() {
            ACTIVE.with(|a| a.borrow_mut().remove(&nid));
            if let Some(conn) = dbus::session() {
                crate::rt::spawn_local(async move {
                    let _ = dbus::call(&conn, "org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "CloseNotification", Some(&(nid,).to_variant())).await;
                });
            }
        }
    }
}

fn local_id(dev: &str, their: &str) -> String {
    format!("dev-{}-{}", &dev[..dev.len().min(12)], glib::compute_checksum_for_string(glib::ChecksumType::Sha1, their).map(|s| s[..12].to_string()).unwrap_or_default())
}

/// A paired device's notification: shown on the phone, or withdrawn when it went away there.
pub fn from_device(win: &Window, dev: &str, p: Packet, payload: Option<Payload>) {
    let their = p.string("id");
    if their.is_empty() {
        return;
    }
    let nid = local_id(dev, &their);
    if p.bool("isCancel") {
        win.app().withdraw_notification(&nid);
        SHOWN.with(|s| s.borrow_mut().remove(&(dev.to_string(), their)));
        return;
    }
    // "Silent" ones are updates or the list on connecting: shown, but they don't buzz again.
    let name = win.device(dev).map(|d| d.name).unwrap_or_default();
    let app = p.string("appName");
    let title = p.str("title").filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| app.clone());
    let text = p.str("text").filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| p.string("ticker"));
    let n = gio::Notification::new(&title);
    let from = if app.is_empty() { name.clone() } else { f("{app} on {device}", &[("app", &app), ("device", &name)]) };
    n.set_body(Some(&if text.is_empty() { from } else { format!("{text}\n{from}") }));
    // (The phone's shell reads it: never one its reader could get stuck on.)
    if let Some(Payload::Bytes(b)) = payload.filter(|p| matches!(p, Payload::Bytes(b) if crate::picsize::sent_opens(b))) {
        let icon = gio::BytesIcon::new(&glib::Bytes::from_owned(b));
        n.set_icon(&icon);
    }
    if p.bool("silent") {
        n.set_priority(gio::NotificationPriority::Low);
    }
    n.set_default_action_and_target_value("app.show-device", Some(&dev.to_variant()));
    let actions: Vec<String> = p.strings("actions").into_iter().take(3).collect();
    for a in &actions {
        n.add_button_with_target_value(a, "app.notif-action", Some(&(dev.to_string(), their.clone(), a.clone()).to_variant()));
    }
    let reply = p.str("requestReplyId").filter(|s| !s.is_empty()).map(String::from);
    if let Some(reply) = &reply {
        n.add_button_with_target_value(t("Reply"), "app.notif-reply", Some(&(dev.to_string(), reply.clone(), title.clone()).to_variant()));
    }
    win.notify(Some(&nid), &n);
    SHOWN.with(|s| s.borrow_mut().insert((dev.to_string(), their), Shown { nid, title, actions, reply }));
}

/// An action button on a paired device's notification.
pub fn action(win: &Window, dev: &str, key: &str, action: &str) {
    let known = SHOWN.with(|s| s.borrow_mut().get_mut(&(dev.to_string(), key.to_string())).is_some_and(|n| n.take_action(action)));
    if !known || !paired(win, dev) {
        return;
    }
    win.send(dev, Packet::new("kdeconnect.notification.action", json!({"key": key, "action": action})));
}

/// Answers a paired device's notification (a chat message) with text: "device:reply ID".
pub fn reply(win: &Window, target: &str) {
    let Some((dev, reply_id)) = target.split_once(':') else { return };
    let Some(title) = reply_field(dev, reply_id, false).filter(|_| paired(win, dev)) else { return };
    let entry = gtk::Entry::builder().activates_default(true).placeholder_text(t("Reply")).build();
    let d = adw::AlertDialog::new(Some(&title), None);
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("send", t("Send"))]);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_response_appearance("send", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("send"));
    let (w, dev, rid) = (win.clone(), dev.to_string(), reply_id.to_string());
    d.connect_response(None, move |_, r| {
        let text = entry.text().to_string();
        if r == "send" && !text.trim().is_empty() && paired(&w, &dev) && reply_field(&dev, &rid, true).is_some() {
            w.send(&dev, Packet::new("kdeconnect.notification.reply", json!({"requestReplyId": rid, "message": text})));
        }
    });
    win.present();
    d.present(Some(win.widget()));
}

/// Withdraws the notifications a device showed here when it goes away.
pub fn device_gone(win: &Window, dev: &str) {
    let ids: Vec<String> = SHOWN.with(|s| {
        let mut s = s.borrow_mut();
        let keys: Vec<_> = s.keys().filter(|(d, _)| d == dev).cloned().collect();
        keys.into_iter().filter_map(|k| s.remove(&k)).map(|n| n.nid).collect()
    });
    for id in ids {
        win.app().withdraw_notification(&id);
    }
}

/// The apps seen sending notifications, for the allow-list screen.
pub fn known_apps() -> Vec<(String, bool)> {
    crate::data::prefs::load().notif_apps.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_shown_goes_back_and_once() {
        let n = |a: &[&str], r: Option<&str>| Shown { nid: "x".into(), title: "Ann".into(), actions: a.iter().map(|a| a.to_string()).collect(), reply: r.map(String::from) };
        let mut a = n(&["Mark as read", "Mute"], None);
        assert!(!a.take_action("Delete") && a.take_action("Mute") && !a.take_action("Mark as read") && !a.take_action("Mute"));
        SHOWN.with(|s| s.borrow_mut().insert(("pc".into(), "1".into()), n(&[], Some("r1"))));
        assert!(reply_field("other", "r1", true).is_none() && reply_field("pc", "r2", true).is_none());
        // Opening the question uses nothing up, sending does.
        assert_eq!(reply_field("pc", "r1", false).as_deref(), Some("Ann"));
        assert!(reply_field("pc", "r1", true).is_some() && reply_field("pc", "r1", true).is_none());
    }
}
