// SPDX-License-Identifier: GPL-3.0-only
//! Run commands, both ways: the commands set up on the paired computer (run with one tap), and
//! commands you set up on this phone that paired devices may run.

use serde_json::{Value, json};

use crate::i18n::f;
use crate::net::Packet;
use crate::ui::window::{Changed, Window};

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteCommand {
    pub key: String,
    pub name: String,
    pub command: String,
}

/// The device's command list (a JSON object in a string: {key: {name, command}}).
pub fn remote_list(win: &Window, id: &str, p: &Packet) {
    let Some(raw) = p.body.get("commandList") else { return };
    let v: Value = match raw {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        other => other.clone(),
    };
    let mut list: Vec<RemoteCommand> = v
        .as_object()
        .map(|o| o.iter().map(|(k, c)| RemoteCommand { key: k.clone(), name: c.get("name").and_then(Value::as_str).unwrap_or(k).to_string(), command: c.get("command").and_then(Value::as_str).unwrap_or("").to_string() }).collect())
        .unwrap_or_default();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    win.i().commands.borrow_mut().insert(id.to_string(), list);
    win.changed(Changed::Commands(id.to_string()));
}

pub fn run_remote(win: &Window, id: &str, c: &RemoteCommand) {
    if win.send(id, Packet::new("kdeconnect.runcommand.request", json!({"key": c.key}))) {
        crate::app::haptic(crate::haptic::TOUCH);
        win.toast(&f("Running “{name}”", &[("name", &c.name)]));
    }
}

/// Opens the command settings on the other device (KDE Connect's "Edit commands").
pub fn setup_remote(win: &Window, id: &str) {
    win.send(id, Packet::new("kdeconnect.runcommand.request", json!({"setup": true})));
}

pub fn refresh(win: &Window, id: &str) {
    win.send(id, Packet::new("kdeconnect.runcommand.request", json!({"requestCommandList": true})));
}

fn list_packet() -> Packet {
    let p = crate::data::prefs::load();
    let mut o = serde_json::Map::new();
    for c in &p.commands {
        o.insert(c.key.clone(), json!({"name": c.name, "command": c.command}));
    }
    Packet::new("kdeconnect.runcommand", json!({"commandList": Value::Object(o).to_string(), "canAddCommand": false}))
}

/// Our commands, to one device or (after editing them) to all.
pub fn send_list(win: &Window, id: &str) {
    if !crate::data::prefs::load().run_commands {
        return;
    }
    if win.device(id).is_some_and(|d| d.can("kdeconnect.runcommand")) {
        win.send(id, list_packet());
    }
}

pub fn send_list_all(win: &Window) {
    for d in win.reachable() {
        send_list(win, &d.id);
    }
}

/// A paired device asks for our list, or runs one of our commands.
pub fn request(win: &Window, id: &str, p: &Packet) {
    if p.bool("requestCommandList") {
        send_list(win, id);
    }
    let Some(key) = p.str("key") else { return };
    let prefs = crate::data::prefs::load();
    let Some(c) = prefs.commands.iter().find(|c| c.key == key) else { return };
    let name = win.device(id).map(|d| d.name).unwrap_or_default();
    match gtk::gio::Subprocess::newv(&[std::ffi::OsStr::new("sh"), std::ffi::OsStr::new("-c"), std::ffi::OsStr::new(&c.command)], gtk::gio::SubprocessFlags::STDOUT_SILENCE | gtk::gio::SubprocessFlags::STDERR_SILENCE) {
        Ok(proc) => proc.wait_async(gtk::gio::Cancellable::NONE, |_| {}),
        Err(e) => eprintln!("linkctrl: couldn't run a command for {name}: {e}"),
    }
}
