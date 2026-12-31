// SPDX-License-Identifier: GPL-3.0-only
//! Devices: this phone as others see it (name, address, whether it can be reached), the paired
//! devices with their battery, and the devices nearby that you can pair with.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;

use crate::data::{identity, prefs};
use crate::i18n::{f, t};
use crate::net::PairState;
use crate::ui::widgets::{self, section};
use crate::ui::window::{Changed, Dev, Window};

/// The firewall: postmarketOS drops what it wasn't told to let in. Some(false) when there's an
/// nftables folder without a rule for KDE Connect's ports.
pub fn firewall_open() -> Option<bool> {
    let dir = std::path::Path::new("/etc/nftables.d");
    if !dir.is_dir() {
        return None;
    }
    let found = std::fs::read_dir(dir).ok()?.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        name.contains("kdeconnect") || name.contains("linkctrl") || name.contains("gsconnect") || name.contains("valent") || std::fs::read_to_string(e.path()).is_ok_and(|s| s.contains("1716"))
    });
    Some(found)
}

/// Installed from the linkctrl package (in /usr) rather than with install.sh.
pub fn packaged() -> bool {
    std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/"))
}

/// The command that opens KDE Connect's ports: the package's helper, or install.sh's option.
pub fn firewall_cmd() -> &'static str {
    if packaged() { "sudo linkctrl-firewall open" } else { "sudo sh install.sh --open-ports" }
}

pub fn subtitle(d: &Dev) -> String {
    let mut parts = vec![];
    if d.paired {
        parts.push(if d.connected { t("Connected").to_string() } else { t("Not connected").to_string() });
    } else {
        parts.push(match d.pair {
            PairState::RequestedByPeer => t("Wants to pair").to_string(),
            PairState::Requested => t("Waiting for an answer").to_string(),
            _ => t("Tap to pair").to_string(),
        });
    }
    if let Some((c, charging)) = d.battery.filter(|_| d.connected) {
        parts.push(if charging { f("{n} % · charging", &[("n", &c)]) } else { f("{n} %", &[("n", &c)]) });
    }
    parts.join(" · ")
}

pub fn device_row(win: &Window, d: &Dev) -> adw::ActionRow {
    let r = widgets::row(Some(d.icon()), &d.name, Some(&subtitle(d)));
    r.set_activatable(true);
    if d.connected && d.paired {
        r.add_suffix(&widgets::dot(true));
    }
    if !d.paired && d.pair == PairState::RequestedByPeer {
        r.add_suffix(&gtk::Label::builder().label(t("Pair?")).css_classes(["ctrl-chip", "filled"]).valign(gtk::Align::Center).build());
    }
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    let (w, id) = (win.clone(), d.id.clone());
    r.connect_activated(move |_| crate::ui::device::open(&w, &id));
    r
}

