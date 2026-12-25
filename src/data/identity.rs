// SPDX-License-Identifier: GPL-3.0-only
//! This phone's KDE Connect identity: its device ID and certificate, kept in
//! ~/.config/linkctrl/identity.json; the private key next to it, encrypted with the data key from
//! the keyring, so a copy of the files alone can't pose as this phone. Paired devices pin the
//! certificate, so it must stay the same: a new one means pairing again everywhere.

use serde::{Deserialize, Serialize};

use crate::data::keys;
use crate::net::tls::Identity;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Stored {
    device_id: String,
    cert: String,
    key_sealed: String,
    /// Test instances without a keyring (a private D-Bus in a network namespace): the key in plain.
    key_plain: String,
}

fn path() -> std::path::PathBuf {
    crate::data::prefs::dir().join("identity.json")
}

/// What the start found.
pub enum Loaded {
    /// The saved identity, or a new one. `false`: a new one that couldn't be saved, so it only lasts
    /// until LinkCtrl quits.
    Ready(Identity, bool),
    /// There is a saved one, but the keyring didn't answer: asked again, and never replaced.
    Silent,
    /// There is a saved one, but it can't be used: the file is damaged or can't be read, or its key
    /// is gone from the keyring. Never replaced by itself: see [broken] and [choose].
    Broken,
}

/// What to do about a saved identity that can't be used.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    TryAgain,
    /// A new identity. The old file is kept next to it.
    New,
}

/// Is the identity [Loaded::Broken], and what was chosen about it?
static BROKEN: std::sync::Mutex<(bool, Option<Choice>)> = std::sync::Mutex::new((false, None));
static CHOSEN: std::sync::Condvar = std::sync::Condvar::new();

/// The saved identity can't be used, and nothing goes on the network until something is chosen.
pub fn broken() -> bool {
    BROKEN.lock().unwrap_or_else(|e| e.into_inner()).0
}

pub fn choose(c: Choice) {
    BROKEN.lock().unwrap_or_else(|e| e.into_inner()).1 = Some(c);
    CHOSEN.notify_all();
}

/// Waits for the user; `tell` shows the question.
fn ask(tell: impl FnOnce()) -> Choice {
    *BROKEN.lock().unwrap_or_else(|e| e.into_inner()) = (true, None);
    tell();
    let mut b = BROKEN.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if let Some(c) = b.1.take() {
            return c;
        }
        b = CHOSEN.wait(b).unwrap_or_else(|e| e.into_inner());
    }
}

/// Loads the identity, off the main thread. When the keyring takes longer than two seconds this
/// returns None and `later` gets it on the main thread as soon as the keyring does answer (asked
/// again after 5 seconds, then ever less often, up to once a minute). The same when the identity
/// can't be used: `changed` tells the screens (on the main thread) that [broken] changed.
pub fn start(later: impl FnOnce(Identity, bool) + Send + 'static, changed: fn()) -> Option<(Identity, bool)> {
    use std::sync::{Arc, Condvar, Mutex};
    /// What came, and whether the start still waits for it.
    struct Hand(Option<(Identity, bool)>, bool);
    let hand = Arc::new((Mutex::new(Hand(None, true)), Condvar::new()));
    let h = hand.clone();
    std::thread::spawn(move || {
        let mut wait = 5;
        let mut new = false;
        let got = loop {
            match load(new) {
                Loaded::Ready(id, saved) => break (id, saved),
                Loaded::Broken => {
                    new = ask(|| {
                        // The start doesn't wait for this.
                        h.0.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
                        h.1.notify_all();
                        gtk::glib::MainContext::default().invoke(changed);
                    }) == Choice::New;
                }
                Loaded::Silent => {
                    std::thread::sleep(std::time::Duration::from_secs(wait));
                    wait = (wait * 2).min(60);
                }
            }
        };
        BROKEN.lock().unwrap_or_else(|e| e.into_inner()).0 = false;
        let mut s = h.0.lock().unwrap_or_else(|e| e.into_inner());
        if s.1 {
            s.0 = Some(got);
            h.1.notify_all();
        } else {
            gtk::glib::MainContext::default().invoke(move || later(got.0, got.1));
        }
    });
    let s = hand.0.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _) = hand.1.wait_timeout_while(s, std::time::Duration::from_secs(2), |s| s.1 && s.0.is_none()).unwrap_or_else(|e| e.into_inner());
    s.1 = false;
    s.0.take()
}

/// The saved identity, or a first one. `new`: a new one in place of one that can't be used.
pub fn load(new: bool) -> Loaded {
    from_file(&path(), new, |create| keys::get(keys::DATA, create))
}

/// Puts the file next to itself under a name nothing has yet.
fn set_aside(path: &std::path::Path) -> bool {
    let mut to = path.with_extension("json.unreadable");
    let mut now = gtk::glib::real_time() / 1000;
    while std::fs::symlink_metadata(&to).is_ok() {
        to = path.with_extension(format!("json.unreadable.{now}"));
        now += 1;
    }
    std::fs::rename(path, to).is_ok()
}

