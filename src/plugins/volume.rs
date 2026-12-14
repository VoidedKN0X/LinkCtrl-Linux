// SPDX-License-Identifier: GPL-3.0-only
//! System volume, both ways: the paired computer's audio outputs (volume, mute, which one is
//! used), and this phone's outputs for the computer (through PipeWire's PulseAudio interface, pactl).

use std::cell::{Cell, RefCell};

use gtk::{gio, glib};
use gtk::prelude::*;
use serde_json::{Value, json};

use crate::net::Packet;
use crate::ui::window::{Changed, Window};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sink {
    pub name: String,
    pub description: String,
    pub volume: i64,
    pub max: i64,
    pub muted: bool,
    pub enabled: bool,
}

fn sink_from(v: &Value) -> Option<Sink> {
    Some(Sink {
        name: v.get("name")?.as_str()?.to_string(),
        description: v.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
        volume: v.get("volume").and_then(Value::as_i64).unwrap_or(0),
        max: v.get("maxVolume").and_then(Value::as_i64).unwrap_or(65536),
        muted: v.get("muted").and_then(Value::as_bool).unwrap_or(false),
        enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// The other device's outputs, or a change to one of them.
pub fn remote(win: &Window, id: &str, p: &Packet) {
    {
        let mut all = win.i().sinks.borrow_mut();
        let list = all.entry(id.to_string()).or_default();
        if let Some(a) = p.body.get("sinkList").and_then(Value::as_array) {
            *list = a.iter().filter_map(sink_from).collect();
        } else if let Some(name) = p.str("name") {
            if let Some(s) = list.iter_mut().find(|s| s.name == name) {
                if let Some(v) = p.int("volume") {
                    s.volume = v;
                }
                if p.has("muted") {
                    s.muted = p.bool("muted");
                }
                if p.has("enabled") && p.bool("enabled") {
                    for o in list.iter_mut() {
                        o.enabled = o.name == name;
                    }
                }
            }
        }
    }
    win.changed(Changed::Volume(id.to_string()));
}

pub fn set_volume(win: &Window, id: &str, name: &str, v: i64) {
    win.send(id, Packet::new("kdeconnect.systemvolume.request", json!({"name": name, "volume": v})));
}

pub fn set_muted(win: &Window, id: &str, name: &str, muted: bool) {
    win.send(id, Packet::new("kdeconnect.systemvolume.request", json!({"name": name, "muted": muted})));
}

pub fn set_default(win: &Window, id: &str, name: &str) {
    win.send(id, Packet::new("kdeconnect.systemvolume.request", json!({"name": name, "enabled": true})));
}

pub fn refresh(win: &Window, id: &str) {
    win.send(id, Packet::new("kdeconnect.systemvolume.request", json!({"requestSinks": true})));
}

// ---------------------------------------------------------------- this phone's outputs

thread_local! {
    static LAST: RefCell<Vec<Sink>> = const { RefCell::new(Vec::new()) };
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}

fn pactl(args: &[&str]) -> Option<gio::Subprocess> {
    let mut argv = vec![std::ffi::OsStr::new("pactl")];
    argv.extend(args.iter().map(std::ffi::OsStr::new));
    gio::Subprocess::newv(&argv, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE).ok()
}

async fn output(args: &[&str]) -> Option<String> {
    let p = pactl(args)?;
    let (out, _) = p.communicate_utf8_future(None).await.ok()?;
    out.map(|s| s.to_string())
}

/// The phone's outputs: name, description, volume (PulseAudio units, 65536 = 100 %), mute, default.
async fn sinks() -> Vec<Sink> {
    let default = output(&["get-default-sink"]).await.unwrap_or_default().trim().to_string();
    let Some(json) = output(&["--format=json", "list", "sinks"]).await else { return vec![] };
    let v: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| {
                    let name = s.get("name")?.as_str()?.to_string();
                    let vol = s.get("volume").and_then(Value::as_object).and_then(|o| o.values().next()).and_then(|c| c.get("value")).and_then(Value::as_i64).unwrap_or(0);
                    Some(Sink {
                        description: s.get("description").and_then(Value::as_str).unwrap_or(&name).to_string(),
                        enabled: name == default,
                        name,
                        volume: vol,
                        max: 65536,
                        muted: s.get("mute").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn list_packet(list: &[Sink]) -> Packet {
    let a: Vec<Value> = list.iter().map(|s| json!({"name": s.name, "description": s.description, "volume": s.volume, "maxVolume": s.max, "muted": s.muted, "enabled": s.enabled})).collect();
    Packet::new("kdeconnect.systemvolume", json!({"sinkList": a}))
}

async fn push_changes() {
    let now = sinks().await;
    let changed = LAST.with(|l| *l.borrow() != now);
    if changed {
        LAST.with(|l| l.replace(now.clone()));
        if let Some(w) = Window::current() {
            w.send_all(list_packet(&now));
        }
    }
}

/// Follows the phone's volume while a paired device watches it (`pactl subscribe`).
fn watch() {
    if WATCHING.with(|w| w.replace(true)) {
        return;
    }
    let Some(p) = pactl(&["subscribe"]) else { return };
    let Some(out) = p.stdout_pipe() else { return };
    let input = gio::DataInputStream::new(&out);
    glib::MainContext::default().spawn_local(async move {
        let _keep = p;
        let pending = std::rc::Rc::new(Cell::new(false));
        while let Ok(Some(line)) = input.read_line_utf8_future(glib::Priority::DEFAULT).await {
            if !line.contains("sink") && !line.contains("server") || pending.get() {
                continue;
            }
            // Several events come at once: look once, a moment later.
            pending.set(true);
            let pending = pending.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                pending.set(false);
                glib::MainContext::default().spawn_local(push_changes());
            });
        }
        WATCHING.with(|w| w.set(false));
    });
}

/// A paired device connected: tell it this phone's outputs, as KDE Connect's provider does.
pub fn connected(win: &Window, id: &str) {
    if !crate::data::prefs::load().volume_expose || !win.device(id).is_some_and(|d| d.can("kdeconnect.systemvolume")) {
        return;
    }
    let (w, id) = (win.clone(), id.to_string());
    crate::rt::spawn_local(async move {
        let list = sinks().await;
        if list.is_empty() {
            return;
        }
        LAST.with(|l| l.replace(list.clone()));
        w.send(&id, list_packet(&list));
        watch();
    });
}

/// A paired device asks for or changes this phone's outputs.
pub fn request(win: &Window, id: &str, p: &Packet) {
    let (w, id, p) = (win.clone(), id.to_string(), p.clone());
    crate::rt::spawn_local(async move {
        if p.bool("requestSinks") {
            let list = sinks().await;
            LAST.with(|l| l.replace(list.clone()));
            w.send(&id, list_packet(&list));
            watch();
            return;
        }
        let Some(name) = p.str("name").map(String::from) else { return };
        if !sinks().await.iter().any(|s| s.name == name) {
            return;
        }
        if let Some(v) = p.int("volume") {
            let v = v.clamp(0, 65536 * 3 / 2).to_string();
            let _ = output(&["set-sink-volume", &name, &v]).await;
        }
        if p.has("muted") {
            let _ = output(&["set-sink-mute", &name, if p.bool("muted") { "1" } else { "0" }]).await;
        }
        if p.has("enabled") && p.bool("enabled") {
            let _ = output(&["set-default-sink", &name]).await;
        }
        push_changes().await;
    });
}