/// "Add a device by address": for networks that don't pass broadcasts.
pub fn add_by_address(win: &Window) {
    let entry = gtk::Entry::builder().placeholder_text("192.168.0.20").input_purpose(gtk::InputPurpose::FreeForm).activates_default(true).build();
    crate::ui::hint::fits(&entry);
    let d = adw::AlertDialog::new(Some(t("Add a device by address")), Some(t("Its IP address on this network. LinkCtrl will announce itself there now and every time it starts.")));
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("add", t("Add"))]);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_response_appearance("add", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("add"));
    // Only a whole IPv4 address can be added; anything else is marked.
    d.set_response_enabled("add", false);
    let d2 = d.downgrade();
    entry.connect_changed(move |e| {
        let text = e.text();
        let ok = text.trim().parse::<std::net::Ipv4Addr>().is_ok();
        if ok || text.trim().is_empty() { e.remove_css_class("error") } else { e.add_css_class("error") }
        if let Some(d) = d2.upgrade() {
            d.set_response_enabled("add", ok);
        }
    });
    let w = win.clone();
    let e2 = entry.clone();
    d.connect_response(None, move |_, r| {
        if r != "add" {
            return;
        }
        match entry.text().trim().parse::<std::net::Ipv4Addr>() {
            Ok(ip) => {
                prefs::update(|p| {
                    let s = ip.to_string();
                    if !p.custom_devices.contains(&s) {
                        p.custom_devices.push(s);
                    }
                });
                w.refresh_config();
                w.engine().announce_to(ip);
                w.toast(&f("Announced to {ip}", &[("ip", &ip)]));
                w.changed(Changed::Prefs);
            }
            Err(_) => w.toast(t("That isn't an IPv4 address")),
        }
    });
    d.present(Some(win.widget()));
    gtk::glib::idle_add_local_once(move || {
        e2.grab_focus();
    });
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();

    // The hero: this phone in a soft ring, its name, address and whether others can reach it.
    let ring = gtk::Box::builder().halign(gtk::Align::Center).margin_top(20).css_classes(["ctrl-ring"]).build();
    let disc = gtk::Image::builder().icon_name("phone-symbolic").css_classes(["ctrl-radar"]).build();
    ring.append(&disc);
    let pulse = Rc::new(Pulse::default());
    col.append(&ring);
    let name = gtk::Label::builder().css_classes(["ctrl-alias"]).margin_top(18).wrap(true).justify(gtk::Justification::Center).build();
    col.append(&name);
    let meta = gtk::Label::builder().css_classes(["ctrl-meta"]).margin_top(6).wrap(true).justify(gtk::Justification::Center).build();
    col.append(&meta);
    let status_box = gtk::Box::builder().halign(gtk::Align::Center).margin_top(12).build();
    col.append(&status_box);
    let hint = gtk::Label::builder().css_classes(["dim-label"]).margin_top(10).wrap(true).justify(gtk::Justification::Center).build();
    col.append(&hint);

    // The saved identity can't be used: it's only replaced when you choose that.
    let broken = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).css_classes(["ctrl-card"]).margin_top(16).visible(false).build();
    broken.append(&gtk::Label::builder().label(t("This phone's identity can't be read")).xalign(0.0).wrap(true).css_classes(["heading"]).build());
    broken.append(&gtk::Label::builder().label(t("Your paired devices know this phone by it, so LinkCtrl doesn't replace it by itself. Until it can be read again, nothing connects. Nothing was deleted.")).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    let again = gtk::Button::builder().label(t("Try again")).css_classes(["suggested-action"]).build();
    let fresh = gtk::Button::builder().label(t("New identity")).build();
    let tried = Rc::new(std::cell::Cell::new(false));
    {
        let tried = tried.clone();
        again.connect_clicked(move |b| {
            b.set_sensitive(false);
            tried.set(true);
            crate::data::guard::ask_again();
            identity::choose(identity::Choice::TryAgain);
        });
        let w = win.clone();
        fresh.connect_clicked(move |_| {
            widgets::confirm(w.widget(), t("Make a new identity?"), Some(t("You then have to pair every device again. The old file is kept.")), t("New identity"), true, || identity::choose(identity::Choice::New));
        });
    }
    let buttons = gtk::Box::builder().spacing(8).homogeneous(true).build();
    for b in [&again, &fresh] {
        if let Some(l) = b.child().and_downcast::<gtk::Label>() {
            l.set_wrap(true);
            l.set_justify(gtk::Justification::Center);
        }
        buttons.append(b);
    }
    broken.append(&buttons);
    col.append(&broken);

    // The firewall card, when postmarketOS' firewall has no rule for KDE Connect.
    let fw = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).css_classes(["ctrl-card"]).margin_top(16).visible(false).build();
    fw.append(&gtk::Label::builder().label(t("The firewall blocks KDE Connect")).xalign(0.0).wrap(true).css_classes(["heading"]).build());
    fw.append(&gtk::Label::builder().label(if packaged() { t("Other devices can't reach this phone until its firewall lets KDE Connect's ports in (1714–1764). Run this once:") } else { t("Other devices can't reach this phone until its firewall lets KDE Connect's ports in (1714–1764). Run this once in the folder you installed LinkCtrl from:") }).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    let cmd_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    cmd_row.append(&gtk::Label::builder().label(firewall_cmd()).xalign(0.0).hexpand(true).selectable(true).wrap(true).css_classes(["mono-strong"]).build());
    let copy = widgets::icon_button("edit-copy-symbolic", t("Copy"));
    {
        let w = win.clone();
        copy.connect_clicked(move |_| {
            w.widget().clipboard().set_text(firewall_cmd());
            w.toast(t("Copied"));
        });
    }
    cmd_row.append(&copy);
    fw.append(&cmd_row);
    col.append(&fw);

    let refresh_hero = {
        let (w, pulse, name, meta, status_box, ring, disc, hint, fw) = (win.clone(), pulse.clone(), name.clone(), meta.clone(), status_box.clone(), ring.clone(), disc.clone(), hint.clone(), fw.clone());
        let (broken, again, tried) = (broken.clone(), again.clone(), tried.clone());
        move || {
            let lost = w.engine().held() && identity::broken();
            broken.set_visible(lost);
            hint.set_visible(!lost);
            again.set_sensitive(true);
            if tried.replace(false) && lost {
                w.toast(t("It still can't be read"));
            }
            let c = w.engine().config();
            name.set_label(&c.name);
            disc.set_icon_name(Some(crate::ui::window::kind_icon(&c.kind)));
            let ips: Vec<String> = if crate::test_mode() { vec![c.bind.to_string()] } else { crate::net::iface::ipv4().iter().map(|i| i.addr.to_string()).collect() };
            let addr = if ips.is_empty() { t("No network").to_string() } else { ips.join(" · ") };
            let port = w.engine().tcp_port();
            meta.set_label(&format!("{addr} · {} {port}", t("port")));
            while let Some(ch) = status_box.first_child() {
                status_box.remove(&ch);
            }
            let listening = w.i().listening.borrow().clone();
            let on = matches!(listening, Some(Ok(_))) && !ips.is_empty();
            let n = w.reachable().len();
            let status = if !on {
                t("Not reachable").to_string()
            } else if n > 0 {
                crate::i18n::p("{n} device connected", "{n} devices connected", n as i64, &[])
            } else {
                t("Visible on this network").to_string()
            };
            status_box.append(&widgets::status(&status, on));
            for x in [ring.upcast_ref::<gtk::Widget>(), disc.upcast_ref()] {
                if on {
                    x.remove_css_class("off");
                } else {
                    x.add_css_class("off");
                }
            }
            if on && n == 0 {
                pulse.start(&ring);
            } else {
                pulse.stop(&ring);
            }
            let text = match listening {
                _ if w.engine().held() => t("This phone's keyring isn't answering, so LinkCtrl can't show your devices who it is. Your paired devices are safe; it goes on by itself when the keyring answers.").to_string(),
                Some(Err(e)) => f("Couldn't listen for connections: {error}", &[("error", &e)]),
                _ if ips.is_empty() => t("Not connected to a network. Join the same Wi-Fi as your computer.").to_string(),
                _ => t("Open KDE Connect, GSConnect or Valent on your computer, on the same network, and pair from either side.").to_string(),
            };
            hint.set_label(&text);
            fw.set_visible(!crate::test_mode() && firewall_open() == Some(false));
        }
    };
    refresh_hero();

    // Paired and nearby devices.
    let add = widgets::icon_button("list-add-symbolic", t("Add a device by address"));
    {
        let w = win.clone();
        add.connect_clicked(move |_| add_by_address(&w));
    }
    let paired_head = section(t("Paired devices"), &[]);
    col.append(&paired_head);
    let paired = widgets::list();
    col.append(&paired);
    let near_head = section(t("Available devices"), &[add.upcast_ref()]);
    col.append(&near_head);
    let near = widgets::list();
    col.append(&near);
    let fill = {
        let (w, paired, near, paired_head) = (win.clone(), paired.clone(), near.clone(), paired_head.clone());
        move || {
            paired.remove_all();
            near.remove_all();
            let list = w.device_list();
            let (p, n): (Vec<Dev>, Vec<Dev>) = list.into_iter().partition(|d| d.paired);
            paired_head.set_visible(!p.is_empty());
            paired.set_visible(!p.is_empty());
            for d in &p {
                paired.append(&device_row(&w, d));
            }
            if n.is_empty() {
                let r = widgets::row(Some("system-search-symbolic"), t("No other devices yet"), Some(t("Devices with KDE Connect on this network show up here. Not there? Add it by its address with +.")));
                near.append(&r);
            }
            for d in &n {
                near.append(&device_row(&w, d));
            }
        }
    };
    fill();
    {
        let weak = col.downgrade();
        win.subscribe(&col, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            match c {
                Changed::Devices | Changed::Prefs => {
                    fill();
                    refresh_hero();
                }
                Changed::Listening => refresh_hero(),
                _ => {}
            }
            true
        });
    }
    sw
}

