// SPDX-License-Identifier: GPL-3.0-only
//! Media control, both ways:
//! - the paired computer's players (title, artist, album art, play/pause, seek, volume) for the
//!   Remote tab;
//! - this phone's MPRIS players (any app on the session bus) for the computer to control.

use std::cell::RefCell;
use std::collections::HashMap;

use gtk::glib::{self, Variant};
use gtk::prelude::*;
use serde_json::{Value, json};

use super::dbus;
use crate::net::{Packet, Payload};
use crate::ui::window::{Changed, Window};

#[derive(Clone, Debug, Default)]
pub struct Player {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    /// Position and length in ms; `pos_at` is when the position was reported (monotonic µs).
    pub pos: i64,
    pub pos_at: i64,
    pub length: i64,
    pub volume: i64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    pub art_url: String,
    pub art: Option<glib::Bytes>,
}

impl Player {
    /// Where playback is now, counting the time since it was reported.
    pub fn position_now(&self) -> i64 {
        if self.playing && self.pos_at > 0 {
            let p = self.pos + (glib::monotonic_time() - self.pos_at) / 1000;
            if self.length > 0 { p.min(self.length) } else { p }
        } else {
            self.pos
        }
    }
}

/// A paired device's players.
#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub players: Vec<String>,
    pub current: String,
    pub state: HashMap<String, Player>,
}

impl Remote {
    pub fn player(&self) -> Option<&Player> {
        self.state.get(&self.current)
    }
}

// ---------------------------------------------------------------- the other device's players

pub fn remote_packet(win: &Window, id: &str, p: Packet, payload: Option<Payload>) {
    let mut requests = vec![];
    {
        let mut media = win.i().media.borrow_mut();
        let r = media.entry(id.to_string()).or_default();
        if p.bool("transferringAlbumArt") {
            let (player, url) = (p.string("player"), p.string("albumArtUrl"));
            if let (Some(Payload::Bytes(b)), Some(pl)) = (payload, r.state.get_mut(&player)) {
                if pl.art_url == url {
                    pl.art = Some(glib::Bytes::from_owned(b));
                }
            }
        } else {
            if let Some(list) = p.body.get("playerList").and_then(Value::as_array) {
                let list: Vec<String> = list.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                for pl in &list {
                    if !r.state.contains_key(pl) {
                        requests.push(pl.clone());
                    }
                }
                r.state.retain(|k, _| list.contains(k));
                r.players = list;
                if !r.players.contains(&r.current) {
                    r.current = r.players.first().cloned().unwrap_or_default();
                }
            }
            if let Some(name) = p.str("player") {
                let pl = r.state.entry(name.to_string()).or_default();
                if let Some(v) = p.str("title") {
                    pl.title = v.to_string();
                }
                if let Some(v) = p.str("artist") {
                    pl.artist = v.to_string();
                }
                if let Some(v) = p.str("album") {
                    pl.album = v.to_string();
                }
                if p.has("isPlaying") {
                    pl.playing = p.bool("isPlaying");
                }
                if let Some(v) = p.int("pos") {
                    pl.pos = v;
                    pl.pos_at = glib::monotonic_time();
                }
                if let Some(v) = p.int("length") {
                    pl.length = v;
                }
                if let Some(v) = p.int("volume") {
                    pl.volume = v;
                }
                for (k, field) in [("canPlay", &mut pl.can_play), ("canPause", &mut pl.can_pause), ("canGoNext", &mut pl.can_next), ("canGoPrevious", &mut pl.can_prev), ("canSeek", &mut pl.can_seek)] {
                    if p.has(k) {
                        *field = p.bool(k);
                    }
                }
                if let Some(url) = p.str("albumArtUrl") {
                    if url != pl.art_url {
                        pl.art_url = url.to_string();
                        pl.art = None;
                        if !url.is_empty() {
                            requests.push(format!("art:{name}\n{url}"));
                        }
                    }
                }
            }
        }
    }
    for r in requests {
        if let Some(rest) = r.strip_prefix("art:") {
            let (player, url) = rest.split_once('\n').unwrap_or((rest, ""));
            win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": player, "albumArtUrl": url})));
        } else {
            win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": r, "requestNowPlaying": true, "requestVolume": true})));
        }
    }
    win.changed(Changed::Media(id.to_string()));
}

fn current(win: &Window, id: &str) -> Option<String> {
    win.i().media.borrow().get(id).map(|r| r.current.clone()).filter(|c| !c.is_empty())
}

/// Play, Pause, PlayPause, Next, Previous or Stop on the device's chosen player.
pub fn action(win: &Window, id: &str, action: &str) {
    if let Some(pl) = current(win, id) {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": pl, "action": action})));
        crate::app::haptic("button-pressed");
    }
}

pub fn seek(win: &Window, id: &str, offset_us: i64) {
    if let Some(pl) = current(win, id) {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": pl, "Seek": offset_us})));
    }
}

