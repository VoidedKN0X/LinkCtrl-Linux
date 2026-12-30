// SPDX-License-Identifier: GPL-3.0-only
//! You: this phone as your devices know it (name, device ID, certificate), what's paired, where
//! received files go, and About.

use adw::prelude::*;

use crate::data::devices;
use crate::i18n::{f, p, t};
use crate::ui::widgets;
use crate::ui::window::Window;

const SPONSOR_URL: &str = "https://github.com/sponsors/VoidedKN0X";
const REPO_URL: &str = "https://github.com/VoidedKN0X/LinkCtrl-Linux";
const ISSUES_URL: &str = "https://github.com/VoidedKN0X/LinkCtrl-Linux/issues";

fn stat(value: &str, label: &str) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 2);
    b.set_hexpand(true);
    b.append(&gtk::Label::builder().label(value).xalign(0.0).css_classes(["stat-value", "numeric"]).build());
    b.append(&gtk::Label::builder().label(label).xalign(0.0).wrap(true).css_classes(["dim-label", "caption"]).build());
    b
}

pub fn open(win: &Window) {
    let (sw, col) = widgets::page_column();
    let e = win.engine();
    let c = e.config();

    let hero = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).css_classes(["ctrl-card"]).margin_top(8).build();
    hero.append(&gtk::Label::builder().label(t("This phone")).xalign(0.0).css_classes(["ctrl-label"]).build());
    hero.append(&gtk::Label::builder().label(&c.name).xalign(0.0).wrap(true).css_classes(["ctrl-alias"]).build());
    hero.append(&gtk::Label::builder().label(f("Device ID {id}", &[("id", &e.device_id())])).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::Char).css_classes(["ctrl-meta"]).build());
    col.append(&hero);

    let known = devices::list();
    let stats = gtk::Box::builder().spacing(12).css_classes(["ctrl-card"]).margin_top(14).build();
    stats.append(&stat(&known.len().to_string(), &p("paired device", "paired devices", known.len() as i64, &[])));
    stats.append(&stat(&win.reachable().len().to_string(), t("connected now")));
    let received = win.i().transfers.borrow().values().filter(|t| t.incoming && t.state == crate::net::TransferState::Done).count();
    stats.append(&stat(&received.to_string(), t("files received since start")));
    crate::ui::fit::row(&stats);
    col.append(&stats);

    let g = widgets::group(Some(t("Your phone")), Some(t("Everything stays between this phone and the devices you paired. Paired devices know this phone by its certificate.")));
    g.set_margin_top(14);
    let w = win.clone();
    let dir = c.download_dir.clone();
    g.add(&widgets::nav_row(t("Received files"), Some(&dir.display().to_string()), Some("folder-download-symbolic"), move || {
        let _ = std::fs::create_dir_all(&dir);
        crate::plugins::share::open_uri(&w, &gtk::gio::File::for_path(&dir).uri());
    }));
    let fp = widgets::row(Some("channel-secure-symbolic"), t("Certificate fingerprint (SHA-256)"), Some(&if e.held() { t("This phone's keyring isn't answering, so it can't be read now").to_string() } else { crate::net::tls::fingerprint(&e.identity.cert_der) }));
    fp.set_subtitle_lines(0);
    fp.set_subtitle_selectable(true);
    g.add(&fp);
    if !win.i().identity_saved.get() {
        g.add(&widgets::row(Some("dialog-warning-symbolic"), t("The keyring isn't available"), Some(t("This phone gets a new identity every time LinkCtrl starts, so paired devices have to pair again."))));
    }
    col.append(&g);

    let g = widgets::group(Some(t("About")), None);
    g.set_margin_top(14);
    for (title, sub, icon, url) in [
        (t("Report a bug"), t("Found a problem or have an idea? Open an issue on GitHub"), "dialog-warning-symbolic", ISSUES_URL),
        (t("Source code"), "github.com/VoidedKN0X/LinkCtrl-Linux", "text-x-generic-symbolic", REPO_URL),
        (t("Licence"), t("GNU General Public License v3.0"), "text-editor-symbolic", "https://www.gnu.org/licenses/gpl-3.0.html"),
    ] {
        let w = win.clone();
        g.add(&widgets::nav_row(title, Some(sub), Some(icon), move || widgets::open_url(&w, url)));
    }
    g.add(&widgets::row(Some("dialog-information-symbolic"), t("Not affiliated with KDE"), Some(t("LinkCtrl speaks the KDE Connect protocol (version 8), so it works with KDE Connect, GSConnect, Valent and the KDE Connect apps. It isn't made by or affiliated with KDE."))));
    col.append(&g);

    let w = win.clone();
    let support = widgets::primary(t("Support LinkCtrl"));
    support.set_margin_top(16);
    support.connect_clicked(move |_| widgets::open_url(&w, SPONSOR_URL));
    col.append(&support);
    let sub = gtk::Label::builder().label(t("LinkCtrl is free and open source. Sponsor development on GitHub")).wrap(true).justify(gtk::Justification::Center).css_classes(["dim-label", "caption"]).margin_top(8).build();
    col.append(&sub);
    for s in [f("LinkCtrl {a0} · VKNXWorks", &[("a0", &env!("CARGO_PKG_VERSION"))]).to_uppercase(), t("KDE CONNECT · PROTOCOL 8 · TELEMETRY-FREE · AARCH64").to_string()] {
        col.append(&gtk::Label::builder().label(s).wrap(true).justify(gtk::Justification::Center).css_classes(["ctrl-label"]).margin_top(10).build());
    }
    let (page, _, _) = widgets::sub_page_with(t("You"), None, "you", &sw, &[]);
    win.push(&page);
}
