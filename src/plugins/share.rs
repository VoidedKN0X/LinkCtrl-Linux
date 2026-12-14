// SPDX-License-Identifier: GPL-3.0-only
//! Share: files (saved in Downloads/LinkCtrl, opened when the sender asked), text (put on the
//! clipboard) and links (opened, or offered in a notification) from paired devices; and sending
//! files, text and links to them.

use gtk::prelude::*;
use gtk::{gio, glib};
use serde_json::json;

use crate::i18n::{f, t};
use crate::net::{Packet, Payload};
use crate::ui::window::Window;

pub fn open_uri(win: &Window, uri: &str) {
    let launcher = gtk::UriLauncher::new(uri);
    let w = win.clone();
    launcher.launch(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        if r.is_err() {
            w.toast(t("No app on this phone opens that"));
        }
    });
}

pub fn receive(win: &Window, id: &str, p: Packet, payload: Option<Payload>) {
    let name = win.device(id).map(|d| d.name).unwrap_or_default();
    if let Some(Payload::File(path)) = payload {
        if p.bool("open") {
            open_uri(win, &gio::File::for_path(&path).uri());
        }
        return;
    }
    if let Some(text) = p.str("text") {
        super::clipboard::set(text);
        let n = gio::Notification::new(&f("Text from {name}", &[("name", &name)]));
        n.set_body(Some(&format!("{}\n{}", text.chars().take(300).collect::<String>(), t("Copied to the clipboard"))));
        if let Some(link) = crate::ui::widgets::first_link(text) {
            n.add_button_with_target_value(t("Open link"), "app.open-uri", Some(&link.to_variant()));
        }
        win.app().send_notification(Some(&format!("text-{id}")), &n);
        if win.active() {
            win.toast(&f("Text from {name} copied to the clipboard", &[("name", &name)]));
        }
        return;
    }
    if let Some(url) = p.str("url") {
        if !(url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") || url.starts_with("tel:") || url.starts_with("geo:")) {
            return;
        }
        if crate::data::prefs::load().open_urls {
            open_uri(win, url);
        } else {
            let n = gio::Notification::new(&f("Link from {name}", &[("name", &name)]));
            n.set_body(Some(url));
            n.set_default_action_and_target_value("app.open-uri", Some(&url.to_variant()));
            n.add_button_with_target_value(t("Open"), "app.open-uri", Some(&url.to_variant()));
            n.add_button_with_target_value(t("Copy"), "app.copy-text", Some(&glib::base64_encode(url.as_bytes()).to_variant()));
            win.app().send_notification(Some(&format!("url-{id}")), &n);
        }
    }
}

/// Sends text or a link: a link goes as a link (the other side opens it), anything else as text.
pub fn send_text(win: &Window, id: &str, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    let is_url = !text.contains(char::is_whitespace) && (text.starts_with("http://") || text.starts_with("https://"));
    let body = if is_url { json!({"url": text}) } else { json!({"text": text}) };
    let ok = win.send(id, Packet::new("kdeconnect.share.request", body));
    if ok {
        let name = win.device(id).map(|d| d.name).unwrap_or_default();
        win.toast(&f("Sent to {name}", &[("name", &name)]));
    }
    ok
}

/// Picks files and sends them.
pub fn pick_and_send(win: &Window, id: &str) {
    crate::ui::lock::expect_return();
    let d = gtk::FileDialog::builder().title(t("Send files")).modal(true).build();
    let (w, id) = (win.clone(), id.to_string());
    d.open_multiple(Some(win.widget()), gio::Cancellable::NONE, move |r| {
        let Ok(list) = r else { return };
        let files: Vec<std::path::PathBuf> = (0..list.n_items()).filter_map(|i| list.item(i).and_downcast::<gio::File>()).filter_map(|f| f.path()).collect();
        w.share_files(&id, files);
    });
}