pub fn set_position(win: &Window, id: &str, ms: i64) {
    if let Some(pl) = current(win, id) {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": pl.clone(), "SetPosition": ms})));
        if let Some(p) = win.i().media.borrow_mut().get_mut(id).and_then(|r| r.state.get_mut(&pl)) {
            p.pos = ms;
            p.pos_at = glib::monotonic_time();
        }
    }
}

pub fn set_volume(win: &Window, id: &str, v: i64) {
    if let Some(pl) = current(win, id) {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": pl.clone(), "setVolume": v})));
        if let Some(p) = win.i().media.borrow_mut().get_mut(id).and_then(|r| r.state.get_mut(&pl)) {
            p.volume = v;
        }
    }
}

pub fn choose(win: &Window, id: &str, player: &str) {
    if let Some(r) = win.i().media.borrow_mut().get_mut(id) {
        r.current = player.to_string();
    }
    win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": player, "requestNowPlaying": true, "requestVolume": true})));
    win.changed(Changed::Media(id.to_string()));
}

pub fn refresh(win: &Window, id: &str) {
    win.send(id, Packet::new("kdeconnect.mpris.request", json!({"requestPlayerList": true})));
    if let Some(pl) = current(win, id) {
        win.send(id, Packet::new("kdeconnect.mpris.request", json!({"player": pl, "requestNowPlaying": true, "requestVolume": true})));
    }
}

// ---------------------------------------------------------------- this phone's players

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PATH: &str = "/org/mpris/MediaPlayer2";

