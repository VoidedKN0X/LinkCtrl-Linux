// SPDX-License-Identifier: GPL-3.0-only
//! What KDE Connect's plugins do on the phone side, on the GTK main loop: each takes the packets
//! of its kind from paired devices and talks to the phone (D-Bus services, the clipboard,
//! notifications, the modem) through the system's own interfaces.

pub mod avahi;
pub mod battery;
pub mod clipboard;
pub mod contacts;
pub mod dbus;
pub mod findmyphone;
pub mod mpris;
pub mod notifications;
pub mod runcommand;
pub mod sftp;
pub mod share;
pub mod sms;
pub mod telephony;
pub mod volume;

use adw::prelude::*;
use serde_json::json;

use crate::i18n::{f, t};
use crate::net::{Packet, Payload};
use crate::ui::window::Window;

/// The plugins you can turn off per device: (key, name, icon, what it does).
pub fn list() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("battery", t("Battery"), "battery-good-symbolic", t("Share the battery level both ways")),
        ("clipboard", t("Clipboard"), "edit-paste-symbolic", t("Keep the clipboards in sync")),
        ("notifications", t("Notifications"), "preferences-system-notifications-symbolic", t("Send and show notifications")),
        ("share", t("Share"), "document-send-symbolic", t("Send and receive files, text and links")),
        ("ping", t("Ping"), "mail-send-symbolic", t("Send and receive pings")),
        ("findmyphone", t("Find my phone"), "find-location-symbolic", t("Ring this phone, or the other device")),
        ("mpris", t("Media control"), "multimedia-player-symbolic", t("Control each other's music and video players")),
        ("runcommand", t("Run commands"), "utilities-terminal-symbolic", t("Run the commands set up on the other device, and let it run yours")),
        ("input", t("Remote input"), "input-mouse-symbolic", t("Use this phone as a touchpad, keyboard and presenter")),
        ("volume", t("System volume"), "audio-volume-high-symbolic", t("Change each other's volume")),
        ("sms", t("Messages"), "mail-message-new-symbolic", t("Read and send text messages from the other device")),
        ("telephony", t("Calls"), "call-start-symbolic", t("Tell the other device about incoming calls")),
        ("contacts", t("Contacts"), "x-office-address-book-symbolic", t("Share this phone's contacts")),
        ("connectivity", t("Mobile network"), "network-cellular-signal-good-symbolic", t("Show this phone's signal on the other device")),
        ("sftp", t("Browse files"), "folder-remote-symbolic", t("Let the computer browse this phone's files (Settings turns it on)")),
    ]
}

/// Which per-device plugin a packet type belongs to.
pub fn plugin_of(kind: &str) -> &'static str {
    let k = kind.strip_prefix("kdeconnect.").unwrap_or(kind);
    match k.split('.').next().unwrap_or("") {
        "battery" => "battery",
        "clipboard" => "clipboard",
        "notification" => "notifications",
        "share" => "share",
        "ping" => "ping",
        "findmyphone" => "findmyphone",
        "mpris" => "mpris",
        "runcommand" => "runcommand",
        "mousepad" | "presenter" => "input",
        "systemvolume" => "volume",
        "sms" => "sms",
        "telephony" => "telephony",
        "contacts" => "contacts",
        "connectivity_report" => "connectivity",
        "sftp" => "sftp",
        _ => "",
    }
}

/// The plugin for this packet type isn't turned off for the device.
pub fn allowed(id: &str, kind: &str) -> bool {
    let p = plugin_of(kind);
    p.is_empty() || crate::data::devices::get(id).is_none_or(|d| d.enabled(p))
}

/// Starts watching the phone (battery, clipboard, notifications, players, modem, mDNS).
pub fn start(win: &Window) {
    battery::start(win);
    clipboard::start(win);
    notifications::start(win);
    mpris::start(win);
    telephony::start(win);
    sms::start(win);
    avahi::start(win);
    findmyphone::start(win);
}

