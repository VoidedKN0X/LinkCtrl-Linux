// SPDX-License-Identifier: GPL-3.0-only
//! Remote input: the phone as the computer's touchpad and keyboard (KDE Connect's mousepad
//! packets), and the presenter: next/previous slide, start and stop the slideshow, and a laser
//! pointer you drag across the screen.
//!
//! Touchpad: move with one finger, tap to click, tap with two fingers for the right button and
//! three for the middle one, scroll with two fingers, hold to drag.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gdk, glib};
use serde_json::{Value, json};

use crate::data::prefs;
use crate::i18n::t;
use crate::net::Packet;
use crate::ui::widgets;
use crate::ui::window::Window;

const MOUSEPAD: &str = "kdeconnect.mousepad.request";

#[derive(Default)]
struct Touch {
    points: HashMap<u64, (f64, f64)>,
    max_points: usize,
    moved: f64,
    started: i64,
    holding: bool,
    pending: (f64, f64),
    scroll: f64,
    flush: Option<glib::SourceId>,
    hold_timer: Option<glib::SourceId>,
}

fn send(win: &Window, id: &str, body: Value) {
    win.send(id, Packet::new(MOUSEPAD, body));
}

fn modifiers(mods: &Rc<RefCell<[bool; 4]>>, mut body: Value) -> Value {
    let m = *mods.borrow();
    for (i, k) in ["ctrl", "alt", "shift", "super"].iter().enumerate() {
        if m[i] {
            body[*k] = json!(true);
        }
    }
    body
}

/// Sends a finger's movement: the laser pointer's, or the mouse pointer's and the wheel's.
fn moved(w: &Window, id: &str, presenter: bool, (dx, dy): (f64, f64), scroll: f64) {
    if presenter {
        if dx != 0.0 || dy != 0.0 {
            w.send(id, Packet::new("kdeconnect.presenter", json!({"dx": dx / 400.0, "dy": dy / 400.0})));
        }
        return;
    }
    if dx != 0.0 || dy != 0.0 {
        send(w, id, json!({"dx": dx, "dy": dy}));
    }
    if scroll.abs() > 0.5 {
        send(w, id, json!({"scroll": true, "dx": 0.0, "dy": scroll}));
    }
}

