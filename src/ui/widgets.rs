// SPDX-License-Identifier: GPL-3.0-only
//! The Ctrl building blocks (CtrlComponents.kt, SettingsKit.kt) as GTK widgets.

use adw::prelude::*;

use crate::i18n::t;

/// Mono, upper-case section label ("NEARBY DEVICES"), with optional widgets at the end.
pub fn section(text: &str, trailing: &[&gtk::Widget]) -> gtk::Box {
    let b = gtk::Box::builder().spacing(6).margin_start(16).margin_end(4).margin_top(18).margin_bottom(8).build();
    let l = gtk::Label::builder().label(text.to_uppercase()).xalign(0.0).hexpand(true).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).css_classes(["ctrl-label"]).build();
    b.append(&l);
    for w in trailing {
        b.append(*w);
    }
    b
}

/// A list inside a card (rows get the Ctrl dividers).
pub fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

/// The 36dp rounded tile with an icon.
pub fn tile(icon: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(icon);
    i.add_css_class("row-tile");
    i.set_valign(gtk::Align::Center);
    i
}

/// At large text a long word of a row ("Zwischenablage") lost its last letter to the next line: it gets smaller letters
/// instead. When they'd be too small (an address, a long file name), it breaks at its own size.
fn whole_words(row: &impl IsA<gtk::Widget>) {
    fn look(w: &gtk::Widget) {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            let room = l.width();
            if !(l.wraps() && room > 0 && l.wrap_mode() == gtk::pango::WrapMode::WordChar) {
                return;
            }
            l.set_attributes(None);
            l.set_wrap_mode(gtk::pango::WrapMode::Word);
            let mut scale = 1.0;
            for _ in 0..3 {
                let word = l.measure(gtk::Orientation::Horizontal, -1).0;
                if word <= room {
                    break;
                }
                // (Not in one go: the space between the letters doesn't get smaller with them.)
                scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.6);
                let small = gtk::pango::AttrList::new();
                small.insert(gtk::pango::AttrFloat::new_scale(scale));
                l.set_attributes(Some(&small));
            }
            if l.measure(gtk::Orientation::Horizontal, -1).0 > room {
                l.set_attributes(None);
            }
            l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
            return;
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            look(&x);
            c = x.next_sibling();
        }
    }
    crate::ui::fit::when_sized(row, |r, _| {
        // (On a page that was just opened the row has no width yet: one frame later.)
        r.add_tick_callback(|r, _| {
            if r.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            look(r.upcast_ref());
            gtk::glib::ControlFlow::Break
        });
    });
}

/// A row with a tile, title and subtitle.
pub fn row(icon: Option<&str>, title: &str, subtitle: Option<&str>) -> adw::ActionRow {
    let r = adw::ActionRow::builder().title(glib_escape(title)).build();
    if let Some(s) = subtitle.filter(|s| !s.is_empty()) {
        r.set_subtitle(&glib_escape(s));
    }
    if let Some(i) = icon {
        r.add_prefix(&tile(i));
    }
    whole_words(&r);
    r
}

pub fn glib_escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}

/// A 44dp rounded-square bar button.
pub fn square(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["square-button"]).valign(gtk::Align::Center).build()
}

/// A small flat icon button for section headers.
pub fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).css_classes(["flat", "circular"]).valign(gtk::Align::Center).build()
}

pub fn primary(label: &str) -> gtk::Button {
    // A long label (a device name, a translation) wraps instead of running past the screen.
    gtk::Button::builder().child(&gtk::Label::builder().label(label).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build()).css_classes(["accent-button"]).build()
}

pub fn secondary(label: &str) -> gtk::Button {
    // A long label (a device name, a translation) wraps instead of running past the screen.
    gtk::Button::builder().child(&gtk::Label::builder().label(label).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).justify(gtk::Justification::Center).build()).css_classes(["outline-button"]).build()
}

/// A row of pill buttons, one of them chosen (Quick save, send mode).
pub fn segment(options: &[(&str, String)], selected: &str, on_pick: impl Fn(&str) + 'static) -> gtk::Box {
    let b = gtk::Box::builder().homogeneous(true).spacing(4).css_classes(["ctrl-segment"]).build();
    let on_pick = std::rc::Rc::new(on_pick);
    let mut first: Option<gtk::ToggleButton> = None;
    for (key, label) in options {
        // The label shortens (…) rather than widen the row past the screen with large text.
        let tb = gtk::ToggleButton::builder().child(&gtk::Label::builder().label(label.as_str()).ellipsize(gtk::pango::EllipsizeMode::End).build()).tooltip_text(label.as_str()).active(*key == selected).css_classes(["seg"]).build();
        if let Some(f) = &first {
            tb.set_group(Some(f));
        } else {
            first = Some(tb.clone());
        }
        let (k, on_pick) = (key.to_string(), on_pick.clone());
        tb.connect_toggled(move |tb| {
            if tb.is_active() {
                crate::app::haptic(crate::haptic::TOUCH);
                on_pick(&k);
            }
        });
        b.append(&tb);
    }
    b
}

