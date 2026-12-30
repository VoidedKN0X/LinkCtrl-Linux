// SPDX-License-Identifier: GPL-3.0-only
//! Devices, Remote and Settings on the floating tab bar, in the Ctrl Tonal look: the "LinkCtrl"
//! wordmark at the top, the pill tab bar at the bottom.

use std::cell::RefCell;

use adw::prelude::*;

use crate::i18n::t;
use crate::ui::window::Window;

thread_local! {
    static STACK: RefCell<Option<adw::ViewStack>> = const { RefCell::new(None) };
}

/// The floating tab bar (CtrlBottomBar, the FilesCtrl implementation): a pill only as wide as its
/// tabs, centred; the selected tab a soft accent pill with its icon and name, the others just their icon.
fn tab_bar(stack: &adw::ViewStack, tabs: &[(&'static str, &'static str, &'static str)]) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    bar.add_css_class("ctrl-tabbar");
    bar.set_halign(gtk::Align::Center);
    bar.set_valign(gtk::Align::End);
    let mut parts: Vec<(&'static str, gtk::Button, gtk::Image, gtk::Label)> = vec![];
    for (name, title, icon_name) in tabs {
        let img = gtk::Image::from_icon_name(icon_name);
        // Shortens (…) before the floating bar gets wider than the screen (large text, long translations).
        let label = gtk::Label::builder().label(*title).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["ctrl-tab-label"]).build();
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        inner.set_halign(gtk::Align::Center);
        inner.append(&img);
        inner.append(&label);
        let b = gtk::Button::builder().child(&inner).css_classes(["ctrl-tab"]).tooltip_text(*title).build();
        b.update_property(&[gtk::accessible::Property::Label(title)]);
        let (st, n) = (stack.clone(), *name);
        b.connect_clicked(move |_| {
            if st.visible_child_name().as_deref() != Some(n) {
                crate::app::haptic(crate::haptic::TOUCH);
            } else if let Some(page) = st.visible_child() {
                // The tab you are on: back to the top of its list.
                to_top(&page);
            }
            st.set_visible_child_name(n);
        });
        bar.append(&b);
        super::widgets::tab_fits(&bar, &label);
        parts.push((name, b, img, label));
    }
    let update = move |st: &adw::ViewStack| {
        let cur = st.visible_child_name();
        for (name, b, img, label) in &parts {
            let sel = cur.as_deref() == Some(*name);
            if sel {
                b.add_css_class("selected");
            } else {
                b.remove_css_class("selected");
            }
            img.set_pixel_size(if sel { 18 } else { 20 });
            label.set_visible(sel);
            b.set_has_tooltip(!sel);
        }
    };
    update(stack);
    stack.connect_visible_child_name_notify(update);
    bar
}

/// The tab that shows.
pub fn tab_name() -> Option<gtk::glib::GString> {
    STACK.with(|s| s.borrow().as_ref().and_then(|st| st.visible_child_name()))
}

pub fn select_tab(name: &str) {
    STACK.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            st.set_visible_child_name(name);
        }
    });
}

/// A main tab: the wordmark on the left, `actions` on the right, then the content.
fn tab(content: &impl IsA<gtk::Widget>, actions: &[&gtk::Widget]) -> adw::ToolbarView {
    let hb = adw::HeaderBar::builder().show_title(false).show_start_title_buttons(false).show_end_title_buttons(false).css_classes(["send-top"]).build();
    hb.pack_start(&gtk::Label::builder().label("LinkCtrl").css_classes(["wordmark"]).build());
    for a in actions.iter().rev() {
        hb.pack_end(*a);
    }
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&hb);
    tv.set_content(Some(content));
    tv
}