/// The touch surface: raw touches (and the mouse, for testing on a computer).
fn surface(win: &Window, id: &str, presenter: bool) -> gtk::Box {
    let pad = gtk::Box::builder().vexpand(true).hexpand(true).css_classes(["touchpad"]).build();
    let hint = gtk::Label::builder()
        .label(if presenter { t("Drag here to move the pointer") } else { t("Move with one finger · tap to click · two fingers to scroll or right-click · hold to drag") })
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["dim-label"])
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .hexpand(true)
        .margin_start(24)
        .margin_end(24)
        .build();
    // (Not a word less room for the page because of the hint, and no touch taken from the pad.)
    let sc = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vscrollbar_policy(gtk::PolicyType::External).propagate_natural_height(true).valign(gtk::Align::Center).can_target(false).child(&hint).build();
    pad.append(&sc);
    crate::ui::room::only_with(win.widget(), &sc);
    let st = Rc::new(RefCell::new(Touch::default()));
    let legacy = gtk::EventControllerLegacy::new();
    let (w, id) = (win.clone(), id.to_string());
    let speed = prefs::load().touchpad_speed;
    let reverse = prefs::load().touchpad_scroll_reverse;
    legacy.connect_event(move |_, ev| {
        let Some((x, y)) = ev.position() else { return glib::Propagation::Proceed };
        let is_touch = matches!(ev.event_type(), gdk::EventType::TouchBegin | gdk::EventType::TouchUpdate | gdk::EventType::TouchEnd | gdk::EventType::TouchCancel);
        // Touches are told apart by their sequence; the mouse (for testing on a computer) is one "touch".
        let seq = if is_touch {
            use glib::translate::ToGlibPtr;
            let raw: *mut gdk::ffi::GdkEvent = ev.to_glib_none().0;
            unsafe { gdk::ffi::gdk_event_get_event_sequence(raw) as usize as u64 }
        } else {
            0
        };
        let kind = ev.event_type();
        let (begin, update, end) = match kind {
            gdk::EventType::TouchBegin | gdk::EventType::ButtonPress => (true, false, false),
            gdk::EventType::TouchUpdate => (false, true, false),
            gdk::EventType::MotionNotify => (false, ev.modifier_state().contains(gdk::ModifierType::BUTTON1_MASK), false),
            gdk::EventType::TouchEnd | gdk::EventType::TouchCancel | gdk::EventType::ButtonRelease => (false, false, true),
            _ => return glib::Propagation::Proceed,
        };
        let mut s = st.borrow_mut();
        if begin {
            if s.points.is_empty() {
                s.max_points = 0;
                s.moved = 0.0;
                s.started = glib::monotonic_time();
                if !presenter {
                    // Hold still for half a second: press the button and drag.
                    let (w, id, st2) = (w.clone(), id.clone(), st.clone());
                    s.hold_timer = Some(glib::timeout_add_local_once(Duration::from_millis(500), move || {
                        let mut s = st2.borrow_mut();
                        s.hold_timer = None;
                        if s.points.len() == 1 && s.moved < 8.0 {
                            s.holding = true;
                            send(&w, &id, json!({"singlehold": true}));
                            crate::app::haptic(crate::haptic::FIRM);
                        }
                    }));
                }
            }
            s.points.insert(seq, (x, y));
            s.max_points = s.max_points.max(s.points.len());
            return glib::Propagation::Stop;
        }
        if update {
            let Some(&(ox, oy)) = s.points.get(&seq) else { return glib::Propagation::Stop };
            s.points.insert(seq, (x, y));
            let (dx, dy) = (x - ox, y - oy);
            s.moved += dx.abs() + dy.abs();
            let n = s.points.len();
            if n >= 2 {
                // Two fingers: scroll by their average movement.
                s.scroll += dy / n as f64;
            } else {
                s.pending.0 += dx * speed;
                s.pending.1 += dy * speed;
            }
            if s.flush.is_none() {
                // Send the movement at most 60 times a second.
                let (w, id, st2) = (w.clone(), id.clone(), st.clone());
                s.flush = Some(glib::timeout_add_local_once(Duration::from_millis(16), move || {
                    let mut s = st2.borrow_mut();
                    s.flush = None;
                    let (dx, dy) = std::mem::take(&mut s.pending);
                    let sc = std::mem::take(&mut s.scroll);
                    drop(s);
                    moved(&w, &id, presenter, (dx, dy), if reverse { -sc } else { sc });
                }));
            }
            return glib::Propagation::Stop;
        }
        if end {
            s.points.remove(&seq);
            if !s.points.is_empty() {
                return glib::Propagation::Stop;
            }
            if let Some(t) = s.hold_timer.take() {
                t.remove();
            }
            // What the timer still had to send: before the button's release, or the drop lands beside; and not at all once the
            // laser pointer is out, or it lights again.
            if presenter || s.holding {
                if let Some(t) = s.flush.take() {
                    t.remove();
                    let (d, sc) = (std::mem::take(&mut s.pending), std::mem::take(&mut s.scroll));
                    if !presenter {
                        moved(&w, &id, false, d, if reverse { -sc } else { sc });
                    }
                }
            }
            if presenter {
                drop(s);
                w.send(&id, Packet::new("kdeconnect.presenter", json!({"stop": true})));
                return glib::Propagation::Stop;
            }
            if s.holding {
                s.holding = false;
                drop(s);
                send(&w, &id, json!({"singlerelease": true}));
                return glib::Propagation::Stop;
            }
            let quick = glib::monotonic_time() - s.started < 300_000;
            if quick && s.moved < 12.0 {
                let what = match s.max_points {
                    1 => "singleclick",
                    2 => "rightclick",
                    _ => "middleclick",
                };
                drop(s);
                send(&w, &id, json!({ what: true }));
            }
        }
        glib::Propagation::Stop
    });
    pad.add_controller(legacy);
    pad
}