/// Mono status text with its dot: accent while active.
pub fn status(text: &str, on: bool) -> gtk::Box {
    let b = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
    let l = gtk::Label::builder().label(text.to_uppercase()).css_classes(["ctrl-status"]).build();
    // (At large text the line was wider than the phone, and the page with it: smaller letters then. 64: the page's margins and
    // the dot. "…" only until the width is known: with it GTK cuts the last letter of a line that fits.)
    if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) {
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    }
    crate::ui::fit::when_sized(&l, |l, width| {
        // (Sized for the phone upright also while it's on its side: turned back, the window kept the width of the longer line.)
        let upright = l.root().and_then(|r| r.surface()).and_then(|s| s.display().monitor_at_surface(&s)).map_or(width, |m| m.geometry().width().min(m.geometry().height()));
        let room = width.min(upright) - 64;
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let mut scale = 1.0;
        for _ in 0..4 {
            let line = l.measure(gtk::Orientation::Horizontal, -1).0;
            if line <= room {
                break;
            }
            scale *= f64::from(room) / f64::from(line) * 0.98;
            let small = gtk::pango::AttrList::new();
            small.insert(gtk::pango::AttrFloat::new_scale(scale));
            l.set_attributes(Some(&small));
        }
    });
    let d = gtk::Box::builder().css_classes(["ctrl-dot"]).valign(gtk::Align::Center).build();
    if on {
        l.add_css_class("on");
        d.add_css_class("on");
    }
    b.append(&l);
    b.append(&d);
    b
}

/// A scrolled, centred column for a page's content, with room under the floating bar.
pub fn page_column() -> (gtk::ScrolledWindow, gtk::Box) {
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(20).margin_end(20).margin_bottom(94).build();
    let clamp = adw::Clamp::builder().maximum_size(640).child(&col).build();
    let sw = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp).build();
    (sw, col)
}

/// Up to three lines at large text, two else, then "…". A word that alone is wider than the room gets smaller letters first,
/// and breaks only when they'd be too small (`least`).
fn fit_title(l: &gtk::Label, room: i32, least: f64) {
    use gtk::pango::{AttrFloat, AttrList, EllipsizeMode, WrapMode};
    l.set_attributes(None);
    if room <= 0 {
        return;
    }
    l.set_lines(if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) { 3 } else { 2 });
    l.set_ellipsize(EllipsizeMode::None);
    l.set_wrap_mode(WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, least);
        let small = AttrList::new();
        small.insert(AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(WrapMode::WordChar);
    l.set_ellipsize(EllipsizeMode::End);
}

/// The one word of a small button gets smaller letters when there is no room for it, so the button asks for no width.
pub fn small_word(l: &gtk::Label) {
    l.set_wrap(true);
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l.set_justify(gtk::Justification::Center);
    crate::ui::fit::when_sized(l, |l, _| {
        // (One frame later, as in [whole_words].)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            fit_title(l, l.width(), 0.6);
            gtk::glib::ControlFlow::Break
        });
    });
}

/// The key that both screens show while pairing. It's there to be compared, so what it stands in scrolls to it when there
/// is no room for all of it (large text, a long name, a phone on its side).
pub fn pair_key(key: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(key).css_classes(["ctrl-big-number", "numeric", "pair-key"]).selectable(true).build();
    crate::ui::fit::when_sized(&l, |l, _| {
        // (For half a second: the dialog and its buttons get their height a few frames later.)
        let frames = std::cell::Cell::new(30);
        l.add_tick_callback(move |l, _| {
            if let Some(sw) = l.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() {
                let (adj, top) = (sw.vadjustment(), l.compute_point(&sw, &gtk::graphene::Point::new(0.0, 0.0)).map_or(0.0, |p| f64::from(p.y())));
                let below = top + f64::from(l.height()) + 6.0 - adj.page_size();
                if below > 0.0 {
                    adj.set_value(adj.value() + below.min(top));
                }
            }
            frames.set(frames.get() - 1);
            if frames.get() > 0 { gtk::glib::ControlFlow::Continue } else { gtk::glib::ControlFlow::Break }
        });
    });
    l
}

