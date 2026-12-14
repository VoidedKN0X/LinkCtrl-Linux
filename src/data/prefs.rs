// SPDX-License-Identifier: GPL-3.0-only
//! The settings: a JSON file in ~/.config/linkctrl (or linkctrl-test for test instances).

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::net;

/// A command on this phone that paired computers may run (KDE Connect's "Run command", the other way round).
#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Command {
    pub key: String,
    pub name: String,
    pub command: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    // Appearance
    /// "system", "light", "dark" or "black".
    pub theme: String,
    /// "Colour from wallpaper": the phone's accent colour instead of LinkCtrl's rose (on by default).
    pub system_accent: bool,
    pub reduce_transparency: bool,
    // This device
    pub name: String,
    /// phone or tablet.
    pub device_type: String,
    /// Other devices' addresses to announce to (for networks where broadcasts don't arrive).
    pub custom_devices: Vec<String>,
    /// Publish and browse _kdeconnect._udp through Avahi.
    pub mdns: bool,
    // Plugins
    pub battery: bool,
    pub clipboard_send: bool,
    pub clipboard_receive: bool,
    /// Phone notifications to paired devices.
    pub notif_send: bool,
    /// Apps seen sending notifications, and whether theirs go to paired devices (an allow-list:
    /// new apps start off).
    pub notif_apps: BTreeMap<String, bool>,
    /// Send the notification's text too (not only the app and title).
    pub notif_body: bool,
    /// Paired devices' notifications on the phone.
    pub notif_receive: bool,
    pub share_receive: bool,
    pub download_dir: String,
    /// Open links shared to the phone in the browser right away.
    pub open_urls: bool,
    pub find_my_phone: bool,
    pub mpris_control: bool,
    pub mpris_expose: bool,
    pub run_commands: bool,
    pub commands: Vec<Command>,
    pub sms: bool,
    pub telephony: bool,
    pub contacts: bool,
    pub connectivity: bool,
    pub volume_expose: bool,
    pub remote_input: bool,
    /// Let paired computers browse files through the phone's SSH server (off by default).
    pub sftp: bool,
    // Background
    /// Keep connected with the window closed, and start at login.
    pub background: bool,
    /// List LinkCtrl in other apps' "Open with" and share menus.
    pub open_with: bool,
    // Privacy
    /// IMMEDIATELY, MINUTE_1, MINUTES_5, MINUTES_15, HOUR_1 or RESTART.
    pub lock_timeout: String,
    // Remote input
    pub touchpad_speed: f64,
    pub touchpad_scroll_reverse: bool,
}

/// The phone's model from the device tree ("Fairphone 6"), else the host name.
pub fn system_model() -> String {
    std::fs::read_to_string("/sys/firmware/devicetree/base/model")
        .ok()
        .map(|s| s.trim_matches(char::from(0)).trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| gtk::glib::host_name().split('.').next().map(String::from))
        .map(|s| net::packet::filter_name(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Linux phone".into())
}

/// "phone" on phones, "tablet" on tablets, "laptop"/"desktop" otherwise.
pub fn system_type() -> String {
    let chassis = std::fs::read_to_string("/sys/firmware/devicetree/base/chassis-type").unwrap_or_default();
    match chassis.trim_matches(char::from(0)).trim() {
        "handset" => "phone".into(),
        "tablet" => "tablet".into(),
        "convertible" | "laptop" => "laptop".into(),
        "" if std::path::Path::new("/sys/firmware/devicetree/base").exists() => "phone".into(),
        _ => "desktop".into(),
    }
}

pub fn default_download_dir() -> PathBuf {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Downloads).unwrap_or_else(|| gtk::glib::home_dir().join("Downloads")).join("LinkCtrl")
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            system_accent: true,
            reduce_transparency: false,
            name: system_model(),
            device_type: system_type(),
            custom_devices: vec![],
            mdns: true,
            battery: true,
            clipboard_send: true,
            clipboard_receive: true,
            notif_send: true,
            notif_apps: BTreeMap::new(),
            notif_body: true,
            notif_receive: true,
            share_receive: true,
            download_dir: default_download_dir().display().to_string(),
            open_urls: false,
            find_my_phone: true,
            mpris_control: true,
            mpris_expose: true,
            run_commands: true,
            commands: vec![],
            sms: true,
            telephony: true,
            contacts: true,
            connectivity: true,
            volume_expose: true,
            remote_input: true,
            sftp: false,
            background: false,
            open_with: true,
            lock_timeout: "IMMEDIATELY".into(),
            touchpad_speed: 1.0,
            touchpad_scroll_reverse: false,
        }
    }
}

