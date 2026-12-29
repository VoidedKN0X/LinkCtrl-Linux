// SPDX-License-Identifier: GPL-3.0-only
//! "Share to LinkCtrl" (`linkctrl --share FILE…`, other apps' share and "Open with" menus):
//! pick the paired device that gets the files.

use std::path::PathBuf;

use adw::prelude::*;

use crate::i18n::{p, t};
use crate::ui::widgets;
use crate::ui::window::Window;

thread_local! {
    static WAITING: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The files that were handed over while LinkCtrl was locked.
pub fn waiting() -> Vec<PathBuf> {
    WAITING.with(|w| w.take())
}

pub fn open(win: &Window, files: Vec<PathBuf>) {
    // (Which can lock it, after a long absence.)
    win.present();
    if win.locked() {
        WAITING.with(|w| w.replace(files));
        crate::ui::lock::open_after_unlock("share");
        return;
    }
    let targets: Vec<_> = win.reachable().into_iter().filter(|d| d.can("kdeconnect.share.request")).collect();
    if targets.is_empty() {
        win.toast(t("No paired device is connected to send to"));
        return;
    }
    let names: Vec<String> = files.iter().take(3).filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string())).collect();
    let body = if files.is_empty() { String::new() } else { format!("{}{}", names.join(", "), if files.len() > 3 { "…" } else { "" }) };
    let d = adw::AlertDialog::new(Some(&p("Send {n} file to", "Send {n} files to", files.len() as i64, &[])), Some(&body));
    let list = widgets::list();
    for dev in targets {
        let r = widgets::row(Some(dev.icon()), &dev.name, Some(t("Connected")));
        r.set_activatable(true);
        let (w, id, files, d2) = (win.clone(), dev.id.clone(), files.clone(), d.clone());
        r.connect_activated(move |_| {
            d2.close();
            if files.is_empty() {
                crate::plugins::share::pick_and_send(&w, &id);
            } else {
                w.share_files(&id, files.clone());
            }
        });
        list.append(&r);
    }
    d.set_extra_child(Some(&list));
    d.add_response("cancel", t("Cancel"));
    d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
    d.present(Some(win.widget()));
}