/// The ring's four slow pulses (2.4 s each) while the app waits for devices: from 6 to 20 % opacity
/// and back, a step at most every 80 ms, each step 1 or 2 %: no steps to be seen, and a sixth
/// of the frames of an animation at the screen's rate.
#[derive(Default)]
struct Pulse {
    /// It has pulsed since the last [Pulse::stop].
    done: Cell<bool>,
    timer: RefCell<Option<gtk::glib::SourceId>>,
}

impl Pulse {
    const PERIOD_MS: u128 = 2400;
    const TIMES: u128 = 4;

    /// The ring's opacity in %, `ms` after the start; None when the pulses are over.
    fn step(ms: u128) -> Option<u32> {
        if ms >= Self::PERIOD_MS * Self::TIMES {
            return None;
        }
        let x = (ms % Self::PERIOD_MS) as f64 / Self::PERIOD_MS as f64;
        Some((13.0 - 7.0 * (x * 2.0 * std::f64::consts::PI).cos()).round() as u32)
    }

    fn show(ring: &gtk::Box, n: Option<u32>) {
        for c in ring.css_classes().iter().filter(|c| c.starts_with("pulse-")) {
            ring.remove_css_class(c);
        }
        if let Some(n) = n {
            ring.add_css_class(&format!("pulse-{n}"));
        }
    }