impl Prefs {
    /// Seconds away before the app lock locks again; None: only when the app restarts.
    pub fn lock_timeout_secs(&self) -> Option<i64> {
        match self.lock_timeout.as_str() {
            "MINUTE_1" => Some(60),
            "MINUTES_5" => Some(300),
            "MINUTES_15" => Some(900),
            "HOUR_1" => Some(3600),
            "RESTART" => None,
            _ => Some(0),
        }
    }
}

pub fn dir() -> PathBuf {
    gtk::glib::user_config_dir().join(if crate::test_mode() { "linkctrl-test" } else { "linkctrl" })
}

fn path() -> PathBuf {
    dir().join("settings.json")
}

pub fn load() -> Prefs {
    let p: Option<Prefs> = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok());
    match p {
        Some(p) => p,
        None => {
            let p = Prefs::default();
            save_file(&p);
            p
        }
    }
}

fn save_file(p: &Prefs) {
    let path = path();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(j) = serde_json::to_vec_pretty(p) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, j).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Saves, updates the running engine, autostart and the "Share to LinkCtrl" entry.
pub fn save(p: &Prefs) {
    save_file(p);
    if let Some(e) = net::engine() {
        e.set_config(engine_config(p));
    }
    if !crate::test_mode() {
        set_autostart(p.background);
        crate::data::integration::set_open_with(p.open_with);
    }
}

pub fn update(f: impl FnOnce(&mut Prefs)) -> Prefs {
    let mut p = load();
    f(&mut p);
    save(&p);
    p
}

fn env_u16(name: &str) -> Option<u16> {
    std::env::var(name).ok().and_then(|v| v.parse().ok())
}

/// The packet types this phone takes and sends, from what's turned on.
pub fn capabilities(p: &Prefs) -> (Vec<String>, Vec<String>) {
    let mut inc: Vec<&str> = vec!["kdeconnect.ping", "kdeconnect.battery", "kdeconnect.mpris", "kdeconnect.runcommand", "kdeconnect.systemvolume", "kdeconnect.mousepad.keyboardstate"];
    let mut out: Vec<&str> = vec!["kdeconnect.ping", "kdeconnect.findmyphone.request", "kdeconnect.share.request", "kdeconnect.share.request.update"];
    if p.battery {
        out.push("kdeconnect.battery");
    }
    if p.clipboard_receive {
        inc.extend(["kdeconnect.clipboard", "kdeconnect.clipboard.connect"]);
    }
    if p.clipboard_send {
        out.extend(["kdeconnect.clipboard", "kdeconnect.clipboard.connect"]);
    }
    if p.share_receive {
        inc.extend(["kdeconnect.share.request", "kdeconnect.share.request.update"]);
    }
    if p.find_my_phone {
        inc.push("kdeconnect.findmyphone.request");
    }
    if p.notif_receive {
        inc.push("kdeconnect.notification");
    }
    if p.notif_send {
        inc.push("kdeconnect.notification.request");
        out.push("kdeconnect.notification");
    }
    if p.mpris_control {
        out.push("kdeconnect.mpris.request");
    }
    if p.mpris_expose {
        inc.push("kdeconnect.mpris.request");
        out.push("kdeconnect.mpris");
    }
    if p.run_commands {
        out.push("kdeconnect.runcommand.request");
        inc.push("kdeconnect.runcommand.request");
        out.push("kdeconnect.runcommand");
    }
    if p.remote_input {
        out.extend(["kdeconnect.mousepad.request", "kdeconnect.presenter"]);
    }
    out.push("kdeconnect.systemvolume.request");
    if p.volume_expose {
        inc.push("kdeconnect.systemvolume.request");
        out.push("kdeconnect.systemvolume");
    }
    if p.sms {
        inc.extend(["kdeconnect.sms.request", "kdeconnect.sms.request_conversations", "kdeconnect.sms.request_conversation", "kdeconnect.sms.request_attachment"]);
        out.extend(["kdeconnect.sms.messages", "kdeconnect.sms.attachment_file"]);
    }
    if p.telephony {
        inc.push("kdeconnect.telephony.request_mute");
        out.push("kdeconnect.telephony");
    }
    if p.contacts {
        inc.extend(["kdeconnect.contacts.request_all_uids_timestamps", "kdeconnect.contacts.request_vcards_by_uid"]);
        out.extend(["kdeconnect.contacts.response_uids_timestamps", "kdeconnect.contacts.response_vcards"]);
    }
    if p.connectivity {
        inc.push("kdeconnect.connectivity_report.request");
        out.push("kdeconnect.connectivity_report");
    }
    if p.sftp {
        inc.push("kdeconnect.sftp.request");
        out.push("kdeconnect.sftp");
    }
    let v = |l: Vec<&str>| {
        let mut l: Vec<String> = l.into_iter().map(String::from).collect();
        l.sort();
        l.dedup();
        l
    };
    (v(inc), v(out))
}

