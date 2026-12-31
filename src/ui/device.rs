// SPDX-License-Identifier: GPL-3.0-only
//! A device's screen: its status and battery; pairing (with the verification key both screens
//! show); what you can do with it (send files and text, ring, ping, media, touchpad, presenter,
//! commands, volume); its plugins; the encryption details; unpairing.

use adw::prelude::*;

use crate::data::devices;
use crate::i18n::{f, t};
use crate::net::PairState;
use crate::plugins;
use crate::ui::widgets::{self, section};
use crate::ui::window::{Changed, Window};

/// "Pair with …?": the key both screens show, Accept or Reject.
pub fn pair_dialog(win: &Window, id: &str) {
    let Some(d) = win.device(id) else { return };
    if d.pair != PairState::RequestedByPeer {
        return;
    }
    win.close_pair_dialog(id);
    let key = d.key.clone().unwrap_or_default();
    let dlg = adw::AlertDialog::new(Some(&f("Pair with {name}?", &[("name", &d.name)])), None);
    // The key first, then the words: below them it was out of sight at large text, with "Accept" in reach.
    let what = gtk::Label::builder().label(f("Check that {name} shows the same key. Once paired, it can send you files, see this phone's notifications and battery, and control what you allow.", &[("name", &d.name)])).wrap(true).justify(gtk::Justification::Center).build();
    let k = widgets::pair_key(&key);
    let both = gtk::Box::new(gtk::Orientation::Vertical, 12);
    both.append(&k);
    both.append(&what);
    dlg.set_extra_child(Some(&both));
    dlg.upcast_ref::<gtk::Widget>().update_relation(&[gtk::accessible::Relation::DescribedBy(&[k.upcast_ref(), what.upcast_ref()])]);
    dlg.add_responses(&[("reject", t("Reject")), ("accept", t("Accept"))]);
    dlg.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    dlg.set_response_appearance("accept", adw::ResponseAppearance::Suggested);
    dlg.set_default_response(Some("accept"));
    dlg.set_close_response("reject");
    let (w, id2) = (win.clone(), id.to_string());
    dlg.connect_response(None, move |_, r| {
        w.i().shown_pair.replace(None);
        if r == "accept" {
            w.accept_pair(&id2);
        } else {
            w.reject_pair(&id2);
        }
    });
    win.i().shown_pair.replace(Some((id.to_string(), dlg.clone())));
    win.present();
    dlg.present(Some(win.widget()));
}

fn send_text_dialog(win: &Window, id: &str) {
    let view = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(10).bottom_margin(10).left_margin(12).right_margin(12).build();
    // (Scrolls by itself: the line you are typing stays in sight in a long text.)
    let sw = gtk::ScrolledWindow::builder().child(&view).min_content_height(120).max_content_height(320).propagate_natural_height(true).css_classes(["card"]).overflow(gtk::Overflow::Hidden).build();
    let d = adw::AlertDialog::new(Some(t("Send text or a link")), Some(t("Text goes to the other device's clipboard; a link opens there.")));
    d.set_extra_child(Some(&sw));
    d.add_responses(&[("cancel", t("Cancel")), ("send", t("Send"))]);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_response_appearance("send", adw::ResponseAppearance::Suggested);
    let (w, id) = (win.clone(), id.to_string());
    let buf = view.buffer();
    d.connect_response(None, move |_, r| {
        if r == "send" {
            let text = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
            plugins::share::send_text(&w, &id, &text);
        }
    });
    d.present(Some(win.widget()));
    gtk::glib::idle_add_local_once(move || {
        view.grab_focus();
    });
}

fn ping_dialog(win: &Window, id: &str) {
    let entry = gtk::Entry::builder().placeholder_text(t("Message (optional)")).activates_default(true).build();
    crate::ui::hint::fits(&entry);
    let d = adw::AlertDialog::new(Some(t("Send a ping")), None);
    d.set_extra_child(Some(&entry));
    d.add_responses(&[("cancel", t("Cancel")), ("send", t("Send"))]);
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.set_response_appearance("send", adw::ResponseAppearance::Suggested);
    d.set_default_response(Some("send"));
    let (w, id) = (win.clone(), id.to_string());
    d.connect_response(None, move |_, r| {
        if r == "send" && plugins::send_ping(&w, &id, Some(entry.text().trim())) {
            w.toast(t("Ping sent"));
        }
    });
    d.present(Some(win.widget()));
}

