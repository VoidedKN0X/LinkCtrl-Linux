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

/// The saved identity, or a new one. `false` when the keyring couldn't be used: then the identity
/// only lasts until LinkCtrl quits (paired devices would have to pair again).
pub fn load_or_create() -> (Identity, bool) {
    let test_plain = crate::test_mode() && hook_os!("LINKCTRL_TEST_PLAIN_KEY").is_some();
    if let Some(s) = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<Stored>(&b).ok()) {
        if let Some(cert) = keys::unb64(&s.cert) {
            if test_plain && !s.key_plain.is_empty() {
                if let Some(k) = keys::unb64(&s.key_plain) {
                    return (Identity { device_id: s.device_id, cert_der: cert, key_der: k }, true);
                }
            }
            if let Some(key) = keys::get(keys::DATA, false) {
                if let Some(k) = keys::unb64(&s.key_sealed).and_then(|d| keys::open(&key, &d)) {
                    return (Identity { device_id: s.device_id, cert_der: cert, key_der: k }, true);
                }
            }
        }
    }
    let id = Identity::generate().expect("certificate");
    let s = if test_plain {
        Stored { device_id: id.device_id.clone(), cert: keys::b64(&id.cert_der), key_plain: keys::b64(&id.key_der), ..Default::default() }
    } else {
        let Some(key) = keys::get(keys::DATA, true) else { return (id, false) };
        Stored { device_id: id.device_id.clone(), cert: keys::b64(&id.cert_der), key_sealed: keys::b64(&keys::seal(&key, &id.key_der)), ..Default::default() }
    };
    let p = path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let ok = serde_json::to_vec_pretty(&s).ok().map(|j| crate::data::write_private(&p, &j).is_ok()).unwrap_or(false);
    (id, ok)
}