/// Typing: what you type in the field goes to the computer key by key.
fn keyboard(win: &Window, id: &str) -> gtk::Box {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let mods: Rc<RefCell<[bool; 4]>> = Rc::new(RefCell::new([false; 4]));
    let entry = gtk::Entry::builder().placeholder_text(t("Type on the computer")).hexpand(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(t("Type here to type on the computer"))]);
    crate::ui::hint::fits(&entry);
    let last = Rc::new(RefCell::new(String::new()));
    let busy = Rc::new(Cell::new(false));
    {
        let (w, id, last, busy, mods) = (win.clone(), id.to_string(), last.clone(), busy.clone(), mods.clone());
        entry.connect_changed(move |e| {
            if busy.get() {
                return;
            }
            let now = e.text().to_string();
            let old = last.replace(now.clone());
            let common = old.chars().zip(now.chars()).take_while(|(a, b)| a == b).count();
            for _ in common..old.chars().count() {
                send(&w, &id, modifiers(&mods, json!({"specialKey": 1})));
            }
            for c in now.chars().skip(common) {
                send(&w, &id, modifiers(&mods, json!({"key": c.to_string()})));
            }
            // Keep the field short.
            if now.chars().count() > 40 {
                busy.set(true);
                e.set_text("");
                last.replace(String::new());
                busy.set(false);
            }
        });
    }
    {
        let (w, id, last, busy, mods) = (win.clone(), id.to_string(), last.clone(), busy.clone(), mods.clone());
        entry.connect_activate(move |e| {
            send(&w, &id, modifiers(&mods, json!({"specialKey": 12})));
            busy.set(true);
            e.set_text("");
            last.replace(String::new());
            busy.set(false);
        });
    }
    // Backspace on an empty field still deletes on the computer.
    let keys = gtk::EventControllerKey::new();
    {
        let (w, id, mods) = (win.clone(), id.to_string(), mods.clone());
        let e2 = entry.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::BackSpace && e2.text().is_empty() {
                send(&w, &id, modifiers(&mods, json!({"specialKey": 1})));
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    entry.add_controller(keys);
    col.append(&entry);
    // Keys the on-screen keyboard doesn't have, and modifiers for the next key: rows of six.
    let key = |label: &str, code: i64| {
        let b = gtk::Button::builder().label(label).css_classes(["key"]).hexpand(true).build();
        let (w, id, mods) = (win.clone(), id.to_string(), mods.clone());
        b.connect_clicked(move |_| {
            send(&w, &id, modifiers(&mods, json!({"specialKey": code})));
            crate::app::haptic(crate::haptic::TOUCH);
        });
        b.upcast::<gtk::Widget>()
    };
    let row = |items: Vec<gtk::Widget>| {
        // Six keys a row fit beside each other at 1.25 text too (no room to spare at 372 px); in larger text the second
        // half stands below the first.
        let r = gtk::Box::builder().spacing(4).homogeneous(true).build();
        for part in items.chunks(items.len() / 2) {
            let half = gtk::Box::builder().spacing(4).homogeneous(true).build();
            for i in part {
                half.append(i);
            }
            r.append(&half);
        }
        crate::ui::fit::row(&r);
        r
    };
    col.append(&row(vec![key("Esc", 14), key("Tab", 2), key("←", 4), key("↑", 5), key("↓", 7), key("→", 6)]));
    col.append(&row(vec![key("⌫", 1), key("⏎", 12), key("Home", 10), key("End", 11), key("PgUp", 8), key("PgDn", 9)]));
    let mut toggles = vec![];
    for (i, label) in ["Ctrl", "Alt", "Shift", "Super"].iter().enumerate() {
        let b = gtk::ToggleButton::builder().label(*label).css_classes(["key"]).hexpand(true).build();
        let mods = mods.clone();
        b.connect_toggled(move |b| mods.borrow_mut()[i] = b.is_active());
        toggles.push(b.upcast::<gtk::Widget>());
    }
    col.append(&row(toggles));
    col
}

fn presenter_buttons(win: &Window, id: &str) -> gtk::Box {
    let col = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let big = gtk::Box::builder().spacing(10).homogeneous(true).build();
    let prev = widgets::pick("go-previous-symbolic", t("Previous"));
    let next = widgets::pick("go-next-symbolic", t("Next"));
    let (w, i) = (win.clone(), id.to_string());
    prev.connect_clicked(move |_| {
        send(&w, &i, json!({"specialKey": 8}));
        crate::app::haptic(crate::haptic::FIRM);
    });
    let (w, i) = (win.clone(), id.to_string());
    next.connect_clicked(move |_| {
        send(&w, &i, json!({"specialKey": 9}));
        crate::app::haptic(crate::haptic::FIRM);
    });
    big.append(&prev);
    big.append(&next);
    col.append(&big);
    let pairs = [0, 1].map(|_| gtk::Box::builder().spacing(10).homogeneous(true).build());
    for (n, (label, body)) in [(t("Start"), json!({"specialKey": 25})), (t("Stop"), json!({"specialKey": 14})), (t("Zoom in"), json!({"key": "+", "ctrl": true})), (t("Zoom out"), json!({"key": "-", "ctrl": true}))].into_iter().enumerate() {
        let b = gtk::Button::builder().label(label).css_classes(["outline-button"]).build();
        let (w, i) = (win.clone(), id.to_string());
        b.connect_clicked(move |_| send(&w, &i, body.clone()));
        pairs[n / 2].append(&b);
    }
    for r in [&big, &pairs[0], &pairs[1]] {
        crate::ui::fit::row(r);
    }
    for r in &pairs {
        col.append(r);
    }
    col
}

/// The pad and its keys: one above the other, or, on a phone on its side, next to each other, where the keys scroll. (Only
/// the direction of one box changes, so the field keeps the cursor.) `sub`: the line below the title, whose room it takes there.
fn beside(win: &Window, col: &gtk::Box, pad: &gtk::Box, sub: &gtk::Label) {
    // (All of it at once at 480 px, not only while the keyboard is open: a window that asks for more than it gets stays too high.)
    let turn = |col: &gtk::Box, pad: &gtk::Box, sub: &gtk::Label, w: i32, h: i32| {
        let side = w > h && h < 480;
        sub.set_visible(!side);
        col.set_margin_top(if side { 0 } else { 8 });
        col.set_margin_bottom(if side { 8 } else { 20 });
        col.set_orientation(if side { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical });
        col.set_homogeneous(side);
        if side { pad.add_css_class("low") } else { pad.remove_css_class("low") }
        // (Side by side the keys ask for no width of their own: large text needs more than the phone upright has, and turned back
        // the window kept that width, with the keys past the edge.)
        for sc in col.observe_children().iter::<glib::Object>().flatten().filter_map(|c| c.downcast::<gtk::ScrolledWindow>().ok()) {
            sc.set_hscrollbar_policy(if side { gtk::PolicyType::External } else { gtk::PolicyType::Never });
        }
    };
    let win = win.widget();
    turn(col, pad, sub, win.width(), win.height());
    let Some(s) = win.surface() else { return };
    let (c, p, u, id) = (col.downgrade(), pad.downgrade(), sub.downgrade(), Rc::new(Cell::new(None::<glib::SignalHandlerId>)));
    let own = id.clone();
    id.set(Some(s.connect_layout(move |s, w, h| {
        if c.upgrade().is_none() {
            // (The page is closed.)
            if let Some(id) = own.take() {
                s.disconnect(id);
            }
            return;
        }
        let (c, p, u) = (c.clone(), p.clone(), u.clone());
        glib::idle_add_local_once(move || {
            if let (Some(c), Some(p), Some(u)) = (c.upgrade(), p.upgrade(), u.upgrade()) {
                turn(&c, &p, &u, w, h);
            }
        });
    })));
}

pub fn open(win: &Window, id: &str, presenter: bool) {
    let Some(d) = win.device(id) else { return };
    let col = gtk::Box::builder().spacing(12).margin_start(20).margin_end(20).margin_bottom(20).margin_top(8).build();
    let scrolls = |w: &gtk::Box| gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).child(w).build();
    let pad = surface(win, id, presenter);
    if presenter {
        col.append(&scrolls(&presenter_buttons(win, id)));
        col.append(&pad);
    } else {
        col.append(&pad);
        let keys = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let buttons = gtk::Box::builder().spacing(10).homogeneous(true).build();
        for (label, what) in [(t("Left"), "singleclick"), (t("Middle"), "middleclick"), (t("Right"), "rightclick")] {
            let b = gtk::Button::builder().label(label).css_classes(["key", "mouse-button"]).build();
            if let Some(l) = b.child().and_downcast::<gtk::Label>() {
                widgets::small_word(&l);
            }
            let (w, i) = (win.clone(), id.to_string());
            b.connect_clicked(move |_| send(&w, &i, json!({ what: true })));
            buttons.append(&b);
        }
        keys.append(&buttons);
        keys.append(&keyboard(win, id));
        col.append(&scrolls(&keys));
    }
    let title = if presenter { t("Presenter") } else { t("Touchpad") };
    let (page, _, sub) = widgets::sub_page_with(title, Some(&d.name), if presenter { "presenter" } else { "touchpad" }, &col, &[]);
    beside(win, &col, &pad, &sub);
    win.push(&page);
}
