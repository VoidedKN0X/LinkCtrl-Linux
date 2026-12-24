pub mod away;
pub mod backup;
pub mod devices;
pub mod identity;
pub mod integration;
pub mod guard;
pub mod keys;
pub mod lock;
pub mod prefs;
pub mod reset;

/// Writes `bytes` to `path` readable by you only (0600): settings, keys, history and caches stay private.
pub fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    // An older file keeps its mode on open: make it private too.
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(bytes)
}
