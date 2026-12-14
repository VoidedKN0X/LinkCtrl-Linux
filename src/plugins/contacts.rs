// SPDX-License-Identifier: GPL-3.0-only
//! Contacts for paired computers (names for messages and calls), read from the phone's address
//! book: GNOME Contacts keeps it in evolution-data-server's local database, which LinkCtrl only
//! reads. Also names incoming calls.

use std::path::PathBuf;

use gtk::glib;
use serde_json::{Value, json};

use crate::net::Packet;
use crate::ui::window::Window;

/// The address book. Test instances read only the one LINKCTRL_TEST_CONTACTS_DB names.
fn db_path() -> Option<PathBuf> {
    if crate::test_mode() {
        return std::env::var_os("LINKCTRL_TEST_CONTACTS_DB").map(PathBuf::from);
    }
    let p = glib::user_data_dir().join("evolution/addressbook/system/contacts.db");
    p.exists().then_some(p)
}

#[derive(Clone, Debug)]
pub struct Contact {
    pub uid: String,
    pub vcard: String,
    pub rev: i64,
}

fn read_all() -> Vec<Contact> {
    let Some(path) = db_path() else { return vec![] };
    let Ok(db) = rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX) else { return vec![] };
    let folder: String = db.query_row("SELECT folder_id FROM folders LIMIT 1", [], |r| r.get(0)).unwrap_or_else(|_| "folder_id".into());
    let sql = format!("SELECT uid, vcard FROM \"{}\"", folder.replace('"', ""));
    let rows: Vec<(String, Option<String>)> = db.prepare(&sql).and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default();
    rows.into_iter()
        .filter_map(|(uid, vcard)| {
            let vcard = vcard?;
            let rev = field(&vcard, "REV").map(|r| rev_ms(&r)).unwrap_or(0);
            Some(Contact { uid, vcard, rev })
        })
        .collect()
}

/// A vCard property's value (the first), ignoring parameters (TEL;TYPE=cell:…).
fn field(vcard: &str, name: &str) -> Option<String> {
    vcard.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.split(';').next()?.eq_ignore_ascii_case(name)).then(|| v.trim().to_string())
    })
}

fn fields(vcard: &str, name: &str) -> Vec<String> {
    vcard.lines().filter_map(|l| {
        let (k, v) = l.split_once(':')?;
        (k.split(';').next()?.eq_ignore_ascii_case(name)).then(|| v.trim().to_string())
    }).collect()
}

/// REV:2024-01-02T03:04:05Z (or a number) as milliseconds.
fn rev_ms(r: &str) -> i64 {
    if let Ok(n) = r.parse::<i64>() {
        return n;
    }
    let iso = if r.len() == 16 && !r.contains('-') {
        // 20240102T030405Z
        format!("{}-{}-{}T{}:{}:{}Z", &r[0..4], &r[4..6], &r[6..8], &r[9..11], &r[11..13], &r[13..15])
    } else {
        r.to_string()
    };
    glib::DateTime::from_iso8601(&iso, Some(&glib::TimeZone::utc())).map(|d| d.to_unix() * 1000).unwrap_or(0)
}

fn digits(n: &str) -> String {
    n.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// The contact name for a phone number (matched on its last 9 digits).
pub fn name_for(number: &str) -> Option<String> {
    let want = digits(number);
    if want.len() < 4 {
        return None;
    }
    let tail = &want[want.len().saturating_sub(9)..];
    read_all().into_iter().find_map(|c| {
        fields(&c.vcard, "TEL").iter().any(|t| digits(t).ends_with(tail)).then(|| field(&c.vcard, "FN")).flatten()
    })
}

pub fn request(win: &Window, id: &str, p: &Packet) {
    let (w, id, p) = (win.clone(), id.to_string(), p.clone());
    crate::rt::spawn_local(async move {
        let all = crate::rt::run(async move { tokio::task::spawn_blocking(read_all).await.unwrap_or_default() }).await;
        let mut body = serde_json::Map::new();
        if p.kind == "kdeconnect.contacts.request_all_uids_timestamps" {
            for c in &all {
                body.insert(c.uid.clone(), json!(c.rev));
            }
            body.insert("uids".into(), json!(all.iter().map(|c| c.uid.clone()).collect::<Vec<_>>()));
            w.send(&id, Packet::new("kdeconnect.contacts.response_uids_timestamps", Value::Object(body)));
        } else {
            let want = p.strings("uids");
            let mut sent = vec![];
            for c in all.iter().filter(|c| want.contains(&c.uid)) {
                // As Android: the computer's ID line and the timestamp, before END:VCARD.
                let base = c.vcard.trim_end().trim_end_matches("END:VCARD").trim_end().lines().filter(|l| !l.starts_with("REV:")).collect::<Vec<_>>().join("\n");
                let card = format!("{base}\nX-KDECONNECT-ID-DEV-{id}:{}\nREV:{}\nEND:VCARD", c.uid, c.rev);
                body.insert(c.uid.clone(), json!(card));
                sent.push(c.uid.clone());
            }
            body.insert("uids".into(), json!(sent));
            w.send(&id, Packet::new("kdeconnect.contacts.response_vcards", Value::Object(body)));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vcard_fields() {
        let v = "BEGIN:VCARD\nVERSION:3.0\nFN:Alex Example\nTEL;TYPE=cell:+1 555 0100\nREV:2024-01-02T03:04:05Z\nEND:VCARD";
        assert_eq!(field(v, "FN").as_deref(), Some("Alex Example"));
        assert_eq!(fields(v, "TEL"), vec!["+1 555 0100".to_string()]);
        assert_eq!(rev_ms("2024-01-02T03:04:05Z"), 1704164645000);
        assert_eq!(rev_ms("20240102T030405Z"), 1704164645000);
    }
}
