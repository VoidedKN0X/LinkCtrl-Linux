// SPDX-License-Identifier: GPL-3.0-only
//! Text messages for paired computers (KDE Connect SMS): Phosh's messages live in Chatty's
//! history database, which LinkCtrl reads (never writes) for the conversation list and each
//! conversation; new messages are pushed as they arrive. Sending goes through ModemManager.
//! Without Chatty, messages arriving at the modem are passed on as they come.
//! MMS attachments aren't offered: Chatty keeps them in its own folders, and mmsd sends them.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;

use gtk::prelude::*;
use gtk::{gio, glib};
use serde_json::{Value, json};

use crate::net::Packet;
use crate::ui::window::Window;

const MM_NUMBER: &str = "invalid-0000000000000000";

thread_local! {
    /// Devices that asked for messages (only they get new ones pushed, as on Android).
    static LISTENERS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static LAST_ID: Cell<i64> = const { Cell::new(-1) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static MONITORS: RefCell<Vec<gio::FileMonitor>> = const { RefCell::new(Vec::new()) };
}

/// Chatty's database. Test instances read only the one LINKCTRL_TEST_CHATTY_DB names.
pub fn db_path() -> Option<PathBuf> {
    if crate::test_mode() {
        return std::env::var_os("LINKCTRL_TEST_CHATTY_DB").map(PathBuf::from);
    }
    let p = glib::home_dir().join(".purple/chatty/db/chatty-history.db");
    p.exists().then_some(p)
}

#[derive(Clone, Debug)]
struct Msg {
    id: i64,
    thread: i64,
    body: String,
    incoming: bool,
    time_ms: i64,
    read: bool,
    addresses: Vec<String>,
}

impl Msg {
    fn json(&self) -> Value {
        let multi = self.addresses.len() > 1;
        json!({
            "event": 1 | if multi { 2 } else { 0 },
            "body": self.body,
            "addresses": self.addresses.iter().map(|a| json!({"address": a})).collect::<Vec<_>>(),
            "date": self.time_ms,
            "type": if self.incoming { 1 } else { 2 },
            "read": if self.read { 1 } else { 0 },
            "thread_id": self.thread,
            "_id": self.id,
            "sub_id": 0,
        })
    }
}

fn open(path: &PathBuf) -> rusqlite::Result<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)
}