/// The title of a top bar keeps to the room that the bar's buttons leave ([fit_title]).
fn title_fits(title: &gtk::Label, bar: &adw::HeaderBar) {
    // (The bar's own padding, and the gaps between what stands in it.)
    fn beside(l: &gtk::Label, bar: &adw::HeaderBar) -> i32 {
        fn walk(w: &gtk::Widget, title: &gtk::Widget) -> i32 {
            if w == title || !w.is_visible() {
                return 0;
            }
            if w.is::<gtk::Button>() || w.is::<gtk::MenuButton>() {
                return w.measure(gtk::Orientation::Horizontal, -1).1 + 7;
            }
            let (mut sum, mut c) = (0, w.first_child());
            while let Some(x) = c {
                sum += walk(&x, title);
                c = x.next_sibling();
            }
            sum
        }
        walk(bar.upcast_ref(), l.upcast_ref()) + 52
    }
    let b = bar.downgrade();
    let again = move |l: &gtk::Label, width: i32| {
        if let Some(b) = b.upgrade().filter(|_| width > 0) {
            fit_title(l, width - beside(l, &b), 0.65);
        }
    };
    let b2 = again.clone();
    crate::ui::fit::when_sized(title, move |l, width| again(l, width));
    title.connect_label_notify(move |l| {
        if l.is_mapped() {
            b2(l, l.root().map_or(0, |r| r.width()));
        }
    });
}

/// A sub screen's top bar (CtrlBackBar, as in FilesCtrl): a 44 square back button, then the title in
/// bold on the left with an optional mono subtitle under it, and actions on the right.
pub fn back_bar(title: &str, subtitle: Option<&str>, actions: &[&gtk::Widget]) -> (adw::HeaderBar, gtk::Label, gtk::Label) {
    let hb = adw::HeaderBar::builder().show_back_button(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["ctrl-backbar"]).build();
    hb.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text(t("Back")).css_classes(["square-button"]).valign(gtk::Align::Center).action_name("navigation.pop").build();
    hb.pack_start(&back);
    // A title that doesn't fit beside the buttons goes on in a second line (with large text a third) instead of being cut off.
    let lines = if gtk::Settings::default().is_some_and(|s| s.gtk_xft_dpi() > 98304) { 3 } else { 2 };
    let tl = gtk::Label::builder().label(title).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).natural_wrap_mode(gtk::NaturalWrapMode::None).lines(lines).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-title"]).build();
    let sl = gtk::Label::builder().label(subtitle.unwrap_or("")).visible(subtitle.is_some_and(|s| !s.is_empty())).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["back-sub"]).build();
    let tb = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tb.set_valign(gtk::Align::Center);
    tb.append(&tl);
    tb.append(&sl);
    hb.pack_start(&super::title_slot::Slot::around(&tb));
    title_fits(&tl, &hb);
    for a in actions.iter().rev() {
        hb.pack_end(*a);
    }
    (hb, tl, sl)
}