/// A paired device connected: tell it what it should know and ask what we want to know.
pub fn connected(win: &Window, id: &str) {
    let Some(d) = win.device(id) else { return };
    if !d.paired {
        return;
    }
    battery::send_to(win, id);
    clipboard::connected(win, id);
    if d.can("kdeconnect.mpris.request") {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"requestPlayerList": true})));
    }
    if d.can("kdeconnect.runcommand.request") {
        win.send(id, Packet::new("kdeconnect.runcommand.request", json!({"requestCommandList": true})));
    }
    if d.can("kdeconnect.systemvolume.request") {
        win.send(id, Packet::new("kdeconnect.systemvolume.request", json!({"requestSinks": true})));
    }
    runcommand::send_list(win, id);
    volume::connected(win, id);
    mpris::send_player_list(win, Some(id));
    telephony::connectivity_report(win, Some(id));
}

pub fn disconnected(win: &Window, id: &str) {
    win.i().commands.borrow_mut().remove(id);
    win.i().sinks.borrow_mut().remove(id);
    notifications::device_gone(win, id);
}

/// A packet from a paired device.
pub fn handle(win: &Window, id: &str, p: Packet, payload: Option<Payload>) {
    if crate::test_mode() {
        eprintln!("LINKCTRL-TEST packet {} {}", p.kind, serde_json::Value::Object(p.body.clone()));
    }
    if !allowed(id, &p.kind) {
        return;
    }
    let prefs = crate::data::prefs::load();
    match p.kind.as_str() {
        "kdeconnect.ping" => ping(win, id, &p),
        "kdeconnect.battery" => battery::remote(win, id, &p),
        "kdeconnect.clipboard" | "kdeconnect.clipboard.connect" if prefs.clipboard_receive => clipboard::receive(win, id, &p),
        "kdeconnect.share.request" if prefs.share_receive => share::receive(win, id, p, payload),
        "kdeconnect.findmyphone.request" if prefs.find_my_phone => findmyphone::ring(win, id),
        "kdeconnect.notification" if prefs.notif_receive => notifications::from_device(win, id, p, payload),
        "kdeconnect.notification.request" if prefs.notif_send => notifications::request(win, id, &p),
        "kdeconnect.mpris" => mpris::remote_packet(win, id, p, payload),
        "kdeconnect.mpris.request" if prefs.mpris_expose => mpris::request(win, id, &p),
        "kdeconnect.runcommand" => runcommand::remote_list(win, id, &p),
        "kdeconnect.runcommand.request" if prefs.run_commands => runcommand::request(win, id, &p),
        "kdeconnect.systemvolume" => volume::remote(win, id, &p),
        "kdeconnect.systemvolume.request" if prefs.volume_expose => volume::request(win, id, &p),
        "kdeconnect.sms.request" | "kdeconnect.sms.request_conversations" | "kdeconnect.sms.request_conversation" | "kdeconnect.sms.request_attachment" if prefs.sms => sms::request(win, id, &p),
        "kdeconnect.telephony.request_mute" if prefs.telephony => telephony::mute_ringer(),
        "kdeconnect.contacts.request_all_uids_timestamps" | "kdeconnect.contacts.request_vcards_by_uid" if prefs.contacts => contacts::request(win, id, &p),
        "kdeconnect.connectivity_report.request" if prefs.connectivity => telephony::connectivity_report(win, Some(id)),
        "kdeconnect.sftp.request" if prefs.sftp => sftp::request(win, id, &p),
        _ => {}
    }
}

fn ping(win: &Window, id: &str, p: &Packet) {
    let name = win.device(id).map(|d| d.name).unwrap_or_default();
    let n = gtk::gio::Notification::new(&name);
    n.set_body(Some(p.str("message").filter(|m| !m.is_empty()).unwrap_or(t("Ping!"))));
    n.set_default_action_and_target_value("app.show-device", Some(&gtk::glib::Variant::from(id)));
    win.app().send_notification(Some(&format!("ping-{id}")), &n);
    if win.active() {
        win.toast(&f("Ping from {name}", &[("name", &name)]));
    }
}

/// Sends a ping (with a message, when given).
pub fn send_ping(win: &Window, id: &str, message: Option<&str>) -> bool {
    let body = match message {
        Some(m) if !m.is_empty() => json!({"message": m}),
        _ => json!({}),
    };
    win.send(id, Packet::new("kdeconnect.ping", body))
}
