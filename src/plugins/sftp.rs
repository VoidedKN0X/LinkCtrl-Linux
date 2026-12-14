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
        return std::env::var_os("LINKCTRL_TEST_AUTHORIZED_KEYS").map(PathBuf::from);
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

fn write_lines(path: &PathBuf, lines: &[String]) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(d) = path.parent() {
        if !d.exists() {
            std::fs::create_dir_all(d)?;
            std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let tmp = path.with_extension("linkctrl-tmp");
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    std::fs::write(&tmp, text)?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(&tmp, path)
}

/// Lets the device's key in (replacing an older line for it).
fn allow(id: &str, cert: &[u8]) -> std::io::Result<()> {
    let Some(path) = authorized_keys() else { return Err(std::io::Error::other("no authorized_keys")) };
    let Some(key) = crate::net::tls::openssh_key(cert) else { return Err(std::io::Error::other("unknown key type")) };
    let m = marker(id);
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().filter(|l| !l.ends_with(&m)).map(String::from).collect();
    lines.push(format!("restrict,command=\"internal-sftp\" {key} {m}"));
    write_lines(&path, &lines)
}

/// Takes the device's key out (all devices' when `id` is None).
pub fn revoke(id: Option<&str>) {
    let Some(path) = authorized_keys() else { return };
    let Ok(text) = std::fs::read_to_string(&path) else { return };
    let gone = |l: &str| match id {
        Some(id) => l.ends_with(&marker(id)),
        None => l.split_whitespace().last().is_some_and(|w| w.starts_with("linkctrl:")),
    };
    if !text.lines().any(gone) {
        return;
    }
    let lines: Vec<String> = text.lines().filter(|l| !gone(l)).map(String::from).collect();
    let _ = write_lines(&path, &lines);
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
    if let Err(e) = allow(id, &info.cert) {
        reply(json!({"errorMessage": e.to_string()}));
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