/// A sub screen: the back bar over `content`.
pub fn sub_page(title: &str, tag: &str, content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> adw::NavigationPage {
    sub_page_with(title, None, tag, content, actions).0
}

pub fn sub_page_with(title: &str, subtitle: Option<&str>, _tag: &str, content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> (adw::NavigationPage, gtk::Label, gtk::Label) {
    let (hb, tl, sub) = back_bar(title, subtitle, actions);
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(content));
    (adw::NavigationPage::builder().title(title).child(&tv).build(), tl, sub)
}

/// The buttons of a question show their whole text, on two lines when it's long in large text.
pub fn whole_buttons(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Button>().and_then(|b| b.child()).and_downcast::<gtk::Label>() {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_justify(gtk::Justification::Center);
        // (The dialog counts with one line: the room for a second one is asked for when its width is known.)
        l.add_tick_callback(|l, _| {
            if l.width() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            l.set_height_request(l.measure(gtk::Orientation::Vertical, l.width()).1);
            gtk::glib::ControlFlow::Break
        });
        return;
    }
    let mut c = w.first_child();
    while let Some(ch) = c {
        whole_buttons(&ch);
        c = ch.next_sibling();
    }
}

/// Asks before doing something that can't be undone.
pub fn confirm(parent: &impl IsA<gtk::Widget>, title: &str, body: Option<&str>, action: &str, destructive: bool, then: impl Fn() + 'static) {
    let d = adw::AlertDialog::new(Some(title), body);
    d.add_responses(&[("cancel", t("Cancel")), ("ok", action)]);
    d.connect_map(|d| whole_buttons(d.upcast_ref()));
    d.set_response_appearance("ok", if destructive { adw::ResponseAppearance::Destructive } else { adw::ResponseAppearance::Suggested });
    d.set_default_response(Some("cancel"));
    d.connect_response(None, move |_, r| {
        if r == "ok" {
            then();
        }
    });
    d.present(Some(parent));
}

/// The first http(s) link in a text.
pub fn first_link(text: &str) -> Option<String> {
    text.split_whitespace().find(|w| w.starts_with("http://") || w.starts_with("https://")).map(|w| w.trim_end_matches(['.', ',', ')', ';']).to_string())
}

/// A settings group (SettingsKit.Group): mono upper-case label, the rows in a 28px card, a footer.
pub fn group(title: Option<&str>, footer: Option<&str>) -> adw::PreferencesGroup {
    let g = adw::PreferencesGroup::new();
    if let Some(t) = title {
        g.set_title(&glib_escape(&t.to_uppercase()));
    }
    g.add_css_class("ctrl-group");
    if let Some(f) = footer {
        g.set_description(Some(&glib_escape(f)));
    }
    whole_title(g.upcast_ref());
    g
}

/// libadwaita cuts the title of a group that is wider than the screen (large text): here it goes on in a second line.
fn whole_title(w: &gtk::Widget) {
    if let Some(l) = w.downcast_ref::<gtk::Label>().filter(|l| l.ellipsize() != gtk::pango::EllipsizeMode::None) {
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        l.set_wrap(true);
        l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        whole_title(&x);
        c = x.next_sibling();
    }
}

/// A switch row with its tile; ticks like the system switches.
pub fn switch_row(title: &str, subtitle: Option<&str>, icon: Option<&str>, active: bool, on: impl Fn(bool) + 'static) -> adw::SwitchRow {
    let r = adw::SwitchRow::builder().title(glib_escape(title)).active(active).build();
    if let Some(s) = subtitle {
        r.set_subtitle(&glib_escape(s));
    }
    if let Some(i) = icon {
        r.add_prefix(&tile(i));
    }
    whole_words(&r);
    r.connect_active_notify(move |r| {
        crate::app::haptic(if r.is_active() { crate::haptic::ON } else { crate::haptic::OFF });
        // A tap on a switch doesn't move the focus: a page opened from here would come back scrolled to where it was.
        if r.is_mapped() {
            r.grab_focus();
        }
        on(r.is_active());
    });
    r
}

/// A row that shows the current value; tapping it opens a list to pick another (GroupChoice).
pub fn choice_row(parent: &impl IsA<gtk::Widget>, title: &str, icon: Option<&str>, options: Vec<(String, String)>, selected: &str, on: impl Fn(&str) + 'static) -> adw::ActionRow {
    let r = row(icon, title, None);
    let value = gtk::Label::builder().css_classes(["ctrl-meta"]).wrap(true).justify(gtk::Justification::Right).xalign(1.0).max_width_chars(14).build();
    let cur = options.iter().find(|o| o.0 == selected).map(|o| o.1.clone()).unwrap_or_default();
    value.set_label(&cur);
    r.add_suffix(&value);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.set_activatable(true);
    let on = std::rc::Rc::new(on);
    let parent = parent.clone().upcast::<gtk::Widget>();
    let title = title.to_string();
    let selected = std::rc::Rc::new(std::cell::RefCell::new(selected.to_string()));
    r.connect_activated(move |_| {
        let d = adw::AlertDialog::new(Some(&title), None);
        let lb = list();
        let mut group: Option<gtk::CheckButton> = None;
        for (k, label) in &options {
            let cb = gtk::CheckButton::builder().active(*k == *selected.borrow()).build();
            if let Some(g) = &group {
                cb.set_group(Some(g));
            } else {
                group = Some(cb.clone());
            }
            let row = adw::ActionRow::builder().title(glib_escape(label)).build();
            crate::ui::widgets::activates(&row, &cb);
            row.add_prefix(&cb);
            let (k, on, value, label, d2, sel) = (k.clone(), on.clone(), value.clone(), label.clone(), d.clone(), selected.clone());
            cb.connect_toggled(move |cb| {
                if cb.is_active() {
                    value.set_label(&label);
                    sel.replace(k.clone());
                    on(&k);
                    d2.close();
                }
            });
            lb.append(&row);
        }
        d.set_extra_child(Some(&lb));
        d.add_response("close", t("Close"));
        d.present(Some(&parent));
    });
    r
}

/// An entry row that saves when you press Enter or leave it.
pub fn entry_row(title: &str, value: &str, on: impl Fn(&str) + 'static) -> adw::EntryRow {
    let r = adw::EntryRow::builder().title(glib_escape(title)).text(value).show_apply_button(true).build();
    crate::ui::hint::fits(&r);
    r.connect_apply(move |r| on(r.text().as_str()));
    r
}

/// The status dot alone (accent while connected).
pub fn dot(on: bool) -> gtk::Box {
    let d = gtk::Box::builder().css_classes(["ctrl-dot"]).valign(gtk::Align::Center).build();
    if on {
        d.add_css_class("on");
    }
    d
}

/// A tile with an icon over a label, for a grid of actions (the pick tiles).
pub fn pick(icon: &str, label: &str) -> gtk::Button {
    // Centred: beside a tile with a label of two lines, one line stands in the middle.
    let b = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
    b.append(&gtk::Image::from_icon_name(icon));
    // Three lines at most ("Envoyer le presse-papiers"), four at large text. A word too long for the tile gets smaller
    // letters: a whole "Zwischenablage" made the three tiles of a row wider than the phone.
    let l = gtk::Label::builder().label(label).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).lines(3).ellipsize(gtk::pango::EllipsizeMode::End).justify(gtk::Justification::Center).max_width_chars(12).build();
    b.append(&l);
    crate::ui::fit::when_sized(&l, |l, _| {
        // (One frame later, as in [whole_words]. The label is as wide as the tile leaves it.)
        l.add_tick_callback(|l, _| {
            let room = l.parent().map_or(0, |b| b.width());
            if room == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            fit_title(l, room, 0.6);
            l.set_lines(l.lines() + 1);
            gtk::glib::ControlFlow::Break
        });
    });
    gtk::Button::builder().child(&b).css_classes(["ctrl-pick"]).hexpand(true).build()
}

