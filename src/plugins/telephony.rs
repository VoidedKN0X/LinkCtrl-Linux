// SPDX-License-Identifier: GPL-3.0-only
//! The phone side of calls and the mobile network, through ModemManager on the system bus:
//! - incoming calls to paired devices (ringing, talking, missed), and muting the ringer from there;
//! - the signal strength and network type ("connectivity report");
//! - sending text messages (ModemManager's Messaging interface) for the SMS plugin.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gtk::glib::{self, Variant};
use gtk::prelude::*;
use serde_json::json;

use super::dbus;
use crate::net::Packet;
use crate::ui::window::Window;

const MM: &str = "org.freedesktop.ModemManager1";
const MODEM: &str = "org.freedesktop.ModemManager1.Modem";
const CALL: &str = "org.freedesktop.ModemManager1.Call";
const MESSAGING: &str = "org.freedesktop.ModemManager1.Modem.Messaging";

#[derive(Clone, Default)]
struct CallState {
    number: String,
    incoming: bool,
    rang: bool,
    talked: bool,
    last_event: String,
}

thread_local! {
    static MODEMS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CALLS: RefCell<HashMap<String, CallState>> = RefCell::new(HashMap::new());
    static LAST_SIGNAL: RefCell<String> = const { RefCell::new(String::new()) };
    /// The feedback profile before a paired device muted the ringer.
    static MUTED_FROM: RefCell<Option<String>> = const { RefCell::new(None) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
}

fn conn() -> Option<gtk::gio::DBusConnection> {
    dbus::system()
}

async fn modems(c: &gtk::gio::DBusConnection) -> Vec<String> {
    let Ok(r) = dbus::call(c, MM, "/org/freedesktop/ModemManager1", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None).await else { return vec![] };
    let objs = r.child_value(0);
    let mut out = vec![];
    for i in 0..objs.n_children() {
        let e = objs.child_value(i);
        let path = e.child_value(0).get::<glib::variant::ObjectPath>().map(|p| p.to_string()).unwrap_or_default();
        let ifaces = e.child_value(1);
        let has = (0..ifaces.n_children()).any(|j| ifaces.child_value(j).child_value(0).get::<String>().as_deref() == Some(MODEM));
        if has {
            out.push(path);
        }
    }
    out
}

fn send_event(ev: &str, number: &str, cancel: bool) {
    let p = crate::data::prefs::load();
    if !p.telephony {
        return;
    }
    let name = super::contacts::name_for(number).unwrap_or_else(|| number.to_string());
    let mut body = json!({"event": ev, "phoneNumber": number, "contactName": name});
    if cancel {
        body["isCancel"] = json!(true);
    }
    if let Some(w) = Window::current() {
        w.send_all(Packet::new("kdeconnect.telephony", body));
    }
}

fn call_state(path: &str, state: i32) {
    let mut events: Vec<(String, String, bool)> = vec![];
    let mut ended = false;
    CALLS.with(|calls| {
        let mut calls = calls.borrow_mut();
        let Some(c) = calls.get_mut(path) else { return };
        if !c.incoming {
            return;
        }
        match state {
            // ringing-in, waiting
            3 | 6 if !c.rang => {
                c.rang = true;
                c.last_event = "ringing".into();
                events.push(("ringing".into(), c.number.clone(), false));
            }
            // active
            4 if !c.talked => {
                c.talked = true;
                if !c.last_event.is_empty() {
                    events.push((c.last_event.clone(), c.number.clone(), true));
                }
                c.last_event = "talking".into();
                events.push(("talking".into(), c.number.clone(), false));
            }
            // terminated
            7 => {
                if !c.last_event.is_empty() {
                    events.push((c.last_event.clone(), c.number.clone(), true));
                }
                if c.rang && !c.talked {
                    events.push(("missedCall".into(), c.number.clone(), false));
                }
                ended = true;
            }
            _ => {}
        }
        if ended {
            calls.remove(path);
        }
    });
    for (ev, num, cancel) in events {
        send_event(&ev, &num, cancel);
    }
    if ended && CALLS.with(|c| c.borrow().is_empty()) {
        restore_ringer();
    }
}

async fn call_added(c: gtk::gio::DBusConnection, path: String) {
    let Some(d) = dbus::props(&c, MM, &path, CALL).await else { return };
    let number = dbus::dict_str(&d, "Number").unwrap_or_default();
    let direction = dbus::dict_get::<i32>(&d, "Direction").unwrap_or(0);
    let state = dbus::dict_get::<i32>(&d, "State").unwrap_or(0);
    CALLS.with(|calls| calls.borrow_mut().insert(path.clone(), CallState { number, incoming: direction == 1, ..Default::default() }));
    call_state(&path, state);
}

/// The ringer goes quiet (a paired computer's "mute" button) until the call ends.
pub fn mute_ringer() {
    if CALLS.with(|c| c.borrow().is_empty()) {
        return;
    }
    let Some(c) = dbus::session() else { return };
    crate::rt::spawn_local(async move {
        let cur = dbus::prop(&c, "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "Profile").await.and_then(|v| v.get::<String>());
        if MUTED_FROM.with(|m| m.borrow().is_some()) {
            return;
        }
        MUTED_FROM.with(|m| m.replace(Some(cur.unwrap_or_else(|| "full".into()))));
        dbus::set_prop(&c, "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "Profile", "silent".to_variant()).await;
    });
}

fn restore_ringer() {
    let Some(prev) = MUTED_FROM.with(|m| m.borrow_mut().take()) else { return };
    let Some(c) = dbus::session() else { return };
    crate::rt::spawn_local(async move {
        dbus::set_prop(&c, "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback", "Profile", prev.to_variant()).await;
    });
}

/// KDE Connect's network type names (as Android reports them).
fn network_type(tech: u32) -> &'static str {
    if tech & 0x8000 != 0 {
        "5G"
    } else if tech & (0x4000 | 0x10000 | 0x20000) != 0 {
        "LTE"
    } else if tech & (64 | 128 | 256 | 512) != 0 {
        "HSPA"
    } else if tech & 32 != 0 {
        "UMTS"
    } else if tech & 16 != 0 {
        "EDGE"
    } else if tech & 8 != 0 {
        "GPRS"
    } else if tech & (2 | 4) != 0 {
        "GSM"
    } else if tech & (1024 | 2048 | 4096 | 8192) != 0 {
        "CDMA2000"
    } else {
        "Unknown"
    }
}

/// Signal strength and network type of each modem, to one device or all (only when it changed).
pub fn connectivity_report(win: &Window, to: Option<&str>) {
    if !crate::data::prefs::load().connectivity {
        return;
    }
    let Some(c) = conn() else { return };
    let (w, to) = (win.clone(), to.map(String::from));
    crate::rt::spawn_local(async move {
        let list = MODEMS.with(|m| m.borrow().clone());
        let mut subs = serde_json::Map::new();
        for (i, path) in list.iter().enumerate() {
            let Some(d) = dbus::props(&c, MM, path, MODEM).await else { continue };
            let quality = d.lookup_value("SignalQuality", None).and_then(|v| v.child_value(0).get::<u32>()).unwrap_or(0);
            let tech = dbus::dict_get::<u32>(&d, "AccessTechnologies").unwrap_or(0);
            let state = dbus::dict_get::<i32>(&d, "State").unwrap_or(0);
            // registered (8) or better: there's a network
            let strength = if state < 8 { -1 } else { (quality as i64 * 5 / 101).min(4) };
            subs.insert(i.to_string(), json!({"networkType": network_type(tech), "signalStrength": strength}));
        }
        if subs.is_empty() {
            return;
        }
        let body = json!({"signalStrengths": subs});
        let key = body.to_string();
        let p = Packet::new("kdeconnect.connectivity_report", body);
        match to {
            Some(id) => {
                if w.device(&id).is_some_and(|d| d.can("kdeconnect.connectivity_report")) {
                    w.send(&id, p);
                }
            }
            None => {
                if LAST_SIGNAL.with(|l| l.replace(key.clone())) != key {
                    w.send_all(p);
                }
            }
        }
    });
}

/// Sends a text message to each address with the first modem. Returns false without a modem.
pub async fn send_sms(numbers: Vec<String>, text: String) -> bool {
    let Some(c) = conn() else { return false };
    let Some(modem) = MODEMS.with(|m| m.borrow().first().cloned()) else { return false };
    let mut ok = true;
    for n in numbers {
        let props = glib::VariantDict::new(None);
        props.insert_value("number", &n.to_variant());
        props.insert_value("text", &text.to_variant());
        let r = dbus::call(&c, MM, &modem, MESSAGING, "Create", Some(&(props.end(),).to_variant())).await;
        let Ok(path) = r.map(|v| v.child_value(0).get::<glib::variant::ObjectPath>().map(|p| p.to_string()).unwrap_or_default()) else {
            ok = false;
            continue;
        };
        if dbus::call(&c, MM, &path, "org.freedesktop.ModemManager1.Sms", "Send", None).await.is_err() {
            ok = false;
        }
    }
    ok
}

pub fn start(_win: &Window) {
    if STARTED.with(|s| s.replace(true)) || std::env::var_os("LINKCTRL_TEST_NO_MODEM").is_some() {
        return;
    }
    let Some(c) = conn() else { return };
    let c2 = c.clone();
    crate::rt::spawn_local(async move {
        let list = modems(&c2).await;
        MODEMS.with(|m| m.replace(list));
    });
    // Modems coming and going.
    let c2 = c.clone();
    let sub = dbus::subscribe(&c, Some(MM), Some("org.freedesktop.DBus.ObjectManager"), None, Some("/org/freedesktop/ModemManager1"), move |_, _, _, _| {
        let c = c2.clone();
        glib::MainContext::default().spawn_local(async move {
            let list = modems(&c).await;
            MODEMS.with(|m| m.replace(list));
        });
    });
    std::mem::forget(sub);
    let c2 = c.clone();
    let sub = dbus::subscribe(&c, Some(MM), Some("org.freedesktop.ModemManager1.Modem.Voice"), Some("CallAdded"), None, move |_, _, _, args: &Variant| {
        if let Some(p) = args.child_value(0).get::<glib::variant::ObjectPath>() {
            glib::MainContext::default().spawn_local(call_added(c2.clone(), p.to_string()));
        }
    });
    std::mem::forget(sub);
    let sub = dbus::subscribe(&c, Some(MM), Some(CALL), Some("StateChanged"), None, move |_, path, _, args: &Variant| {
        let new: i32 = args.child_value(1).get().unwrap_or(0);
        call_state(path, new);
    });
    std::mem::forget(sub);
    let sub = dbus::subscribe(&c, Some(MM), Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), None, move |_, _, _, args: &Variant| {
        let iface: String = args.child_value(0).get().unwrap_or_default();
        if iface == MODEM {
            if let Some(w) = Window::current() {
                connectivity_report(&w, None);
            }
        }
    });
    std::mem::forget(sub);
    let c2 = c.clone();
    let sub = dbus::subscribe(&c, Some(MM), Some(MESSAGING), Some("Added"), None, move |_, _, _, args: &Variant| {
        let received: bool = args.child_value(1).get().unwrap_or(false);
        let Some(p) = args.child_value(0).get::<glib::variant::ObjectPath>() else { return };
        if !received {
            return;
        }
        let (c, path) = (c2.clone(), p.to_string());
        glib::MainContext::default().spawn_local(async move {
            // Give the SMS a moment to be complete (multi-part messages).
            glib::timeout_future(std::time::Duration::from_millis(1500)).await;
            let Some(d) = dbus::props(&c, MM, &path, "org.freedesktop.ModemManager1.Sms").await else { return };
            let number = dbus::dict_str(&d, "Number").unwrap_or_default();
            let text = dbus::dict_str(&d, "Text").unwrap_or_default();
            super::sms::from_modem(&number, &text);
        });
    });
    std::mem::forget(sub);
}
