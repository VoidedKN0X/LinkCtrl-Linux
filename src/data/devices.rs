// SPDX-License-Identifier: GPL-3.0-only
//! Paired devices, kept in ~/.config/linkctrl/devices.json: name, type, the pinned certificate,
//! where it was last seen (to find it again by address), its battery and the plugins you turned
//! off for it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Known {
    pub id: String,
    pub name: String,
    /// desktop, laptop, phone, tablet or tv.
    pub kind: String,
    /// The pinned certificate (DER, base64).
    pub cert: String,
    pub last_ip: String,
    pub tcp_port: u16,
    pub last_seen: i64,
    pub paired_at: i64,
    /// Plugin keys turned off for this device.
    pub disabled: Vec<String>,
}

impl Known {
    pub fn cert_der(&self) -> Vec<u8> {
        crate::data::keys::unb64(&self.cert).unwrap_or_default()
    }
    pub fn enabled(&self, plugin: &str) -> bool {
        !self.disabled.iter().any(|d| d == plugin)
    }
}

/// What a newly paired device may not do until you switch it on for it (its page, "What it may do"):
/// reading and sending text messages, reading your contacts, moving the pointer and typing, running
/// your commands, and the clipboard. A device paired before this keeps its switches.
pub const OFF_AT_PAIRING: [&str; 5] = ["sms", "contacts", "input", "runcommand", "clipboard"];

impl Known {
    /// Call when a pairing is recorded: one that is new starts with [OFF_AT_PAIRING] off. Says
    /// whether it was new.
    pub fn start_pairing(&mut self) -> bool {
        let new = self.cert.is_empty();
        if new {
            for p in OFF_AT_PAIRING {
                if self.enabled(p) {
                    self.disabled.push(p.to_string());
                }
            }
        }
        new
    }
}

fn path() -> std::path::PathBuf {
    crate::data::prefs::dir().join("devices.json")
}

static CACHE: std::sync::Mutex<Option<Vec<Known>>> = std::sync::Mutex::new(None);

pub fn list() -> Vec<Known> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = c.as_ref() {
        return l.clone();
    }
    let l: Vec<Known> = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    *c = Some(l.clone());
    l
}

pub fn get(id: &str) -> Option<Known> {
    list().into_iter().find(|k| k.id == id)
}

fn save(all: &[Known]) {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(all.to_vec());
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_vec_pretty(all) {
        let tmp = p.with_extension("json.tmp");
        if crate::data::write_private(&tmp, &j).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// Changes (or adds) the device `id`.
pub fn update(id: &str, f: impl FnOnce(&mut Known)) {
    let mut all = list();
    match all.iter_mut().find(|k| k.id == id) {
        Some(k) => f(k),
        None => {
            let mut k = Known { id: id.to_string(), ..Default::default() };
            f(&mut k);
            all.push(k);
        }
    }
    save(&all);
}

pub fn remove(id: &str) {
    let mut all = list();
    all.retain(|k| k.id != id);
    save(&all);
}

/// No paired device is left in the file (not in memory: what is on the storage counts).
pub fn none_stored() -> bool {
    !std::fs::read(path()).is_ok_and(|b| serde_json::from_slice::<Vec<Known>>(&b).map_or(true, |l| !l.is_empty()))
}

/// What the engine needs: paired devices' certificates.
pub fn trusted() -> HashMap<String, Vec<u8>> {
    list().into_iter().filter(|k| !k.cert.is_empty()).map(|k| (k.id.clone(), k.cert_der())).collect()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_pairing_starts_with_the_powerful_plugins_off() {
        let mut k = Known { id: "a".into(), ..Default::default() };
        assert!(k.start_pairing());
        for p in OFF_AT_PAIRING {
            assert!(!k.enabled(p), "{p}");
        }
        assert!(k.enabled("battery") && k.enabled("share") && k.enabled("notifications"));
    }

    #[test]
    fn a_device_paired_before_keeps_its_switches() {
        let mut k = Known { id: "a".into(), cert: "AAAA".into(), disabled: vec!["sms".into()], ..Default::default() };
        assert!(!k.start_pairing());
        assert_eq!(k.disabled, vec!["sms".to_string()]);
        assert!(k.enabled("contacts") && k.enabled("input"));
    }
}
