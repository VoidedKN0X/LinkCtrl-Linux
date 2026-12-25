// SPDX-License-Identifier: GPL-3.0-only
//! Paired devices, kept in ~/.config/linkctrl/devices.json: name, type, the pinned certificate,
//! where it was last seen (to find it again by address), its battery and the plugins you turned
//! off for it.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::intact;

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
            self.restrict();
        }
        new
    }

    fn restrict(&mut self) {
        for p in OFF_AT_PAIRING {
            if self.enabled(p) {
                self.disabled.push(p.to_string());
            }
        }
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
    let (mut l, state) = intact::load_checked::<Vec<Known>>(&path());
    if state.suspect() {
        // (Of a damaged row there may be too little left to be a device.)
        l.retain(|k| !k.id.is_empty() && !k.cert.is_empty());
        // What a device may not do can be what couldn't be read.
        l.iter_mut().for_each(Known::restrict);
    }
    *c = Some(l.clone());
    l
}

pub fn get(id: &str) -> Option<Known> {
    list().into_iter().find(|k| k.id == id)
}

fn write_list(path: &std::path::Path, all: &[Known]) -> bool {
    serde_json::to_vec_pretty(all).is_ok_and(|j| intact::write(path, &j).is_ok())
}

/// False: the list isn't on disk (full); it counts until LinkCtrl closes.
fn save(all: &[Known]) -> bool {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(all.to_vec());
    write_list(&path(), all)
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

/// The list without `id`; None when it isn't in it.
fn without(mut all: Vec<Known>, id: &str) -> Option<Vec<Known>> {
    let n = all.len();
    all.retain(|k| k.id != id);
    (all.len() < n).then_some(all)
}

/// Unpairing from this phone. False: it isn't on disk, and the device is still paired.
pub fn remove(id: &str) -> bool {
    let Some(all) = without(list(), id) else { return true };
    if !write_list(&path(), &all) {
        return false;
    }
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
    true
}

/// The device ended the pairing: here it's over in any case. False: only until LinkCtrl closes, it isn't on disk.
pub fn dropped(id: &str) -> bool {
    without(list(), id).is_none_or(|all| save(&all))
}

/// "Forgot PIN?", when no device is left: the file goes, also one that couldn't be read. False: it is still there.
pub fn forget_file() -> bool {
    let _ = std::fs::remove_file(path());
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(vec![]);
    path().symlink_metadata().is_err()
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

    /// (The build machine is root, whom a folder without write permission doesn't stop: only this thread isn't.)
    #[test]
    fn a_list_that_is_not_written_says_so() {
        use std::os::unix::fs::PermissionsExt;
        unsafe extern "C" {
            fn setfsuid(uid: u32) -> i32;
        }
        unsafe { setfsuid(65534) };
        let d = std::env::temp_dir().join(format!("linkctrl-devices-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("devices.json");
        let two: Vec<Known> = ["a", "b"].iter().map(|i| Known { id: i.to_string(), ..Default::default() }).collect();
        assert!(write_list(&p, &two));
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(std::fs::write(d.join("x"), "x").is_err(), "nothing can be written here");
        let one = without(two.clone(), "a").unwrap();
        assert!(!write_list(&p, &one));
        assert_eq!(intact::load::<Vec<Known>>(&p).len(), 2);
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(write_list(&p, &one));
        assert_eq!(intact::load::<Vec<Known>>(&p)[0].id, "b");
        assert!(without(two, "c").is_none(), "nothing to write");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_device_paired_before_keeps_its_switches() {
        let mut k = Known { id: "a".into(), cert: "AAAA".into(), disabled: vec!["sms".into()], ..Default::default() };
        assert!(!k.start_pairing());
        assert_eq!(k.disabled, vec!["sms".to_string()]);
        assert!(k.enabled("contacts") && k.enabled("input"));
    }
}