pub fn page(win: &Window) -> adw::NavigationPage {
    let stack = adw::ViewStack::new();
    // (As wide as the tab on screen: at large text a hidden tab made every page too wide.)
    stack.set_hhomogeneous(false);
    stack.set_vhomogeneous(false);
    let you = crate::ui::widgets::square("avatar-default-symbolic", t("You"));
    {
        let w = win.clone();
        you.connect_clicked(move |_| crate::ui::you::open(&w));
    }
    let refresh = crate::ui::widgets::square("view-refresh-symbolic", t("Look for devices"));
    {
        let w = win.clone();
        refresh.connect_clicked(move |_| {
            w.engine().announce();
            crate::app::haptic(crate::haptic::TOUCH);
            w.toast(t("Looking for devices on this network"));
        });
    }
    stack.add_titled(&tab(&crate::ui::devices::view(win), &[refresh.upcast_ref(), you.upcast_ref()]), Some("devices"), t("Devices"));
    stack.add_titled(&tab(&crate::ui::remote::view(win), &[]), Some("remote"), t("Remote"));
    stack.add_titled(&tab(&crate::ui::settings::view(win), &[]), Some("settings"), t("Settings"));
    let bar = tab_bar(&stack, &[("devices", t("Devices"), "phone-symbolic"), ("remote", t("Remote"), "multimedia-player-symbolic"), ("settings", t("Settings"), "emblem-system-symbolic")]);
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&stack));
    // It floats over the page with the page blurred behind it (blurbar.rs, Android's bar blur).
    let bar_blur = crate::ui::blurbar::BlurBar::new(&bar, &stack, 999.0, false);
    bar_blur.set_halign(gtk::Align::Center);
    bar_blur.set_valign(gtk::Align::End);
    overlay.add_overlay(&bar_blur);
    crate::ui::room::bar(win.widget(), &bar_blur);
    // Nothing is focused when a tab opens, so no text field opens the keyboard by itself.
    {
        let unfocus = |st: &adw::ViewStack| {
            if let Some(root) = st.root() {
                root.set_focus(None::<&gtk::Widget>);
            }
        };
        stack.connect_visible_child_notify(unfocus);
        // After the window has picked its first focus.
        stack.connect_map(move |st| {
            let st = st.clone();
            gtk::glib::idle_add_local_once(move || unfocus(&st));
        });
    }
    // LINKCTRL_TEST_FRAMES=12: after 12 s, scrolls the visible list for 4 s and prints the frame times.
    #[cfg(feature = "testhooks")]
    if crate::test_mode() {
        crate::ui::frametest::schedule(&stack, "LINKCTRL_TEST_FRAMES");
    }
    STACK.with(|s| s.replace(Some(stack.clone())));
    // For checking screens on a device: LINKCTRL_TAB=devices|remote|settings.
    if let Ok(t) = hook!("LINKCTRL_TAB") {
        stack.set_visible_child_name(&t);
    }
    adw::NavigationPage::builder().title("LinkCtrl").tag("home").child(&overlay).build()
}

/// Scrolls the tab's main list back to its top (a tap on the tab that is already open): the first
/// scrolled list on screen under `page` that isn't at its top. Animated over a quarter of a second;
/// at once when animations are off or the way is long. At the top already: nothing happens.
fn to_top(page: &gtk::Widget) {
    use adw::prelude::*;
    let mut queue = std::collections::VecDeque::from([page.clone()]);
    while let Some(w) = queue.pop_front() {
        if !w.is_mapped() {
            continue;
        }
        if let Some(sc) = w.downcast_ref::<gtk::ScrolledWindow>() {
            let adj = sc.vadjustment();
            let from = adj.value();
            if from > adj.lower() {
                let animate = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()) && from - adj.lower() < 20.0 * adj.page_size().max(1.0);
                if animate {
                    let (a2, to) = (adj.clone(), adj.lower());
                    let target = adw::CallbackAnimationTarget::new(move |v| a2.set_value(v));
                    adw::TimedAnimation::builder().widget(sc).value_from(from).value_to(to).duration(250).easing(adw::Easing::EaseOutCubic).target(&target).build().play();
                } else {
                    adj.set_value(adj.lower());
                }
                return;
            }
        }
        let mut c = w.first_child();
        while let Some(x) = c {
            c = x.next_sibling();
            queue.push_back(x);
        }
    }
}