/// Lays buttons out `cols` to a row, equally wide.
pub fn grid(items: &[gtk::Button], cols: i32) -> gtk::Grid {
    let g = gtk::Grid::builder().column_spacing(10).row_spacing(10).column_homogeneous(true).build();
    for (i, b) in items.iter().enumerate() {
        g.attach(b, i as i32 % cols, i as i32 / cols, 1, 1);
    }
    g
}

/// A plain text label (wraps, left-aligned) with CSS classes.
pub fn text(s: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(s).wrap(true).xalign(0.0).css_classes(classes.iter().map(|c| c.to_string()).collect::<Vec<_>>()).build()
}

/// Opens a web page in the browser.
pub fn open_url(win: &crate::ui::window::Window, url: &str) {
    crate::plugins::share::open_uri(win, url);
}

/// A row that opens something when tapped (with the chevron).
pub fn nav_row(title: &str, subtitle: Option<&str>, icon: Option<&str>, on: impl Fn() + 'static) -> adw::ActionRow {
    let r = row(icon, title, subtitle);
    r.set_activatable(true);
    r.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    r.connect_activated(move |_| on());
    r
}

/// Makes `row` toggle `w` when tapped, like AdwActionRow's activatable-widget, without the handler
/// ids libadwaita keeps on `w` (they'd be gone once a closed screen is released: GLib criticals).
pub fn activates(row: &adw::ActionRow, w: &impl IsA<gtk::Widget>) {
    row.set_activatable(true);
    let w = w.downgrade();
    row.connect_activated(move |_| {
        if let Some(w) = w.upgrade() {
            w.activate();
        }
    });
}

/// Smaller letters when the widest word of `l` is wider than `room`.
pub fn word_fits(l: &gtk::Label, room: i32) {
    l.set_attributes(None);
    l.set_wrap_mode(gtk::pango::WrapMode::Word);
    let mut scale = 1.0;
    for _ in 0..3 {
        let word = l.measure(gtk::Orientation::Horizontal, -1).0;
        if word <= room || room <= 0 {
            break;
        }
        scale = f64::max(scale * room as f64 / word as f64 * 0.98, 0.65);
        let small = gtk::pango::AttrList::new();
        small.insert(gtk::pango::AttrFloat::new_scale(scale));
        l.set_attributes(Some(&small));
    }
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
}

/// The name in the tab bar's pill: smaller letters when the bar, with the icons beside it, would be wider than the window.
pub fn tab_fits(bar: &gtk::Box, name: &gtk::Label) {
    let bar = bar.downgrade();
    crate::ui::fit::when_sized(name, move |l, width| {
        let Some(bar) = bar.upgrade() else { return };
        l.set_attributes(None);
        l.set_ellipsize(gtk::pango::EllipsizeMode::None);
        let wide = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
        word_fits(l, width - 16 - (wide(bar.upcast_ref()) - wide(l.upcast_ref())));
        l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    });
}