/// What you can do with a connected, paired device.
fn actions(win: &Window, id: &str) -> Vec<gtk::Button> {
    let Some(d) = win.device(id) else { return vec![] };
    let mut v = vec![];
    let mut add = |kind: &str, plugin: &str, icon: &str, label: &str, f: Box<dyn Fn()>| {
        if d.can(kind) && plugins::allowed(id, kind) && devices::get(id).is_none_or(|k| k.enabled(plugin)) {
            let b = widgets::pick(icon, label);
            b.connect_clicked(move |_| f());
            v.push(b);
        }
    };
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.share.request", "share", "document-send-symbolic", t("Send files"), Box::new(move || plugins::share::pick_and_send(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.share.request", "share", "insert-text-symbolic", t("Send text"), Box::new(move || send_text_dialog(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.clipboard", "clipboard", "edit-paste-symbolic", t("Send clipboard"), Box::new(move || plugins::clipboard::send_now(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.mpris.request", "mpris", "multimedia-player-symbolic", t("Media"), Box::new(move || {
        w.i().selected.replace(Some(i.clone()));
        w.nav().pop_to_tag("home");
        crate::ui::home::select_tab("remote");
        w.changed(Changed::Media(i.clone()));
    }));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.mousepad.request", "input", "input-touchpad-symbolic", t("Touchpad"), Box::new(move || crate::ui::touchpad::open(&w, &i, false)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.presenter", "input", "x-office-presentation-symbolic", t("Presenter"), Box::new(move || crate::ui::touchpad::open(&w, &i, true)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.runcommand.request", "runcommand", "utilities-terminal-symbolic", t("Run command"), Box::new(move || crate::ui::tools::commands(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.systemvolume.request", "volume", "audio-volume-high-symbolic", t("Volume"), Box::new(move || crate::ui::tools::volume(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.findmyphone.request", "findmyphone", "find-location-symbolic", t("Ring"), Box::new(move || plugins::findmyphone::ring_remote(&w, &i)));
    let (w, i) = (win.clone(), id.to_string());
    add("kdeconnect.ping", "ping", "mail-send-symbolic", t("Ping"), Box::new(move || ping_dialog(&w, &i)));
    v
}

/// The device's plugins, each on or off for it.
pub fn plugins_page(win: &Window, id: &str) {
    let Some(d) = win.device(id) else { return };
    let (sw, col) = widgets::page_column();
    let g = widgets::group(None, Some(t("Turned off, a plugin neither sends to nor takes anything from this device. Settings turns them off for every device.")));
    let known = devices::get(id).unwrap_or_default();
    for (key, name, icon, desc) in plugins::list() {
        let (k, i) = (key.to_string(), id.to_string());
        g.add(&widgets::switch_row(name, Some(desc), Some(icon), known.enabled(key), move |on| {
            devices::update(&i, |d| {
                d.disabled.retain(|x| *x != k);
                if !on {
                    d.disabled.push(k.clone());
                }
            });
        }));
    }
    g.set_margin_top(8);
    col.append(&g);
    win.push(&widgets::sub_page(&f("Plugins for {name}", &[("name", &d.name)]), "plugins", &sw, &[]));
}

fn fill(win: &Window, id: &str, col: &gtk::Box, title: &gtk::Label, sub: &gtk::Label) {
    while let Some(c) = col.first_child() {
        col.remove(&c);
    }
    let Some(d) = win.device(id) else {
        col.append(&widgets::text(t("This device is gone."), &["dim-label"]));
        return;
    };
    title.set_label(&d.name);
    let kind = crate::ui::window::kind_name(&d.kind);
    sub.set_label(&if d.addr.is_empty() { kind.to_string() } else { format!("{kind} · {}", d.addr) });
    sub.set_visible(true);

    // The device: icon, state, battery.
    let head = gtk::Box::builder().spacing(14).css_classes(["ctrl-card"]).margin_top(8).build();
    let tile = gtk::Image::from_icon_name(d.icon());
    tile.add_css_class("ctrl-tile-big");
    if d.connected {
        tile.add_css_class("ctrl-tile-accent");
    }
    head.append(&tile);
    let info = gtk::Box::new(gtk::Orientation::Vertical, 4);
    info.set_valign(gtk::Align::Center);
    info.append(&widgets::text(&d.name, &["heading"]));
    info.append(&widgets::text(&crate::ui::devices::subtitle(&d), &["dim-label"]));
    head.append(&info);
    col.append(&head);

    if !d.connected && d.paired {
        let note = widgets::text(&f("{name} isn't connected. Open KDE Connect on it, on the same network as this phone.", &[("name", &d.name)]), &["dim-label"]);
        note.set_margin_top(12);
        note.set_margin_start(16);
        col.append(&note);
    }

    // Pairing.
    if d.connected && !d.paired {
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).css_classes(["ctrl-card"]).margin_top(14).build();
        match d.pair {
            PairState::RequestedByPeer => {
                card.append(&widgets::text(&f("{name} wants to pair with this phone", &[("name", &d.name)]), &["heading"]));
                card.append(&widgets::text(t("Check that both screens show this key:"), &["dim-label"]));
                card.append(&widgets::pair_key(&d.key.clone().unwrap_or_default()));
                let row = gtk::Box::builder().spacing(10).homogeneous(true).build();
                let rej = widgets::secondary(t("Reject"));
                let acc = widgets::primary(t("Accept"));
                let (w, i) = (win.clone(), id.to_string());
                rej.connect_clicked(move |_| w.reject_pair(&i));
                let (w, i) = (win.clone(), id.to_string());
                acc.connect_clicked(move |_| w.accept_pair(&i));
                row.append(&rej);
                row.append(&acc);
                card.append(&row);
            }
            PairState::Requested => {
                card.append(&widgets::text(&f("Waiting for {name} to accept…", &[("name", &d.name)]), &["heading"]));
                card.append(&widgets::text(t("Check that both screens show this key:"), &["dim-label"]));
                card.append(&widgets::pair_key(&d.key.clone().unwrap_or_default()));
                let cancel = widgets::secondary(t("Cancel"));
                let (w, i) = (win.clone(), id.to_string());
                cancel.connect_clicked(move |_| w.reject_pair(&i));
                card.append(&cancel);
            }
            _ => {
                card.append(&widgets::text(t("Not paired"), &["heading"]));
                card.append(&widgets::text(&f("Pair to share files, notifications, the clipboard and media with {name}. You'll confirm the same key on both screens.", &[("name", &d.name)]), &["dim-label"]));
                let pair = widgets::primary(t("Pair"));
                let (w, i) = (win.clone(), id.to_string());
                pair.connect_clicked(move |_| w.request_pair(&i));
                card.append(&pair);
            }
        }
        col.append(&card);
    }

    if d.paired && d.connected {
        let acts = actions(win, id);
        if !acts.is_empty() {
            col.append(&section(t("Actions"), &[]));
            col.append(&widgets::grid(&acts, 3));
        }
    }

    if d.paired {
        col.append(&section(t("Device"), &[]));
        let list = widgets::list();
        let (w, i) = (win.clone(), id.to_string());
        list.append(&widgets::nav_row(t("Plugins"), Some(t("Choose what this device may do")), Some("application-x-addon-symbolic"), move || plugins_page(&w, &i)));
        let mine = crate::net::tls::fingerprint(&win.engine().identity.cert_der);
        let theirs = d.info.as_ref().map(|i| i.cert.clone()).or_else(|| devices::get(id).map(|k| k.cert_der())).map(|c| crate::net::tls::fingerprint(&c)).unwrap_or_default();
        let enc = widgets::row(Some("channel-secure-symbolic"), t("Encryption"), Some(&format!("{}\n{mine}\n{}\n{theirs}", t("This phone's SHA-256 fingerprint:"), f("{name}'s SHA-256 fingerprint:", &[("name", &d.name)]))));
        enc.set_subtitle_lines(0);
        enc.set_subtitle_selectable(true);
        list.append(&enc);
        let unpair = widgets::row(Some("edit-delete-symbolic"), t("Unpair"), Some(&f("{name} has to pair again to connect", &[("name", &d.name)])));
        unpair.set_activatable(true);
        unpair.add_css_class("error");
        let (w, i, n) = (win.clone(), id.to_string(), d.name.clone());
        unpair.connect_activated(move |_| {
            let (w2, i2) = (w.clone(), i.clone());
            widgets::confirm(w.widget(), &f("Unpair {name}?", &[("name", &n)]), Some(t("It won't be able to reach this phone until you pair again.")), t("Unpair"), true, move || {
                if w2.unpair(&i2) {
                    w2.pop();
                }
            });
        });
        list.append(&unpair);
        col.append(&list);
    }
}

pub fn open(win: &Window, id: &str) {
    let Some(d) = win.device(id) else { return };
    let (sw, col) = widgets::page_column();
    let (page, title, sub) = widgets::sub_page_with(&d.name, Some(crate::ui::window::kind_name(&d.kind)), "device", &sw, &[]);
    fill(win, id, &col, &title, &sub);
    let (w, i) = (win.clone(), id.to_string());
    let weak = col.downgrade();
    win.subscribe(&col, move |c| {
        let Some(col) = weak.upgrade() else { return false };
        if matches!(c, Changed::Device(x) if *x == i) {
            fill(&w, &i, &col, &title, &sub);
        }
        true
    });
    win.push(&page);
    if d.pair == PairState::RequestedByPeer {
        pair_dialog(win, id);
    }
}