    fn start(self: &Rc<Self>, ring: &gtk::Box) {
        // Not with animations turned off in the system.
        if self.done.replace(true) || !ring.settings().is_gtk_enable_animations() {
            return;
        }
        let (me, weak, begin, last) = (Rc::downgrade(self), ring.downgrade(), std::time::Instant::now(), Cell::new(0));
        let id = gtk::glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
            let (Some(me), Some(ring)) = (me.upgrade(), weak.upgrade()) else { return gtk::glib::ControlFlow::Break };
            match Self::step(begin.elapsed().as_millis()) {
                Some(n) => {
                    if ring.is_mapped() && last.replace(n) != n {
                        Self::show(&ring, Some(n));
                    }
                    gtk::glib::ControlFlow::Continue
                }
                None => {
                    Self::show(&ring, None);
                    me.timer.take();
                    gtk::glib::ControlFlow::Break
                }
            }
        });
        self.timer.replace(Some(id));
    }

    fn stop(&self, ring: &gtk::Box) {
        if let Some(id) = self.timer.take() {
            id.remove();
        }
        self.done.set(false);
        Self::show(ring, None);
    }
}

#[cfg(test)]
mod tests {
    use super::Pulse;

    #[test]
    fn pulse_stays_in_its_range_and_ends() {
        assert_eq!(Pulse::step(0), Some(6));
        assert_eq!(Pulse::step(1200), Some(20));
        assert!((0..9600).all(|ms| Pulse::step(ms).is_some_and(|n| (6..=20).contains(&n))));
        assert_eq!(Pulse::step(9600), None);
        for ms in 0..9500 {
            let (a, b) = (Pulse::step(ms).unwrap_or(0) as i32, Pulse::step(ms + 80).unwrap_or(0) as i32);
            assert!((a - b).abs() <= 2);
        }
    }
}
