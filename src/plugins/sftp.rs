// SPDX-License-Identifier: GPL-3.0-only
//! Browsing the phone's files from the computer (KDE Connect's "Browse this device"). KDE Connect
//! mounts the phone with sshfs and logs in with its own key. Android runs an SSH server inside the
//! app for that; postmarketOS already runs OpenSSH (with the built-in SFTP server), so LinkCtrl
//! lets the paired computer's key in there, limited to SFTP (`restrict,command="internal-sftp"` in
//! ~/.ssh/authorized_keys, marked as LinkCtrl's), and tells the computer where to connect.
//! Off by default; turning it off or unpairing takes the key out again.

use std::path::PathBuf;

use gtk::glib;
use serde_json::json;

use crate::i18n::t;
use crate::net::Packet;
use crate::ui::window::Window;

/// ~/.ssh/authorized_keys. Test instances use only LINKCTRL_TEST_AUTHORIZED_KEYS.
fn authorized_keys() -> Option<PathBuf> {
    if crate::test_mode() {
        return hook_os!("LINKCTRL_TEST_AUTHORIZED_KEYS").map(PathBuf::from);
    }
    Some(glib::home_dir().join(".ssh/authorized_keys"))
}

fn marker(id: &str) -> String {
    format!("linkctrl:{id}")
}

/// The phone's SSH server can serve SFTP (OpenSSH with internal-sftp or sftp-server).
pub fn server_ready() -> bool {
    if crate::test_mode() {
        return true;
    }
    let conf = std::fs::read_to_string("/etc/ssh/sshd_config").unwrap_or_default();
    conf.lines().any(|l| l.trim_start().starts_with("Subsystem") && l.contains("sftp")) && (conf.contains("internal-sftp") || ["/usr/lib/ssh/sftp-server", "/usr/libexec/sftp-server"].iter().any(|p| std::path::Path::new(p).exists()))
}