/// What the engine needs. Test instances (LINKCTRL_TEST=1) take their ports from
/// LINKCTRL_TEST_UDP_PORT, _PEER_UDP_PORT, _TCP_PORT and _PAYLOAD_PORT, announce only to
/// LINKCTRL_TEST_TARGETS (default 127.0.0.1) and stay on 127.0.0.1, unless LINKCTRL_TEST_NETNS=1
/// says they run in a private network namespace (then they bind everything and broadcast there).
pub fn engine_config(p: &Prefs) -> net::Config {
    let (incoming, outgoing) = capabilities(p);
    let mut targets: Vec<Ipv4Addr> = p.custom_devices.iter().filter_map(|s| s.trim().parse().ok()).collect();
    for k in crate::data::devices::list() {
        if let Ok(ip) = k.last_ip.parse() {
            targets.push(ip);
        }
    }
    let name = net::packet::filter_name(&p.name);
    let mut c = net::Config {
        name: if name.is_empty() { system_model() } else { name },
        kind: if p.device_type.is_empty() { "phone".into() } else { p.device_type.clone() },
        bind: Ipv4Addr::UNSPECIFIED,
        udp_port: 1716,
        peer_udp_port: 1716,
        tcp_ports: (1716, 1764),
        payload_ports: (1739, 1764),
        broadcast: true,
        targets,
        incoming,
        outgoing,
        download_dir: PathBuf::from(&p.download_dir),
        allow_loopback: false,
    };
    if crate::test_mode() {
        let netns = std::env::var_os("LINKCTRL_TEST_NETNS").is_some();
        c.bind = if netns { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
        c.broadcast = netns;
        c.allow_loopback = true;
        c.udp_port = env_u16("LINKCTRL_TEST_UDP_PORT").unwrap_or(1816);
        c.peer_udp_port = env_u16("LINKCTRL_TEST_PEER_UDP_PORT").unwrap_or(1716);
        let tcp = env_u16("LINKCTRL_TEST_TCP_PORT").unwrap_or(1750);
        c.tcp_ports = (tcp, tcp);
        let pay = env_u16("LINKCTRL_TEST_PAYLOAD_PORT").unwrap_or(1760);
        c.payload_ports = (pay, pay.saturating_add(3));
        c.targets = std::env::var("LINKCTRL_TEST_TARGETS").unwrap_or_else(|_| "127.0.0.1".into()).split(',').filter_map(|s| s.trim().parse().ok()).collect();
        if let Ok(n) = std::env::var("LINKCTRL_TEST_NAME") {
            c.name = n;
        }
        if let Ok(d) = std::env::var("LINKCTRL_TEST_DOWNLOADS") {
            c.download_dir = PathBuf::from(d);
        }
    }
    c
}

pub fn set_autostart(on: bool) {
    let dir = gtk::glib::user_config_dir().join("autostart");
    let file = dir.join("com.vknxworks.LinkCtrl.Background.desktop");
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "linkctrl".into());
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(
        file,
        format!("[Desktop Entry]\nType=Application\nName=LinkCtrl (background)\nComment=Keeps this phone connected to your paired devices\nExec={exe} --background\nIcon=com.vknxworks.LinkCtrl\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n"),
    );
}