fn addresses(db: &rusqlite::Connection, thread: i64) -> Vec<String> {
    let mut v: Vec<String> = db
        .prepare_cached("SELECT u.username FROM thread_members tm JOIN users u ON u.id = tm.user_id WHERE tm.thread_id = ?1 AND u.username != ?2")
        .and_then(|mut s| s.query_map(rusqlite::params![thread, MM_NUMBER], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default();
    if v.is_empty() {
        if let Ok(name) = db.query_row("SELECT name FROM threads WHERE id = ?1", [thread], |r| r.get::<_, String>(0)) {
            v.push(name);
        }
    }
    v
}

/// Messages from SMS/MMS threads (Chatty's protocol 1 and 2), with `cond` on m (messages) and t (threads).
fn query(db: &rusqlite::Connection, cond: &str, params: &[&dyn rusqlite::ToSql]) -> Vec<Msg> {
    let sql = format!(
        "SELECT m.id, m.thread_id, m.body, m.direction, m.time, COALESCE(t.last_read_id, 0) FROM messages m JOIN threads t ON t.id = m.thread_id JOIN accounts a ON a.id = t.account_id \
         WHERE a.protocol IN (1, 2) AND m.direction != 0 AND {cond}"
    );
    let rows: Vec<(i64, i64, String, i64, i64, i64)> = db
        .prepare(&sql)
        .and_then(|mut s| s.query_map(params, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect())
        .unwrap_or_default();
    rows.into_iter()
        .map(|(id, thread, body, dir, time, last_read)| Msg { id, thread, body, incoming: dir == 1, time_ms: time * 1000, read: dir != 1 || id <= last_read, addresses: addresses(db, thread) })
        .collect()
}

fn conversations(path: PathBuf) -> Vec<Msg> {
    let Ok(db) = open(&path) else { return vec![] };
    query(&db, "m.id = (SELECT m2.id FROM messages m2 WHERE m2.thread_id = m.thread_id AND m2.direction != 0 ORDER BY m2.time DESC, m2.id DESC LIMIT 1) ORDER BY m.time DESC", &[])
}

fn conversation(path: PathBuf, thread: i64, before_ms: i64, count: i64) -> Vec<Msg> {
    let Ok(db) = open(&path) else { return vec![] };
    let mut v = query(&db, "m.thread_id = ?1 AND (?2 < 0 OR m.time * 1000 < ?2) ORDER BY m.time DESC, m.id DESC LIMIT ?3", &[&thread, &before_ms, &(if count > 0 { count } else { -1 })]);
    v.reverse();
    v
}

fn newer_than(path: PathBuf, id: i64) -> (Vec<Msg>, i64) {
    let Ok(db) = open(&path) else { return (vec![], id) };
    let max: i64 = db.query_row("SELECT COALESCE(MAX(id), 0) FROM messages", [], |r| r.get(0)).unwrap_or(id);
    if id < 0 {
        return (vec![], max);
    }
    (query(&db, "m.id > ?1 ORDER BY m.id", &[&id]), max)
}

fn messages_packet(list: &[Msg]) -> Packet {
    Packet::new("kdeconnect.sms.messages", json!({"version": 2, "messages": list.iter().map(Msg::json).collect::<Vec<_>>()}))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    crate::rt::run(async move { tokio::task::spawn_blocking(f).await.expect("sms query") }).await
}

pub fn request(win: &Window, id: &str, p: &Packet) {
    let (w, id, p) = (win.clone(), id.to_string(), p.clone());
    crate::rt::spawn_local(async move {
        match p.kind.as_str() {
            "kdeconnect.sms.request_conversations" => {
                LISTENERS.with(|l| l.borrow_mut().insert(id.clone()));
                let Some(path) = db_path() else { return };
                let list = blocking(move || conversations(path)).await;
                // One packet per conversation, as Android sends them.
                for m in list {
                    w.send(&id, messages_packet(&[m]));
                }
            }
            "kdeconnect.sms.request_conversation" => {
                LISTENERS.with(|l| l.borrow_mut().insert(id.clone()));
                let Some(path) = db_path() else { return };
                let thread = p.int("threadID").unwrap_or(-1);
                let start = p.int("rangeStartTimestamp").unwrap_or(-1);
                let count = p.int("numberToRequest").unwrap_or(-1);
                let list = blocking(move || conversation(path, thread, start, count)).await;
                w.send(&id, messages_packet(&list));
            }
            "kdeconnect.sms.request" => {
                let text = p.string("messageBody");
                let mut to: Vec<String> = p.body.get("addresses").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.get("address").and_then(Value::as_str).map(String::from)).collect()).unwrap_or_default();
                if to.is_empty() {
                    if let Some(n) = p.str("phoneNumber") {
                        to.push(n.to_string());
                    }
                }
                if to.is_empty() || text.trim().is_empty() {
                    return;
                }
                let n = to.len();
                if !super::telephony::send_sms(to, text).await {
                    let name = w.device(&id).map(|d| d.name).unwrap_or_default();
                    let note = gio::Notification::new(&crate::i18n::f("Couldn't send the message {name} asked for", &[("name", &name)]));
                    note.set_body(Some(&crate::i18n::p("Sending to {n} recipient failed.", "Sending to {n} recipients failed.", n as i64, &[])));
                    w.app().send_notification(Some(&format!("sms-failed-{id}")), &note);
                }
            }
            _ => {}
        }
    });
}

/// Pushes messages Chatty stored since we last looked to the devices that asked for messages.
fn check_new() {
    if PENDING.with(|p| p.replace(true)) {
        return;
    }
    glib::timeout_add_local_once(std::time::Duration::from_millis(800), || {
        PENDING.with(|p| p.set(false));
        let Some(path) = db_path() else { return };
        let last = LAST_ID.with(|l| l.get());
        crate::rt::spawn_local(async move {
            let (list, max) = blocking(move || newer_than(path, last)).await;
            LAST_ID.with(|l| l.set(max.max(last)));
            if list.is_empty() || !crate::data::prefs::load().sms {
                return;
            }
            let Some(w) = Window::current() else { return };
            let ids: Vec<String> = LISTENERS.with(|l| l.borrow().iter().cloned().collect());
            for id in ids {
                if w.device(&id).is_some_and(|d| d.can("kdeconnect.sms.messages")) {
                    w.send(&id, messages_packet(&list));
                }
            }
        });
    });
}

/// A message arrived at the modem. With Chatty, its database brings it; without, pass it on as is.
pub fn from_modem(number: &str, text: &str) {
    if db_path().is_some() || text.is_empty() {
        if db_path().is_some() {
            check_new();
        }
        return;
    }
    let thread = number.bytes().fold(7i64, |h, b| (h.wrapping_mul(31) + b as i64) & 0x7fff_ffff);
    let m = Msg { id: glib::real_time(), thread, body: text.to_string(), incoming: true, time_ms: glib::real_time() / 1000, read: false, addresses: vec![number.to_string()] };
    let Some(w) = Window::current() else { return };
    if crate::data::prefs::load().sms {
        w.send_all(messages_packet(&[m]));
    }
}

pub fn start(_win: &Window) {
    let Some(path) = db_path() else { return };
    let p2 = path.clone();
    crate::rt::spawn_local(async move {
        let (_, max) = blocking(move || newer_than(p2, -1)).await;
        LAST_ID.with(|l| l.set(max));
    });
    // Chatty writes through its write-ahead log; watch both files.
    let mut wal = path.clone().into_os_string();
    wal.push("-wal");
    for f in [path, PathBuf::from(wal)] {
        if let Ok(m) = gio::File::for_path(&f).monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            m.set_rate_limit(1000);
            m.connect_changed(|_, _, _, ev| {
                if matches!(ev, gio::FileMonitorEvent::Changed | gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created) {
                    check_new();
                }
            });
            MONITORS.with(|ms| ms.borrow_mut().push(m));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(p: &std::path::Path) {
        let db = rusqlite::Connection::open(p).unwrap();
        db.execute_batch(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, username TEXT, alias TEXT, avatar_id INTEGER, type INTEGER);
             CREATE TABLE accounts (id INTEGER PRIMARY KEY, user_id INTEGER, password TEXT, enabled INTEGER, protocol INTEGER);
             CREATE TABLE threads (id INTEGER PRIMARY KEY, name TEXT, alias TEXT, avatar_id INTEGER, account_id INTEGER, type INTEGER, encrypted INTEGER, last_read_id INTEGER, visibility INT);
             CREATE TABLE thread_members (id INTEGER PRIMARY KEY, thread_id INTEGER, user_id INTEGER);
             CREATE TABLE messages (id INTEGER PRIMARY KEY, uid TEXT, thread_id INTEGER, sender_id INTEGER, user_alias TEXT, body TEXT, body_type INTEGER, direction INTEGER, time INTEGER, status INTEGER, encrypted INTEGER, preview_id INTEGER);
             INSERT INTO users VALUES (1,'invalid-0000000000000000',NULL,NULL,1),(2,'+15550100',NULL,NULL,1),(3,'+15550101',NULL,NULL,1);
             INSERT INTO accounts VALUES (1,1,NULL,1,1);
             INSERT INTO threads VALUES (1,'+15550100',NULL,NULL,1,0,0,2,0),(2,'+15550101',NULL,NULL,1,0,0,0,0);
             INSERT INTO thread_members VALUES (1,1,2),(2,2,3);
             INSERT INTO messages VALUES (1,'a',1,2,NULL,'Hi there',0,1,1700000000,0,0,NULL),(2,'b',1,NULL,NULL,'Hello',0,-1,1700000060,0,0,NULL),(3,'c',2,3,NULL,'Lunch?',0,1,1700000100,0,0,NULL);",
        )
        .unwrap();
    }

    #[test]
    fn reads_chatty() {
        let dir = std::env::temp_dir().join(format!("linkctrl-sms-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("chatty-history.db");
        let _ = std::fs::remove_file(&p);
        fixture(&p);
        let c = conversations(p.clone());
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].body, "Lunch?");
        assert!(!c[0].read);
        assert_eq!(c[1].body, "Hello");
        assert!(!c[1].incoming);
        assert_eq!(c[1].addresses, vec!["+15550100".to_string()]);
        let t = conversation(p.clone(), 1, -1, -1);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].body, "Hi there");
        assert!(t[0].read);
        let (n, max) = newer_than(p.clone(), 1);
        assert_eq!(max, 3);
        assert_eq!(n.len(), 2);
        let j = t[0].json();
        assert_eq!(j["type"], 1);
        assert_eq!(j["date"], 1700000000000i64);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
