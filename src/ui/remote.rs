// SPDX-License-Identifier: GPL-3.0-only
//! Remote: the paired computer's media (player, album art, title, seek, play/pause, volume) and
//! one tap to the touchpad, presenter, commands and volume. With several devices connected, pills
//! at the top choose which one.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib};

use crate::i18n::t;
use crate::plugins::{self, mpris};
use crate::ui::slider;
use crate::ui::widgets::{self, section};
use crate::ui::window::{Changed, Window};

fn mmss(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The device the tab controls: the chosen one while it's connected, else the first connected one.
pub fn target(win: &Window) -> Option<String> {
    let reach = win.reachable();
    let sel = win.i().selected.borrow().clone();
    if let Some(s) = sel.filter(|s| reach.iter().any(|d| d.id == *s)) {
        return Some(s);
    }
    let first = reach.iter().find(|d| d.can("kdeconnect.mpris.request")).or(reach.first()).map(|d| d.id.clone());
    win.i().selected.replace(first.clone());
    first
}

struct Media {
    root: gtk::Box,
    player: gtk::DropDown,
    players: RefCell<Vec<String>>,
    art: gtk::Picture,
    art_fallback: gtk::Image,
    title: gtk::Label,
    artist: gtk::Label,
    pos: gtk::Scale,
    pos_label: gtk::Label,
    len_label: gtk::Label,
    play: gtk::Button,
    prev: gtk::Button,
    next: gtk::Button,
    volume: gtk::Scale,
    empty: gtk::Label,
    body: gtk::Box,
    updating: std::cell::Cell<bool>,
    /// Whether a finger is on the place in the song, and on the volume: they don't move by themselves then.
    fingers: RefCell<Vec<Rc<std::cell::Cell<bool>>>>,
    art_url: RefCell<String>,
}

fn media_card(win: &Window) -> Rc<Media> {
    let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).css_classes(["ctrl-card"]).build();
    let player = gtk::DropDown::from_strings(&[]);
    player.set_hexpand(true);
    root.append(&player);
    let empty = widgets::text(t("Nothing is playing there. Start music or a video on the computer."), &["dim-label"]);
    root.append(&empty);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let art = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).width_request(180).height_request(180).halign(gtk::Align::Center).css_classes(["album-art"]).build();
    let art_fallback = gtk::Image::from_icon_name("audio-x-generic-symbolic");
    art_fallback.add_css_class("album-art-empty");
    art_fallback.set_halign(gtk::Align::Center);
    body.append(&art);
    body.append(&art_fallback);
    let title = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["title-3"]).build();
    let artist = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).css_classes(["dim-label"]).build();
    body.append(&title);
    body.append(&artist);
    let pos = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 1000.0);
    pos.set_draw_value(false);
    body.append(&pos);
    let times = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let pos_label = gtk::Label::builder().css_classes(["ctrl-meta", "numeric"]).hexpand(true).xalign(0.0).build();
    let len_label = gtk::Label::builder().css_classes(["ctrl-meta", "numeric"]).xalign(1.0).build();
    times.append(&pos_label);
    times.append(&len_label);
    body.append(&times);
    let ctl = gtk::Box::builder().spacing(18).halign(gtk::Align::Center).build();
    let prev = gtk::Button::builder().icon_name("media-skip-backward-symbolic").tooltip_text(t("Previous")).css_classes(["circular", "media-button"]).build();
    let play = gtk::Button::builder().icon_name("media-playback-start-symbolic").tooltip_text(t("Play or pause")).css_classes(["circular", "media-play"]).build();
    let next = gtk::Button::builder().icon_name("media-skip-forward-symbolic").tooltip_text(t("Next")).css_classes(["circular", "media-button"]).build();
    ctl.append(&prev);
    ctl.append(&play);
    ctl.append(&next);
    body.append(&ctl);
    let vol = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    vol.append(&gtk::Image::from_icon_name("audio-volume-low-symbolic"));
    let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    volume.set_hexpand(true);
    volume.set_draw_value(false);
    vol.append(&volume);
    vol.append(&gtk::Image::from_icon_name("audio-volume-high-symbolic"));
    body.append(&vol);
    root.append(&body);
    let m = Rc::new(Media { root, player, players: RefCell::new(vec![]), art, art_fallback, title, artist, pos, pos_label, len_label, play, prev, next, volume, empty, body, updating: std::cell::Cell::new(false), fingers: RefCell::default(), art_url: RefCell::new(String::new()) });
    let with_target = |win: &Window, f: Box<dyn Fn(&Window, &str)>| {
        let w = win.clone();
        move || {
            if let Some(id) = target(&w) {
                f(&w, &id)
            }
        }
    };
    let go = with_target(win, Box::new(|w, id| mpris::action(w, id, "PlayPause")));
    m.play.connect_clicked(move |_| go());
    let go = with_target(win, Box::new(|w, id| mpris::action(w, id, "Previous")));
    m.prev.connect_clicked(move |_| go());
    let go = with_target(win, Box::new(|w, id| mpris::action(w, id, "Next")));
    m.next.connect_clicked(move |_| go());
    {
        let w = win.clone();
        let down = slider::sends(&m.pos, move |v| {
            if let Some(id) = target(&w) {
                mpris::set_position(&w, &id, v as i64);
            }
        });
        m.fingers.borrow_mut().push(down);
    }
    {
        let w = win.clone();
        let down = slider::sends(&m.volume, move |v| {
            if let Some(id) = target(&w) {
                mpris::set_volume(&w, &id, v as i64);
            }
        });
        m.fingers.borrow_mut().push(down);
    }
    {
        let (w, m2) = (win.clone(), m.clone());
        m.player.connect_selected_notify(move |dd| {
            if m2.updating.get() {
                return;
            }
            let name = m2.players.borrow().get(dd.selected() as usize).cloned();
            if let (Some(id), Some(name)) = (target(&w), name) {
                mpris::choose(&w, &id, &name);
            }
        });
    }
    m
}