thread_local! {
    /// Player name shown to the other side → bus name.
    static LOCAL: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn local_bus(player: &str) -> Option<String> {
    LOCAL.with(|l| l.borrow().iter().find(|(n, _)| n == player).map(|(_, b)| b.clone()))
}

async fn scan(conn: &gtk::gio::DBusConnection) {
    let Ok(r) = dbus::call(conn, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames", None).await else { return };
    let names: Vec<String> = r.child_value(0).get().unwrap_or_default();
    let mut list = vec![];
    for bus in names.into_iter().filter(|n| n.starts_with(PREFIX)) {
        // playerctld mirrors the other players; LinkCtrl doesn't list itself.
        if bus.ends_with(".playerctld") || bus.contains("LinkCtrl") {
            continue;
        }
        let ident = dbus::prop(conn, &bus, PATH, "org.mpris.MediaPlayer2", "Identity").await.and_then(|v| v.get::<String>());
        let mut name = ident.filter(|s| !s.is_empty()).unwrap_or_else(|| bus[PREFIX.len()..].split('.').next().unwrap_or("Player").to_string());
        let mut n = 2;
        while list.iter().any(|(x, _): &(String, String)| *x == name) {
            name = format!("{name} {n}");
            n += 1;
        }
        list.push((name, bus));
    }
    let changed = LOCAL.with(|l| *l.borrow() != list);
    LOCAL.with(|l| l.replace(list));
    if changed {
        if let Some(w) = Window::current() {
            send_player_list(&w, None);
        }
    }
}

/// Tells paired devices which players this phone has (to one device, or all).
pub fn send_player_list(win: &Window, to: Option<&str>) {
    if !crate::data::prefs::load().mpris_expose {
        return;
    }
    let names: Vec<String> = LOCAL.with(|l| l.borrow().iter().map(|(n, _)| n.clone()).collect());
    let p = Packet::new("kdeconnect.mpris", json!({"playerList": names, "supportAlbumArtPayload": true}));
    match to {
        Some(id) => {
            if win.device(id).is_some_and(|d| d.can("kdeconnect.mpris")) {
                win.send(id, p);
            }
        }
        None => win.send_all(p),
    }
}

async fn now_playing(conn: &gtk::gio::DBusConnection, bus: &str, player: &str) -> Option<Packet> {
    let d = dbus::props(conn, bus, PATH, PLAYER).await?;
    let meta = d.lookup_value("Metadata", None).map(|m| glib::VariantDict::new(Some(&m))).unwrap_or_else(|| glib::VariantDict::new(None));
    let s = |k: &str| dbus::dict_str(&meta, k).unwrap_or_default();
    let artists: Vec<String> = dbus::dict_get::<Vec<String>>(&meta, "xesam:artist").unwrap_or_default();
    let length = dbus::dict_get::<i64>(&meta, "mpris:length").or_else(|| dbus::dict_get::<u64>(&meta, "mpris:length").map(|v| v as i64)).unwrap_or(0);
    let pos = dbus::dict_get::<i64>(&d, "Position").unwrap_or(0);
    let status = dbus::dict_str(&d, "PlaybackStatus").unwrap_or_default();
    let b = |k: &str| dbus::dict_get::<bool>(&d, k).unwrap_or(false);
    let volume = (dbus::dict_get::<f64>(&d, "Volume").unwrap_or(1.0) * 100.0).round() as i64;
    let mut body = json!({
        "player": player,
        "title": s("xesam:title"),
        "artist": artists.join(", "),
        "album": s("xesam:album"),
        "length": length / 1000,
        "pos": pos / 1000,
        "isPlaying": status == "Playing",
        "canPause": b("CanPause"),
        "canPlay": b("CanPlay"),
        "canGoNext": b("CanGoNext"),
        "canGoPrevious": b("CanGoPrevious"),
        "canSeek": b("CanSeek"),
        "volume": volume,
    });
    let art = s("mpris:artUrl");
    if art.starts_with("file://") {
        body["albumArtUrl"] = json!(art);
    }
    if let Some(l) = dbus::dict_str(&d, "LoopStatus") {
        body["loopStatus"] = json!(l);
    }
    if let Some(sh) = dbus::dict_get::<bool>(&d, "Shuffle") {
        body["shuffle"] = json!(sh);
    }
    Some(Packet::new("kdeconnect.mpris", body))
}

/// A paired device controls this phone's players.
pub fn request(win: &Window, id: &str, p: &Packet) {
    let Some(conn) = dbus::session() else { return };
    let (w, id, p) = (win.clone(), id.to_string(), p.clone());
    crate::rt::spawn_local(async move {
        let player = p.string("player");
        let bus = local_bus(&player);
        if p.bool("requestPlayerList") || bus.is_none() {
            scan(&conn).await;
            send_player_list(&w, Some(&id));
        }
        let Some(bus) = bus else { return };
        if let Some(url) = p.str("albumArtUrl") {
            // Only the art of what's playing, and only local files.
            let path = glib::filename_from_uri(url).ok().map(|(p, _)| p);
            if let Some(bytes) = path.and_then(|p| std::fs::read(p).ok()).filter(|b| b.len() < 8 * 1024 * 1024) {
                w.engine().send_with_bytes(&id, Packet::new("kdeconnect.mpris", json!({"player": player, "albumArtUrl": url, "transferringAlbumArt": true})), bytes);
            }
            return;
        }
        if let Some(a) = p.str("action") {
            if ["Play", "Pause", "PlayPause", "Stop", "Next", "Previous"].contains(&a) {
                let _ = dbus::call(&conn, &bus, PATH, PLAYER, a, None).await;
            }
        }
        if let Some(v) = p.int("setVolume") {
            dbus::set_prop(&conn, &bus, PATH, PLAYER, "Volume", (v as f64 / 100.0).to_variant()).await;
        }
        if let Some(s) = p.int("Seek") {
            let _ = dbus::call(&conn, &bus, PATH, PLAYER, "Seek", Some(&(s,).to_variant())).await;
        }
        if let Some(ms) = p.int("SetPosition") {
            let cur = dbus::prop(&conn, &bus, PATH, PLAYER, "Position").await.and_then(|v| v.get::<i64>()).unwrap_or(0);
            let _ = dbus::call(&conn, &bus, PATH, PLAYER, "Seek", Some(&(ms * 1000 - cur,).to_variant())).await;
        }
        if let Some(l) = p.str("setLoopStatus") {
            dbus::set_prop(&conn, &bus, PATH, PLAYER, "LoopStatus", l.to_variant()).await;
        }
        if p.has("setShuffle") {
            dbus::set_prop(&conn, &bus, PATH, PLAYER, "Shuffle", p.bool("setShuffle").to_variant()).await;
        }
        if p.bool("requestNowPlaying") || p.bool("requestVolume") || p.has("action") {
            if let Some(np) = now_playing(&conn, &bus, &player).await {
                w.send(&id, np);
            }
        }
    });
}

pub fn start(_win: &Window) {
    let Some(conn) = dbus::session() else { return };
    let c = conn.clone();
    crate::rt::spawn_local(async move { scan(&c).await });
    // Players coming and going.
    let c = conn.clone();
    let sub = dbus::subscribe(&conn, Some("org.freedesktop.DBus"), Some("org.freedesktop.DBus"), Some("NameOwnerChanged"), Some("/org/freedesktop/DBus"), move |_, _, _, args: &Variant| {
        let name: String = args.child_value(0).get().unwrap_or_default();
        if name.starts_with(PREFIX) {
            let c = c.clone();
            glib::MainContext::default().spawn_local(async move { scan(&c).await });
        }
    });
    std::mem::forget(sub);
    // A player's state changed: tell the devices.
    let c = conn.clone();
    let sub = dbus::subscribe(&conn, None, Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), Some(PATH), move |sender, _, _, args: &Variant| {
        let iface: String = args.child_value(0).get().unwrap_or_default();
        if iface != PLAYER || !crate::data::prefs::load().mpris_expose {
            return;
        }
        let (c, sender) = (c.clone(), sender.to_string());
        glib::MainContext::default().spawn_local(async move {
            // The signal names the unique bus name; find the player it belongs to.
            let list = LOCAL.with(|l| l.borrow().clone());
            for (name, bus) in list {
                let owner = dbus::call(&c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetNameOwner", Some(&(bus.as_str(),).to_variant())).await.ok().and_then(|v| v.child_value(0).get::<String>());
                if owner.as_deref() == Some(sender.as_str()) {
                    if let (Some(np), Some(w)) = (now_playing(&c, &bus, &name).await, Window::current()) {
                        w.send_all(np);
                    }
                }
            }
        });
    });
    std::mem::forget(sub);
}