/// `new`: chosen by the user, a new identity instead of one that can't be used.
fn from_file(path: &std::path::Path, new: bool, key: impl Fn(bool) -> Result<Option<[u8; 32]>, ()>) -> Loaded {
    let test_plain = crate::test_mode() && hook_os!("LINKCTRL_TEST_PLAIN_KEY").is_some();
    // Only a file that isn't there means that there is no identity yet.
    let saved = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        r => Some(r.ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok()).unwrap_or_default()),
    };
    if let Some(s) = saved {
        if let Some(cert) = keys::unb64(&s.cert).filter(|c| !c.is_empty() && !s.device_id.is_empty()) {
            if test_plain && !s.key_plain.is_empty() {
                if let Some(k) = keys::unb64(&s.key_plain) {
                    return Loaded::Ready(Identity { device_id: s.device_id, cert_der: cert, key_der: k }, true);
                }
            }
            let Ok(found) = key(false) else { return Loaded::Silent };
            if let Some(k) = found.and_then(|key| keys::unb64(&s.key_sealed).and_then(|d| keys::open(&key, &d))) {
                return Loaded::Ready(Identity { device_id: s.device_id, cert_der: cert, key_der: k }, true);
            }
        }
        if !new || !set_aside(path) {
            return Loaded::Broken;
        }
    }
    let id = Identity::generate().expect("certificate");
    let s = if test_plain {
        Stored { device_id: id.device_id.clone(), cert: keys::b64(&id.cert_der), key_plain: keys::b64(&id.key_der), ..Default::default() }
    } else {
        let Ok(Some(key)) = key(true) else { return Loaded::Ready(id, false) };
        Stored { device_id: id.device_id.clone(), cert: keys::b64(&id.cert_der), key_sealed: keys::b64(&keys::seal(&key, &id.key_der)), ..Default::default() }
    };
    let ok = serde_json::to_vec_pretty(&s).ok().map(|j| crate::intact::write(path, &j).is_ok()).unwrap_or(false);
    Loaded::Ready(id, ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_keyring_keeps_the_identity() {
        let p = std::env::temp_dir().join(format!("linkctrl-identity-{}", std::process::id())).join("identity.json");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
        let Loaded::Ready(first, true) = from_file(&p, false, |_| Ok(Some([5; 32]))) else { panic!() };
        let disk = std::fs::read(&p).unwrap();
        assert!(matches!(from_file(&p, false, |_| Err(())), Loaded::Silent));
        // Silent for the read, back for whatever would come next.
        assert!(matches!(from_file(&p, false, |create| if create { Ok(Some([6; 32])) } else { Err(()) }), Loaded::Silent));
        assert_eq!(std::fs::read(&p).unwrap(), disk);
        let Loaded::Ready(again, true) = from_file(&p, false, |_| Ok(Some([5; 32]))) else { panic!() };
        assert_eq!(again.key_der, first.key_der);
        // The key is gone, or the file is cut off, empty or can't be read: it stays, nothing new is made.
        assert!(matches!(from_file(&p, false, |_| Ok(Some([7; 32]))), Loaded::Broken));
        assert!(matches!(from_file(&p, false, |_| Ok(None)), Loaded::Broken));
        for text in [&disk[..disk.len() / 2], b"", b"{}"] {
            std::fs::write(&p, text).unwrap();
            assert!(matches!(from_file(&p, false, |_| Ok(Some([5; 32]))), Loaded::Broken));
            assert_eq!(std::fs::read(&p).unwrap(), text);
        }
        let folder = p.with_file_name("folder.json");
        std::fs::create_dir(&folder).unwrap();
        assert!(matches!(from_file(&folder, false, |_| Ok(Some([5; 32]))), Loaded::Broken));
        // Whole again: the same identity.
        std::fs::write(&p, &disk).unwrap();
        let Loaded::Ready(back, true) = from_file(&p, false, |_| Ok(Some([5; 32]))) else { panic!() };
        assert_eq!(back.key_der, first.key_der);
        // A new one only when it's chosen. Every old one is kept.
        let Loaded::Ready(new, true) = from_file(&p, true, |_| Ok(Some([7; 32]))) else { panic!() };
        assert_ne!(new.key_der, first.key_der);
        assert_eq!(std::fs::read(p.with_extension("json.unreadable")).unwrap(), disk);
        assert!(matches!(from_file(&p, true, |_| Ok(Some([8; 32]))), Loaded::Ready(_, true)));
        assert_eq!(std::fs::read(p.with_extension("json.unreadable")).unwrap(), disk);
        let kept = std::fs::read_dir(p.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".unreadable")).count();
        assert_eq!(kept, 2);
        // One that can be used isn't replaced, even then.
        let Loaded::Ready(a, true) = from_file(&p, true, |_| Ok(Some([8; 32]))) else { panic!() };
        let Loaded::Ready(b, true) = from_file(&p, false, |_| Ok(Some([8; 32]))) else { panic!() };
        assert_eq!(a.key_der, b.key_der);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