fn update_media(win: &Window, m: &Media) {
    let Some(id) = target(win) else { return };
    let media = win.i().media.borrow().get(&id).cloned().unwrap_or_default();
    m.updating.set(true);
    if *m.players.borrow() != media.players {
        let model = gtk::StringList::new(&media.players.iter().map(String::as_str).collect::<Vec<_>>());
        m.player.set_model(Some(&model));
        m.players.replace(media.players.clone());
    }
    if let Some(i) = media.players.iter().position(|p| *p == media.current) {
        m.player.set_selected(i as u32);
    }
    m.player.set_visible(media.players.len() > 1);
    let pl = media.player().cloned();
    m.empty.set_visible(pl.is_none());
    m.body.set_visible(pl.is_some());
    if let Some(p) = pl {
        m.title.set_label(if p.title.is_empty() { &media.current } else { &p.title });
        let sub: Vec<&str> = [p.artist.as_str(), p.album.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        m.artist.set_label(&sub.join(" · "));
        m.artist.set_visible(!sub.is_empty());
        m.play.set_icon_name(if p.playing { "media-playback-pause-symbolic" } else { "media-playback-start-symbolic" });
        m.prev.set_sensitive(p.can_prev);
        m.next.set_sensitive(p.can_next);
        m.play.set_sensitive(p.can_play || p.can_pause);
        let len = p.length.max(1) as f64;
        let held = m.fingers.borrow().iter().any(|f| f.get());
        if !held {
            m.pos.set_range(0.0, len);
            m.pos.set_value(p.position_now() as f64);
        }
        m.pos.set_sensitive(p.can_seek && p.length > 0);
        m.pos_label.set_label(&mmss(p.position_now()));
        m.len_label.set_label(&if p.length > 0 { mmss(p.length) } else { String::new() });
        if !held {
            m.volume.set_value(p.volume as f64);
        }
        if *m.art_url.borrow() != p.art_url || (p.art.is_some() && m.art.paintable().is_none()) {
            m.art_url.replace(p.art_url.clone());
            let tex = p.art.as_ref().filter(|b| crate::picsize::sent_opens(b)).and_then(|b| gdk::Texture::from_bytes(b).ok());
            m.art.set_paintable(tex.as_ref());
        }
        let has_art = m.art.paintable().is_some();
        m.art.set_visible(has_art);
        m.art_fallback.set_visible(!has_art);
    }
    m.updating.set(false);
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();
    let title = gtk::Label::builder().label(t("Remote")).css_classes(["page-title"]).xalign(0.0).margin_start(4).margin_top(4).build();
    crate::ui::fit::number(&title, 44);
    col.append(&title);
    let chooser = gtk::Box::new(gtk::Orientation::Vertical, 0);
    chooser.set_margin_top(10);
    col.append(&chooser);
    let none = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["ctrl-card"]).margin_top(14).build();
    none.append(&widgets::text(t("No paired device is connected"), &["heading"]));
    none.append(&widgets::text(t("Pair with your computer on the Devices tab. When it's connected, its music, touchpad and presenter are here."), &["dim-label"]));
    col.append(&none);
    let media_head = section(t("Media"), &[]);
    col.append(&media_head);
    let media = media_card(win);
    col.append(&media.root);
    let tools_head = section(t("Control"), &[]);
    col.append(&tools_head);
    let tools = gtk::Box::new(gtk::Orientation::Vertical, 0);
    col.append(&tools);

    let rebuild = {
        let (w, chooser, none, media, media_head, tools_head, tools) = (win.clone(), chooser.clone(), none.clone(), media.clone(), media_head.clone(), tools_head.clone(), tools.clone());
        move || {
            while let Some(c) = chooser.first_child() {
                chooser.remove(&c);
            }
            while let Some(c) = tools.first_child() {
                tools.remove(&c);
            }
            let reach = w.reachable();
            let id = target(&w);
            none.set_visible(id.is_none());
            if reach.len() > 1 {
                let opts: Vec<(String, String)> = reach.iter().map(|d| (d.id.clone(), d.name.clone())).collect();
                let refs: Vec<(&str, String)> = opts.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
                let w2 = w.clone();
                chooser.append(&widgets::segment(&refs, id.as_deref().unwrap_or(""), move |k| {
                    w2.i().selected.replace(Some(k.to_string()));
                    w2.changed(Changed::Media(k.to_string()));
                    w2.changed(Changed::Devices);
                }));
            }
            let Some(id) = id else {
                media_head.set_visible(false);
                media.root.set_visible(false);
                tools_head.set_visible(false);
                return;
            };
            let d = w.device(&id);
            let has_media = d.as_ref().is_some_and(|d| d.can("kdeconnect.mpris.request")) && plugins::allowed(&id, "kdeconnect.mpris.request");
            media_head.set_visible(has_media);
            media.root.set_visible(has_media);
            if has_media {
                update_media(&w, &media);
            }
            let mut items = vec![];
            let mut add = |kind: &str, icon: &str, label: &str, f: Box<dyn Fn()>| {
                if d.as_ref().is_some_and(|d| d.can(kind)) && plugins::allowed(&id, kind) {
                    let b = widgets::pick(icon, label);
                    b.connect_clicked(move |_| f());
                    items.push(b);
                }
            };
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.mousepad.request", "input-touchpad-symbolic", t("Touchpad"), Box::new(move || crate::ui::touchpad::open(&w2, &i, false)));
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.presenter", "x-office-presentation-symbolic", t("Presenter"), Box::new(move || crate::ui::touchpad::open(&w2, &i, true)));
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.runcommand.request", "utilities-terminal-symbolic", t("Run command"), Box::new(move || crate::ui::tools::commands(&w2, &i)));
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.systemvolume.request", "audio-volume-high-symbolic", t("Volume"), Box::new(move || crate::ui::tools::volume(&w2, &i)));
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.clipboard", "edit-paste-symbolic", t("Send clipboard"), Box::new(move || plugins::clipboard::send_now(&w2, &i)));
            let (w2, i) = (w.clone(), id.clone());
            add("kdeconnect.findmyphone.request", "find-location-symbolic", t("Ring"), Box::new(move || plugins::findmyphone::ring_remote(&w2, &i)));
            tools_head.set_visible(!items.is_empty());
            if !items.is_empty() {
                tools.append(&widgets::grid(&items, 3));
            }
        }
    };
    rebuild();
    // The position moves on while something plays and the tab is on screen: a 1 s tick then, none
    // otherwise (no wake-ups while idle).
    let tick: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let playing = |w: &Window| target(w).and_then(|id| w.i().media.borrow().get(&id).and_then(|r| r.player().map(|p| p.playing))).unwrap_or(false);
    let start_tick: Rc<dyn Fn()> = {
        let (w, media, tick, sw) = (win.clone(), media.clone(), tick.clone(), sw.downgrade());
        Rc::new(move || {
            if tick.borrow().is_some() || !sw.upgrade().is_some_and(|s| s.is_mapped()) || !playing(&w) {
                return;
            }
            let (w, media, tick2) = (w.clone(), media.clone(), tick.clone());
            let src = glib::timeout_add_seconds_local(1, move || {
                if !playing(&w) {
                    tick2.take();
                    return glib::ControlFlow::Break;
                }
                update_media(&w, &media);
                glib::ControlFlow::Continue
            });
            tick.replace(Some(src));
        })
    };
    {
        let (weak, media, w) = (col.downgrade(), media.clone(), win.clone());
        let (rebuild, start_tick) = (rebuild.clone(), start_tick.clone());
        win.subscribe(&col, move |c| {
            if weak.upgrade().is_none() {
                return false;
            }
            match c {
                Changed::Devices | Changed::Device(_) => rebuild(),
                Changed::Media(id) if target(&w).as_deref() == Some(id.as_str()) => {
                    update_media(&w, &media);
                    start_tick();
                }
                _ => {}
            }
            true
        });
    }
    {
        let w = win.clone();
        sw.connect_map(move |_| {
            if let Some(id) = target(&w) {
                mpris::refresh(&w, &id);
            }
            start_tick();
        });
    }
    sw.connect_unmap(move |_| {
        if let Some(s) = tick.take() {
            s.remove();
        }
    });
    sw
}
