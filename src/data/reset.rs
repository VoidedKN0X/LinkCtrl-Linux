// SPDX-License-Identifier: GPL-3.0-only
//! "Forgot PIN?": the paired devices go first, the app lock last.
//!
//! That a reset has started is written down before anything else, in a file that survives the app
//! being killed. The lock only comes off when the rest is done, and a reset that was cut off is
//! finished at the next start, before a window shows (main.rs).

use std::path::PathBuf;

use crate::data::{guard, lock, prefs};

fn marker() -> PathBuf {
    prefs::dir().join("reset-started")
}

/// Makes a file made or removed next to the marker survive a power cut.
fn sync_dir() {
    if let Some(d) = marker().parent().and_then(|d| std::fs::File::open(d).ok()) {
        let _ = d.sync_all();
    }
}

/// A reset was started and not finished.
pub fn pending() -> bool {
    marker().exists()
}

/// Writes down that a reset has started. False: it can't be, so nothing may be deleted yet.
pub fn begin() -> bool {
    let ok = guard::write_private(&marker(), b"1").is_ok();
    sync_dir();
    if ok {
        test_kill("started");
    }
    ok
}

/// The right PIN was given after all (a reset that couldn't delete everything): what is left stays.
pub fn cancel() {
    if pending() {
        let _ = std::fs::remove_file(marker());
        sync_dir();
    }
}

/// Test builds: CTRL_TEST_RESET_KILL=<step> ends the app on the spot at that step.
fn test_kill(step: &str) {
    if hook!("CTRL_TEST_RESET_KILL").as_deref() == Ok(step) {
        std::process::abort();
    }
}

/// Does the whole reset. False: something couldn't be deleted (or the start couldn't be written
/// down); the lock is still on.
pub fn run() -> bool {
    if !begin() {
        return false;
    }
    if !erase() {
        return false;
    }
    test_kill("erased");
    if !lock::disable() {
        return false;
    }
    test_kill("unlocked");
    crate::intact::forget(&prefs::dir());
    cancel();
    true
}

/// Every paired device; a connected one is told, when LinkCtrl's network part runs.
fn erase() -> bool {
    use crate::data::devices;
    // Here first; a device is only told when it's gone from this phone.
    let all = devices::list();
    if !devices::forget_file() {
        return false;
    }
    if let Some(e) = crate::net::engine() {
        all.iter().for_each(|d| e.unpair(&d.id));
    }
    true
}
