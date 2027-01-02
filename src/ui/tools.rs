// SPDX-License-Identifier: GPL-3.0-only
//! The other device's commands (KDE Connect's "Run command") and its audio outputs.

use adw::prelude::*;

use crate::i18n::{f, t};
use crate::plugins::{runcommand, volume};
use crate::ui::{slider, widgets};
use crate::ui::window::{Changed, Window};

pub fn commands(win: &Window, id: &str) {
    let Some(d) = win.device(id) else { return };
    let (sw, col) = widgets::page_column();
    let list = widgets::list();
    list.set_margin_top(8);
    col.append(&list);
    let note = widgets::text(&f("Commands are set up on {name}: in KDE Connect's settings, under Run command.", &[("name", &d.name)]), &["dim-label", "caption"]);
    note.set_margin_top(10);
    note.set_margin_start(16);
    col.append(&note);
    let setup = widgets::secondary(&f("Edit commands on {name}", &[("name", &d.name)]));
    setup.set_margin_top(14);
    {
        let (w, i) = (win.clone(), id.to_string());
        setup.connect_clicked(move |_| {
            runcommand::setup_remote(&w, &i);
            w.toast(t("The command settings opened on the other device"));
        });
    }
    col.append(&setup);
    let fill = {
        let (w, i, list) = (win.clone(), id.to_string(), list.clone());
        move || {
            list.remove_all();
            let cmds = w.i().commands.borrow().get(&i).cloned().unwrap_or_default();
            if cmds.is_empty() {
                list.append(&widgets::row(Some("utilities-terminal-symbolic"), t("No commands yet"), Some(t("Add some on the computer, then they show up here."))));
            }
            for c in cmds {
                let r = widgets::row(Some("system-run-symbolic"), &c.name, Some(&c.command));
                r.set_activatable(true);
                r.set_subtitle_lines(2);
                let (w2, i2) = (w.clone(), i.clone());
                r.connect_activated(move |_| runcommand::run_remote(&w2, &i2, &c));
                list.append(&r);
            }
        }
    };
    fill();
    runcommand::refresh(win, id);
    let (weak, i) = (list.downgrade(), id.to_string());
    win.subscribe(&list, move |c| {
        if weak.upgrade().is_none() {
            return false;
        }
        if matches!(c, Changed::Commands(x) if *x == i) {
            fill();
        }
        true
    });
    let (page, _, _) = widgets::sub_page_with(t("Run command"), Some(&d.name), "commands", &sw, &[]);
    win.push(&page);
}

struct SinkRow {
    name: String,
    scale: gtk::Scale,
    /// A finger is on the slider.
    down: std::rc::Rc<std::cell::Cell<bool>>,
    mute: gtk::ToggleButton,
    check: gtk::CheckButton,
}

pub fn volume(win: &Window, id: &str) {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    let Some(d) = win.device(id) else { return };
    let (sw, col) = widgets::page_column();
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 12);
    holder.set_margin_top(8);
    col.append(&holder);
    let rows: Rc<RefCell<Vec<SinkRow>>> = Rc::new(RefCell::new(vec![]));
    // When you last moved something here: the other device's echo doesn't move it back meanwhile.
    let touched = Rc::new(Cell::new(0i64));
    let updating = Rc::new(Cell::new(false));
    let fill = {
        let (w, i, holder, rows, touched, updating) = (win.clone(), id.to_string(), holder.clone(), rows.clone(), touched.clone(), updating.clone());
        move || {
            let sinks = w.i().sinks.borrow().get(&i).cloned().unwrap_or_default();
            let same = rows.borrow().iter().map(|r| r.name.clone()).collect::<Vec<_>>() == sinks.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
            if same && !sinks.is_empty() {
                if gtk::glib::monotonic_time() - touched.get() < 800_000 || rows.borrow().iter().any(|r| r.down.get()) {
                    return;
                }
                updating.set(true);
                for (r, s) in rows.borrow().iter().zip(sinks.iter()) {
                    r.scale.set_value(s.volume as f64);
                    r.mute.set_active(s.muted);
                    r.check.set_active(s.enabled);
                }
                updating.set(false);
                return;
            }
            while let Some(c) = holder.first_child() {
                holder.remove(&c);
            }
            rows.borrow_mut().clear();
            if sinks.is_empty() {
                let l = widgets::list();
                l.append(&widgets::row(Some("audio-volume-muted-symbolic"), t("No audio outputs"), Some(t("The other device hasn't listed any yet."))));
                holder.append(&l);
            }
            let mut group: Option<gtk::CheckButton> = None;
            for s in sinks {
                let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["ctrl-card"]).build();
                let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let check = gtk::CheckButton::builder().active(s.enabled).tooltip_text(t("Use this output")).build();
                if let Some(g) = &group {
                    check.set_group(Some(g));
                } else {
                    group = Some(check.clone());
                }
                {
                    let (w2, i2, n, touched, updating) = (w.clone(), i.clone(), s.name.clone(), touched.clone(), updating.clone());
                    check.connect_toggled(move |b| {
                        if b.is_active() && !updating.get() {
                            touched.set(gtk::glib::monotonic_time());
                            volume::set_default(&w2, &i2, &n);
                        }
                    });
                }
                top.append(&check);
                top.append(&gtk::Label::builder().label(if s.description.is_empty() { &s.name } else { &s.description }).xalign(0.0).hexpand(true).wrap(true).css_classes(["heading"]).build());
                let mute = gtk::ToggleButton::builder().icon_name(if s.muted { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" }).active(s.muted).tooltip_text(t("Mute")).css_classes(["circular", "flat"]).build();
                {
                    let (w2, i2, n, touched, updating) = (w.clone(), i.clone(), s.name.clone(), touched.clone(), updating.clone());
                    mute.connect_toggled(move |b| {
                        b.set_icon_name(if b.is_active() { "audio-volume-muted-symbolic" } else { "audio-volume-high-symbolic" });
                        if !updating.get() {
                            touched.set(gtk::glib::monotonic_time());
                            volume::set_muted(&w2, &i2, &n, b.is_active());
                        }
                    });
                }
                top.append(&mute);
                card.append(&top);
                let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, s.max.max(1) as f64, (s.max.max(100) / 100) as f64);
                scale.set_value(s.volume as f64);
                scale.set_draw_value(false);
                let down = {
                    let (w2, i2, n, touched) = (w.clone(), i.clone(), s.name.clone(), touched.clone());
                    slider::sends(&scale, move |v| {
                        touched.set(gtk::glib::monotonic_time());
                        volume::set_volume(&w2, &i2, &n, v as i64);
                    })
                };
                card.append(&scale);
                holder.append(&card);
                rows.borrow_mut().push(SinkRow { name: s.name.clone(), scale, down, mute, check });
            }
        }
    };
    fill();
    volume::refresh(win, id);
    let (weak, i) = (holder.downgrade(), id.to_string());
    win.subscribe(&holder, move |c| {
        if weak.upgrade().is_none() {
            return false;
        }
        if matches!(c, Changed::Volume(x) if *x == i) {
            fill();
        }
        true
    });
    let (page, _, _) = widgets::sub_page_with(t("Volume"), Some(&d.name), "volume", &sw, &[]);
    win.push(&page);
}