fn write_lines(path: &std::path::Path, lines: &[Vec<u8>]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    if let Some(d) = path.parent() {
        if !d.exists() {
            std::fs::create_dir_all(d)?;
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let tmp = path.with_extension("linkctrl-tmp");
    let text: Vec<u8> = lines.iter().flat_map(|l| l.iter().copied().chain([b'\n'])).collect();
    let mut f = std::fs::File::create(&tmp)?;
    f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    f.write_all(&text)?;
    // On the disk before it takes the old one's place: a power cut can't leave an empty list.
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// The lines of `path` that aren't `gone`, and whether one was. As bytes: a comment in it needn't be UTF-8. An error when it
/// is there but can't be read: the keys in it aren't ours to lose.
fn without(path: &std::path::Path, gone: impl Fn(&[u8]) -> bool) -> std::io::Result<(Vec<Vec<u8>>, bool)> {
    let text = match std::fs::read(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    let text = text.strip_suffix(b"\n").unwrap_or(&text);
    let all = if text.is_empty() { vec![] } else { text.split(|c| *c == b'\n').collect::<Vec<_>>() };
    let kept: Vec<Vec<u8>> = all.iter().filter(|l| !gone(l)).map(|l| l.to_vec()).collect();
    let some = kept.len() < all.len();
    Ok((kept, some))
}

/// Lets the device's key in (replacing an older line for it).
fn allow(id: &str, cert: &[u8]) -> std::io::Result<()> {
    let Some(path) = authorized_keys() else { return Err(std::io::Error::other("no authorized_keys")) };
    let Some(key) = crate::net::tls::openssh_key(cert) else { return Err(std::io::Error::other("unknown key type")) };
    let m = marker(id);
    let (mut lines, _) = without(&path, |l| l.ends_with(m.as_bytes()))?;
    lines.push(format!("restrict,command=\"internal-sftp\" {key} {m}").into_bytes());
    write_lines(&path, &lines)
}

/// Takes the device's key out (all devices' when `id` is None). False: it is still in.
#[must_use]
fn taken_out(path: &std::path::Path, id: Option<&str>) -> bool {
    let gone = |l: &[u8]| match id {
        Some(id) => l.ends_with(marker(id).as_bytes()),
        None => l.split(|c| c.is_ascii_whitespace()).rfind(|w| !w.is_empty()).is_some_and(|w| w.starts_with(b"linkctrl:")),
    };
    match without(path, gone) {
        Ok((_, false)) => true,
        Ok((lines, true)) => write_lines(path, &lines).is_ok(),
        Err(_) => false,
    }
}

/// A computer may no longer browse (none may when `id` is None): its key goes, or the person is told that it couldn't.
pub fn revoke(win: &Window, id: Option<&str>) {
    if !authorized_keys().is_none_or(|p| taken_out(&p, id)) {
        win.toast(t("A computer may still open this phone's files: its key couldn't be taken out of ~/.ssh/authorized_keys. Remove the line with \"linkctrl:\" in it."));
    }
}

/// The phone's address as the device reaches it.
fn local_ip_towards(peer: std::net::IpAddr) -> Option<String> {
    let s = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect((peer, 9)).ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// The computer asks to browse the phone.
pub fn request(win: &Window, id: &str, p: &crate::net::Packet) {
    if !p.bool("startBrowsing") {
        return;
    }
    let Some(info) = win.device(id).and_then(|d| d.info) else { return };
    let reply = |body: serde_json::Value| {
        win.send(id, Packet::new("kdeconnect.sftp", body));
    };
    if !server_ready() {
        reply(json!({"errorMessage": t("The phone's SSH server isn't set up for SFTP")}));
        return;
    }
    if allow(id, &info.cert).is_err() {
        // Said on both: the computer shows what it is sent.
        let why = t("The computer can't browse this phone: the list of computers let in (~/.ssh/authorized_keys) couldn't be read or saved. Nothing in it was changed.");
        win.toast(why);
        reply(json!({"errorMessage": why}));
        return;
    }
    let home = glib::home_dir();
    let mut paths = vec![home.display().to_string()];
    let mut names = vec![t("Home").to_string()];
    for (dir, name) in [(glib::UserDirectory::Downloads, t("Downloads")), (glib::UserDirectory::Pictures, t("Pictures")), (glib::UserDirectory::Documents, t("Documents")), (glib::UserDirectory::Music, t("Music"))] {
        if let Some(d) = glib::user_special_dir(dir).filter(|d| d.is_dir() && *d != home) {
            paths.push(d.display().to_string());
            names.push(name.to_string());
        }
    }
    let password: String = uuid::Uuid::new_v4().simple().to_string();
    reply(json!({
        "ip": local_ip_towards(info.addr.ip()).unwrap_or_default(),
        "port": 22,
        "user": glib::user_name().to_string_lossy(),
        "password": password,
        "path": home.display().to_string(),
        "multiPaths": paths,
        "pathNames": names,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_others_are_never_lost() {
        let p = std::env::temp_dir().join(format!("linkctrl-keys-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let of_a = |l: &[u8]| l.ends_with(b"linkctrl:a");
        assert_eq!(without(&p, of_a).unwrap(), (vec![], false));
        // (A comment that isn't UTF-8, an empty line, no end of line at the end.)
        std::fs::write(&p, b"ssh-ed25519 AAAA caf\xe9\n\nssh-rsa BBBB linkctrl:a\nssh-rsa CCCC linkctrl:b").unwrap();
        assert!(taken_out(&p, Some("a")));
        assert_eq!(std::fs::read(&p).unwrap(), b"ssh-ed25519 AAAA caf\xe9\n\nssh-rsa CCCC linkctrl:b\n");
        assert!(taken_out(&p, None));
        assert_eq!(std::fs::read(&p).unwrap(), b"ssh-ed25519 AAAA caf\xe9\n\n");
        // Nothing of ours in it: it isn't written again.
        std::fs::write(&p, b"ssh-ed25519 AAAA me").unwrap();
        assert!(taken_out(&p, None));
        assert_eq!(std::fs::read(&p).unwrap(), b"ssh-ed25519 AAAA me");
        // There, but it can't be read.
        let _ = std::fs::remove_file(&p);
        std::fs::create_dir(&p).unwrap();
        assert!(without(&p, of_a).is_err());
        assert!(!taken_out(&p, Some("a")));
        let _ = std::fs::remove_dir(&p);
    }
}
