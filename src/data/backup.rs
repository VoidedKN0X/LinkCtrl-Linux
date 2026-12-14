// SPDX-License-Identifier: GPL-3.0-only
//! Settings backups: the settings as a small JSON file ("linkctrl-settings"). Never the app lock,
//! this phone's certificate or the paired devices: those belong to this phone.

use serde_json::{Value, json};

use crate::data::prefs::Prefs;

pub const FORMAT: &str = "linkctrl-settings";
pub const VERSION: i64 = 1;
pub const MAX_BYTES: u64 = 256 * 1024;
const PRIVATE: [&str; 1] = ["lock_timeout"];

pub fn write(p: &Prefs, created_at: &str) -> String {
    let mut v = serde_json::to_value(p).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        for k in PRIVATE {
            o.remove(k);
        }
    }
    serde_json::to_string_pretty(&json!({"format": FORMAT, "version": VERSION, "appVersion": env!("CARGO_PKG_VERSION"), "createdAt": created_at, "settings": v})).unwrap_or_default()
}

#[derive(Debug, PartialEq)]
pub enum ReadError {
    NotValid,
    TooNew,
}

/// `current` with the file's settings (unknown keys and values of another kind are left out).
pub fn read(text: &str, current: &Prefs) -> Result<Prefs, ReadError> {
    let root: Value = serde_json::from_str(text).map_err(|_| ReadError::NotValid)?;
    if root.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(ReadError::NotValid);
    }
    match root.get("version").and_then(Value::as_i64) {
        Some(v) if v > VERSION => return Err(ReadError::TooNew),
        Some(v) if v >= 1 => {}
        _ => return Err(ReadError::NotValid),
    }
    let Some(settings) = root.get("settings").and_then(Value::as_object) else { return Err(ReadError::NotValid) };
    let mut merged = serde_json::to_value(current).map_err(|_| ReadError::NotValid)?;
    for (k, v) in settings {
        if PRIVATE.contains(&k.as_str()) {
            continue;
        }
        if let Some(cur) = merged.get(k) {
            if std::mem::discriminant(cur) == std::mem::discriminant(v) {
                merged[k] = v.clone();
            }
        }
    }
    let mut p: Prefs = serde_json::from_value(merged).map_err(|_| ReadError::NotValid)?;
    if !["system", "light", "dark", "black"].contains(&p.theme.as_str()) {
        p.theme = current.theme.clone();
    }
    if !["phone", "tablet", "laptop", "desktop", "tv"].contains(&p.device_type.as_str()) {
        p.device_type = current.device_type.clone();
    }
    p.touchpad_speed = p.touchpad_speed.clamp(0.25, 4.0);
    p.lock_timeout = current.lock_timeout.clone();
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_without_lock() {
        let p = Prefs { name: "Test phone".into(), lock_timeout: "MINUTE_1".into(), clipboard_send: false, ..Default::default() };
        let text = write(&p, "2026-01-01T00:00:00Z");
        assert!(!text.contains("lock_timeout"));
        let cur = Prefs { lock_timeout: "HOUR_1".into(), ..Default::default() };
        let after = read(&text, &cur).unwrap();
        assert_eq!(after.name, "Test phone");
        assert!(!after.clipboard_send);
        assert_eq!(after.lock_timeout, "HOUR_1");
        assert_eq!(read("{}", &cur).unwrap_err(), ReadError::NotValid);
        assert_eq!(read(r#"{"format":"linkctrl-settings","version":9,"settings":{}}"#, &cur).unwrap_err(), ReadError::TooNew);
    }
}
