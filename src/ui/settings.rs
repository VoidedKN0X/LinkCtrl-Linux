// SPDX-License-Identifier: GPL-3.0-only
//! Settings: this phone as others see it, the plugins (for every device; each device's screen
//! turns them off one by one), notifications' allow-list, this phone's commands, background,
//! the firewall, look, app lock, backups.

use adw::prelude::*;
use gtk::gio;

use crate::data::{backup, integration, lock, prefs};
use crate::i18n::{f, t};
use crate::plugins;
use crate::ui::lock as lock_ui;
use crate::ui::number;
use crate::ui::widgets::{self, choice_row, entry_row, group, nav_row, row, switch_row};
use crate::ui::window::{Changed, Window};

/// Saved: tell the engine (capabilities, name) and the screens.
fn changed(win: &Window) {
    win.refresh_config();
    win.changed(Changed::Prefs);
}

fn this_phone_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("This phone")), Some(t("Paired devices see the new name the next time they connect.")));
    let w = win.clone();
    g.add(&entry_row(t("Device name"), &p.name, move |v| {
        let v = crate::net::packet::filter_name(v);
        if v.is_empty() {
            w.toast(t("Use letters or digits for the name"));
            return;
        }
        prefs::update(|p| p.name = v.clone());
        changed(&w);
        w.engine().announce();
        plugins::avahi::publish(&w);
    }));
    let w = win.clone();
    g.add(&choice_row(
        win.widget(),
        t("Device type"),
        Some("phone-symbolic"),
        vec![("phone".into(), t("Phone").into()), ("tablet".into(), t("Tablet").into()), ("laptop".into(), t("Laptop").into()), ("desktop".into(), t("Desktop").into())],
        &p.device_type,
        move |v| {
            let v = v.to_string();
            prefs::update(|p| p.device_type = v.clone());
            changed(&w);
        },
    ));
    let w = win.clone();
    g.add(&switch_row(t("Find devices with mDNS"), Some(t("Also announce this phone with Avahi, for networks that drop broadcasts (KDE Connect 24.08 and newer)")), Some("network-workgroup-symbolic"), p.mdns, move |on| {
        prefs::update(|p| p.mdns = on);
        plugins::avahi::publish(&w);
    }));
    let w = win.clone();
    g.add(&nav_row(t("Devices added by address"), Some(&if p.custom_devices.is_empty() { t("None").to_string() } else { p.custom_devices.join(", ") }), Some("network-server-symbolic"), move || addresses(&w)));
    g
}

/// The addresses LinkCtrl announces itself to besides broadcasting.
fn addresses(win: &Window) {
    let (sw, col) = widgets::page_column();
    let list = widgets::list();
    list.set_margin_top(8);
    col.append(&list);
    let fill = {
        let (w, list) = (win.clone(), list.clone());
        move || {
            list.remove_all();
            let p = prefs::load();
            if p.custom_devices.is_empty() {
                list.append(&row(Some("network-server-symbolic"), t("No addresses"), Some(t("Add one with + on the Devices tab."))));
            }
            for a in p.custom_devices {
                let r = row(Some("network-server-symbolic"), &a, None);
                let del = widgets::icon_button("user-trash-symbolic", t("Remove"));
                let (w2, a2) = (w.clone(), a.clone());
                del.connect_clicked(move |_| {
                    prefs::update(|p| p.custom_devices.retain(|x| *x != a2));
                    changed(&w2);
                });
                r.add_suffix(&del);
                list.append(&r);
            }
        }
    };
    fill();
    let add = widgets::secondary(t("Add a device by address"));
    add.set_margin_top(14);
    {
        let w = win.clone();
        add.connect_clicked(move |_| crate::ui::devices::add_by_address(&w));
    }
    col.append(&add);
    let weak = list.downgrade();
    win.subscribe(&list, move |c| {
        if weak.upgrade().is_none() {
            return false;
        }
        if *c == Changed::Prefs {
            fill();
        }
        true
    });
    win.push(&widgets::sub_page(t("Devices added by address"), "addresses", &sw, &[]));
}

fn plugin_switch(win: &Window, title: &str, sub: &str, icon: &str, on: bool, set: fn(&mut prefs::Prefs, bool)) -> adw::SwitchRow {
    let w = win.clone();
    switch_row(title, Some(sub), Some(icon), on, move |v| {
        prefs::update(|p| set(p, v));
        changed(&w);
    })
}

fn plugins_group(win: &Window, p: &prefs::Prefs) -> Vec<adw::PreferencesGroup> {
    let share = group(Some(t("Sharing")), None);
    share.add(&plugin_switch(win, t("Receive files, text and links"), t("From paired devices"), "folder-download-symbolic", p.share_receive, |p, v| p.share_receive = v));
    let dest = row(Some("folder-symbolic"), t("Save files to"), Some(&p.download_dir));
    dest.set_activatable(true);
    dest.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    {
        let (w, dest) = (win.clone(), dest.clone());
        dest.clone().connect_activated(move |_| {
            lock_ui::expect_return();
            let d = gtk::FileDialog::builder().title(t("Save files to")).modal(true).initial_folder(&gio::File::for_path(prefs::load().download_dir)).build();
            let (w, dest) = (w.clone(), dest.clone());
            let parent = w.widget().clone();
            d.select_folder(Some(&parent), gio::Cancellable::NONE, move |r| {
                if let Some(p) = r.ok().and_then(|f| f.path()) {
                    let s = p.display().to_string();
                    dest.set_subtitle(&widgets::glib_escape(&s));
                    prefs::update(|x| x.download_dir = s.clone());
                    changed(&w);
                }
            });
        });
    }
    share.add(&dest);
    share.add(&plugin_switch(win, t("Open links right away"), t("Links sent to this phone open in the browser instead of a notification"), "web-browser-symbolic", p.open_urls, |p, v| p.open_urls = v));
    share.add(&plugin_switch(win, t("Share to LinkCtrl"), t("List LinkCtrl in the share and \"Open with\" menus of other apps"), "document-send-symbolic", integration::is_on() || p.open_with && crate::test_mode(), |p, v| p.open_with = v));

    let clip = group(Some(t("Clipboard")), Some(t("Phosh lets LinkCtrl see the clipboard in the background through wl-clipboard (wl-paste).")));
    clip.add(&plugin_switch(win, t("Send this phone's clipboard"), t("What you copy goes to paired devices"), "edit-copy-symbolic", p.clipboard_send, |p, v| p.clipboard_send = v));
    clip.add(&plugin_switch(win, t("Receive their clipboard"), t("What you copy there can be pasted here"), "edit-paste-symbolic", p.clipboard_receive, |p, v| p.clipboard_receive = v));

    let notif = group(Some(t("Notifications")), None);
    notif.add(&plugin_switch(win, t("Send notifications"), t("This phone's notifications show on paired devices, from the apps you allow"), "preferences-system-notifications-symbolic", p.notif_send, |p, v| p.notif_send = v));
    let allowed = p.notif_apps.values().filter(|v| **v).count();
    let w = win.clone();
    notif.add(&nav_row(t("Apps allowed to send"), Some(&crate::i18n::p("{n} app", "{n} apps", allowed as i64, &[])), Some("view-list-symbolic"), move || notification_apps(&w)));
    notif.add(&plugin_switch(win, t("Include the text"), t("Off: only the app and the title go out"), "format-justify-left-symbolic", p.notif_body, |p, v| p.notif_body = v));
    notif.add(&plugin_switch(win, t("Show their notifications"), t("Paired devices' notifications show on this phone"), "mail-unread-symbolic", p.notif_receive, |p, v| p.notif_receive = v));

    let media = group(Some(t("Media and control")), None);
    media.add(&plugin_switch(win, t("Control their media"), t("Play, pause and skip on the computer from the Remote tab"), "multimedia-player-symbolic", p.mpris_control, |p, v| p.mpris_control = v));
    media.add(&plugin_switch(win, t("Let them control this phone's media"), t("Music and video apps on this phone show up on the computer"), "audio-x-generic-symbolic", p.mpris_expose, |p, v| p.mpris_expose = v));
    media.add(&plugin_switch(win, t("Let them change this phone's volume"), t("Through PipeWire"), "audio-volume-high-symbolic", p.volume_expose, |p, v| p.volume_expose = v));
    media.add(&plugin_switch(win, t("Remote input"), t("Touchpad, keyboard and presenter for the computer"), "input-touchpad-symbolic", p.remote_input, |p, v| p.remote_input = v));
    media.add(&plugin_switch(win, t("Run commands"), t("Run the computer's commands, and let it run the ones you set up here"), "utilities-terminal-symbolic", p.run_commands, |p, v| p.run_commands = v));
    let w = win.clone();
    media.add(&nav_row(t("This phone's commands"), Some(&crate::i18n::p("{n} command", "{n} commands", p.commands.len() as i64, &[])), Some("system-run-symbolic"), move || local_commands(&w)));

    let phone = group(Some(t("Phone")), Some(t("Messages are read from Chatty and sent through ModemManager; calls come from ModemManager; contacts from GNOME Contacts.")));
    phone.add(&plugin_switch(win, t("Battery"), t("Share the battery level"), "battery-good-symbolic", p.battery, |p, v| p.battery = v));
    phone.add(&plugin_switch(win, t("Find my phone"), t("Paired devices can make this phone ring, even in silent mode"), "find-location-symbolic", p.find_my_phone, |p, v| p.find_my_phone = v));
    phone.add(&plugin_switch(win, t("Messages"), t("Read and send text messages from the computer"), "mail-message-new-symbolic", p.sms, |p, v| p.sms = v));
    phone.add(&plugin_switch(win, t("Calls"), t("Incoming and missed calls on the computer, which can mute the ringer"), "call-start-symbolic", p.telephony, |p, v| p.telephony = v));
    phone.add(&plugin_switch(win, t("Contacts"), t("Names for messages and calls"), "x-office-address-book-symbolic", p.contacts, |p, v| p.contacts = v));
    phone.add(&plugin_switch(win, t("Mobile network"), t("Signal strength and network type"), "network-cellular-signal-good-symbolic", p.connectivity, |p, v| p.connectivity = v));
    let w = win.clone();
    phone.add(&switch_row(t("Let computers browse files"), Some(t("Paired computers can open this phone's files (KDE Connect's \"Browse this device\"). Their key is let into the phone's SSH server, for SFTP only")), Some("folder-remote-symbolic"), p.sftp, move |on| {
        prefs::update(|p| p.sftp = on);
        if !on {
            plugins::sftp::revoke(&w, None);
        } else if !plugins::sftp::server_ready() {
            w.toast(t("The phone's SSH server isn't set up for SFTP"));
        }
        changed(&w);
    }));
    vec![share, clip, notif, media, phone]
}

/// The allow-list: every app seen sending a notification, each on or off.
pub fn notification_apps(win: &Window) {
    let (sw, col) = widgets::page_column();
    let g = group(None, Some(t("Apps show up here after their first notification. Only the ones you turn on are sent to paired devices.")));
    g.set_margin_top(8);
    let apps = plugins::notifications::known_apps();
    if apps.is_empty() {
        g.add(&row(Some("preferences-system-notifications-symbolic"), t("No apps yet"), Some(t("Once an app shows a notification, you can allow it here."))));
    }
    for (app, on) in apps {
        let a = app.clone();
        let r = switch_row(&app, None, Some("application-x-executable-symbolic"), on, move |v| {
            let a = a.clone();
            prefs::update(|p| {
                p.notif_apps.insert(a, v);
            });
        });
        g.add(&r);
    }
    col.append(&g);
    win.push(&widgets::sub_page(t("Apps allowed to send"), "notif-apps", &sw, &[]));
}

/// This phone's commands for paired devices: a name and a shell command each.
pub fn local_commands(win: &Window) {
    let (sw, col) = widgets::page_column();
    let list = widgets::list();
    list.set_margin_top(8);
    col.append(&list);
    let note = widgets::text(t("Paired devices with Run command can run these on this phone, as you. Only add commands you'd be fine with anyone you pair with running."), &["dim-label", "caption"]);
    note.set_margin_top(10);
    note.set_margin_start(16);
    col.append(&note);
    let fill = {
        let (w, list) = (win.clone(), list.clone());
        move || {
            list.remove_all();
            let p = prefs::load();
            if p.commands.is_empty() {
                list.append(&row(Some("system-run-symbolic"), t("No commands"), Some(t("For example: lock the screen, or play a sound."))));
            }
            for c in p.commands {
                let r = row(Some("system-run-symbolic"), &c.name, Some(&c.command));
                let del = widgets::icon_button("user-trash-symbolic", t("Remove"));
                let (w2, k) = (w.clone(), c.key.clone());
                del.connect_clicked(move |_| {
                    prefs::update(|p| p.commands.retain(|x| x.key != k));
                    changed(&w2);
                    plugins::runcommand::send_list_all(&w2);
                });
                r.add_suffix(&del);
                list.append(&r);
            }
        }
    };
    fill();
    let add = widgets::secondary(t("Add a command"));
    add.set_margin_top(14);
    {
        let w = win.clone();
        add.connect_clicked(move |_| {
            let name = gtk::Entry::builder().placeholder_text(t("Name")).build();
            crate::ui::hint::fits(&name);
            let cmd = gtk::Entry::builder().placeholder_text(t("Command")).activates_default(true).build();
            cmd.update_property(&[gtk::accessible::Property::Label(t("Command, e.g. loginctl lock-session"))]);
            crate::ui::hint::fits(&cmd);
            let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
            b.append(&name);
            b.append(&cmd);
            b.append(&gtk::Label::builder().label(t("For example loginctl lock-session")).wrap(true).xalign(0.0).css_classes(["dim-label", "caption"]).build());
            let d = adw::AlertDialog::new(Some(t("Add a command")), None);
            d.set_extra_child(Some(&b));
            d.add_responses(&[("cancel", t("Cancel")), ("add", t("Add"))]);
            d.connect_map(|d| crate::ui::widgets::whole_buttons(d.upcast_ref()));
            d.set_response_appearance("add", adw::ResponseAppearance::Suggested);
            d.set_default_response(Some("add"));
            // Both are needed: Add waits for them.
            d.set_response_enabled("add", false);
            for e in [&name, &cmd] {
                let (d, name, cmd) = (d.downgrade(), name.downgrade(), cmd.downgrade());
                e.connect_changed(move |_| {
                    if let (Some(d), Some(n), Some(c)) = (d.upgrade(), name.upgrade(), cmd.upgrade()) {
                        d.set_response_enabled("add", !n.text().trim().is_empty() && !c.text().trim().is_empty());
                    }
                });
            }
            let w2 = w.clone();
            d.connect_response(None, move |_, r| {
                let (n, c) = (name.text().trim().to_string(), cmd.text().trim().to_string());
                if r != "add" || n.is_empty() || c.is_empty() {
                    return;
                }
                prefs::update(|p| p.commands.push(prefs::Command { key: uuid::Uuid::new_v4().to_string(), name: n.clone(), command: c.clone() }));
                changed(&w2);
                plugins::runcommand::send_list_all(&w2);
            });
            d.present(Some(w.widget()));
        });
    }
    col.append(&add);
    let weak = list.downgrade();
    win.subscribe(&list, move |c| {
        if weak.upgrade().is_none() {
            return false;
        }
        if *c == Changed::Prefs {
            fill();
        }
        true
    });
    win.push(&widgets::sub_page(t("This phone's commands"), "commands-local", &sw, &[]));
}

thread_local! {
    static HOLD: std::cell::RefCell<Option<gio::ApplicationHoldGuard>> = const { std::cell::RefCell::new(None) };
}

/// Background mode keeps the app (and so the connections) running with the window closed.
pub fn set_hold(app: &adw::Application, on: bool) {
    HOLD.with(|h| {
        let mut h = h.borrow_mut();
        if on && h.is_none() {
            *h = Some(app.hold());
        } else if !on {
            h.take();
        }
    });
}

fn background_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Background")), None);
    let w = win.clone();
    g.add(&switch_row(t("Run in the background"), Some(t("Keeps paired devices connected while LinkCtrl is closed and starts it at login; it only wakes up when something arrives. Off: devices connect only while it's open.")), Some("network-transmit-receive-symbolic"), p.background, move |on| {
        prefs::update(|p| p.background = on);
        set_hold(w.app(), on);
    }));
    let quit = row(Some("system-shutdown-symbolic"), t("Stop LinkCtrl"), Some(t("Until you open it again or log in")));
    quit.set_activatable(true);
    {
        let w = win.clone();
        quit.connect_activated(move |_| {
            w.engine().shutdown();
            w.app().quit();
        });
    }
    g.add(&quit);
    let fw = crate::ui::devices::firewall_open();
    let fw_text = match fw {
        Some(true) => t("KDE Connect's ports (1714–1764) are open in the firewall.").to_string(),
        Some(false) if crate::ui::devices::packaged() => f("Closed: other devices can't connect. Run once: {cmd}", &[("cmd", &crate::ui::devices::firewall_cmd())]),
        Some(false) => f("Closed: other devices can't connect. Run once in LinkCtrl's install folder: {cmd}", &[("cmd", &crate::ui::devices::firewall_cmd())]),
        None => t("This system has no nftables rules folder; check your firewall lets UDP and TCP 1714–1764 in.").to_string(),
    };
    let r = row(Some("network-wired-symbolic"), t("Firewall"), Some(&fw_text));
    r.set_subtitle_selectable(true);
    g.add(&r);
    g
}

fn privacy_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let lock_on = lock::enabled();
    let g = group(Some(t("Privacy and security")), Some(t("LinkCtrl has no analytics or tracking. It only talks to devices on your own network, encrypted, and only paired devices get anything.")));
    let w = win.clone();
    let sw = switch_row(t("App lock"), Some(t("Ask for an app PIN (and optionally your fingerprint) when opening LinkCtrl. Connections keep working in the background")), Some("system-lock-screen-symbolic"), lock_on, move |on| {
        if on == lock::enabled() {
            return;
        }
        let w2 = w.clone();
        lock_ui::pin_request(&w, if on { lock_ui::Request::Enable } else { lock_ui::Request::Disable }, move || w2.changed(Changed::Prefs));
    });
    sw.connect_map(|r| r.set_active(lock::enabled()));
    g.add(&sw);
    let w = win.clone();
    let change = row(Some("dialog-password-symbolic"), t("Change app PIN"), Some(&f("At least {a0} digits, separate from your phone's PIN", &[("a0", &lock::PIN_MIN)])));
    change.set_activatable(true);
    change.connect_activated(move |_| lock_ui::pin_request(&w, lock_ui::Request::Change, || {}));
    sw.bind_property("active", &change, "visible").sync_create().build();
    g.add(&change);
    let w = win.clone();
    let bio = switch_row(t("Unlock with fingerprint"), Some(t("The PIN is still needed after a restart and every 72 hours.")), Some("auth-fingerprint-symbolic"), lock::biometric_enabled(), move |on| {
        if on == lock::biometric_enabled() {
            return;
        }
        if !on {
            lock::disable_biometric();
            return;
        }
        // (Left without the PIN: the row is right again when this page shows, below.)
        let w2 = w.clone();
        lock_ui::turn_on_finger(&w, move |_| w2.changed(Changed::Prefs));
    });
    bio.connect_map(|r| r.set_active(lock::biometric_enabled()));
    let weak = bio.downgrade();
    win.subscribe(&bio, move |c| {
        if let (Changed::Prefs, Some(r)) = (c, weak.upgrade()) {
            r.set_active(lock::biometric_enabled());
        }
        weak.upgrade().is_some()
    });
    sw.bind_property("active", &bio, "visible").sync_create().build();
    g.add(&bio);
    let again = choice_row(
        win.widget(),
        t("Lock again"),
        Some("alarm-symbolic"),
        vec![
            ("IMMEDIATELY".to_string(), t("As soon as you leave the app").to_string()),
            ("MINUTE_1".into(), t("After 1 minute away").into()),
            ("MINUTES_5".into(), t("After 5 minutes away").into()),
            ("MINUTES_15".into(), t("After 15 minutes away").into()),
            ("HOUR_1".into(), t("After 1 hour away").into()),
            ("RESTART".into(), t("Only when the app restarts").into()),
        ],
        &p.lock_timeout,
        |v| {
            let v = v.to_string();
            prefs::update(|p| p.lock_timeout = v.clone());
        },
    );
    g.add(&again);
    // These three only show while the lock is on. They stay in the group, so that the page doesn't jump when that changes.
    let rows: [gtk::Widget; 3] = [change.upcast(), bio.upcast(), again.upcast()];
    rows.iter().for_each(|r| r.set_visible(lock_on));
    let weak = rows.map(|r| r.downgrade());
    win.subscribe(&g, move |c| {
        if *c == Changed::Prefs {
            weak.iter().filter_map(|r| r.upgrade()).for_each(|r| r.set_visible(lock::enabled()));
        }
        weak[0].upgrade().is_some()
    });
    g.add(&switch_row(t("Colour from wallpaper"), Some(t("Use your phone's accent colour instead of LinkCtrl's own")), Some("preferences-color-symbolic"), p.system_accent, |on| {
        let p = prefs::update(|p| p.system_accent = on);
        crate::theme::set_options(p.system_accent, p.reduce_transparency);
    }));
    g.add(&switch_row(t("Reduce transparency"), Some(t("A solid tab bar instead of a see-through one")), Some("view-reveal-symbolic"), p.reduce_transparency, |on| {
        let p = prefs::update(|p| p.reduce_transparency = on);
        crate::theme::set_options(p.system_accent, p.reduce_transparency);
    }));
    g
}

fn appearance_group(win: &Window, p: &prefs::Prefs) -> adw::PreferencesGroup {
    let g = group(Some(t("Appearance")), None);
    g.add(&choice_row(
        win.widget(),
        t("Theme"),
        Some("weather-clear-symbolic"),
        vec![("system".into(), t("System").into()), ("light".into(), t("Light").into()), ("dark".into(), t("Dark").into()), ("black".into(), t("Black").into())],
        &p.theme,
        |v| {
            let v = v.to_string();
            prefs::update(|p| p.theme = v.clone());
            crate::theme::apply(&v);
        },
    ));
    let w = win.clone();
    g.add(&nav_row(t("Touchpad speed"), Some(&format!("{}×", crate::i18n::two_decimals(p.touchpad_speed))), Some("input-touchpad-symbolic"), move || touchpad_settings(&w)));
    g
}

fn touchpad_settings(win: &Window) {
    let (sw, col) = widgets::page_column();
    let p = prefs::load();
    let g = group(None, None);
    g.set_margin_top(8);
    let speed = adw::SpinRow::with_range(0.25, 4.0, 0.25);
    speed.set_title(t("Pointer speed"));
    // The step alone gives one decimal, and a text with two was then refused: the field was empty and the speed the lowest.
    speed.set_digits(2);
    let number = number::guard_as(&speed, |t| t.trim().replace(',', ".").parse::<f64>().ok(), crate::i18n::two_decimals);
    if let Some(field) = speed.delegate().and_downcast::<gtk::SpinButton>() {
        crate::ui::passing::by(&field);
    }
    speed.set_value(p.touchpad_speed);
    speed.connect_value_notify(|s| {
        let v = s.value();
        prefs::update(|p| p.touchpad_speed = v);
    });
    {
        let (n, s) = (number.clone(), speed.downgrade());
        number.on_change(move || {
            if let Some(s) = s.upgrade() {
                // (GTK takes a typed number over only when the cursor leaves the field: closing the app before that lost it.)
                let v = n.number().unwrap_or(s.value());
                if prefs::load().touchpad_speed != v {
                    prefs::update(|p| p.touchpad_speed = v);
                }
                s.set_subtitle(&if n.number().is_some() { String::new() } else { f("A number from {lowest} to {highest}", &[("lowest", &crate::i18n::two_decimals(0.25)), ("highest", &crate::i18n::two_decimals(4.0))]) });
            }
        });
    }
    g.add(&speed);
    g.add(&switch_row(t("Reverse scrolling"), Some(t("Content follows your fingers, as on a phone")), Some("view-sort-descending-symbolic"), p.touchpad_scroll_reverse, |on| {
        prefs::update(|p| p.touchpad_scroll_reverse = on);
    }));
    col.append(&g);
    win.push(&widgets::sub_page(t("Touchpad"), "touchpad-settings", &sw, &[]));
}

fn now_iso() -> String {
    gtk::glib::DateTime::now_local().ok().and_then(|d| d.format_iso8601().ok()).map(|s| s.to_string()).unwrap_or_default()
}

fn today() -> String {
    gtk::glib::DateTime::now_local().ok().and_then(|d| d.format("%Y-%m-%d").ok()).map(|s| s.to_string()).unwrap_or_default()
}

fn backup_group(win: &Window) -> adw::PreferencesGroup {
    let g = group(Some(t("Backup")), Some(t("Only the settings: not the app lock, this phone's certificate or the paired devices, which belong to this phone.")));
    let w = win.clone();
    g.add(&nav_row(t("Save settings to a file"), None, Some("document-save-symbolic"), move || {
        let d = gtk::FileDialog::builder().title(t("Save settings to a file")).modal(true).initial_name(format!("linkctrl-settings-{}.json", today())).build();
        lock_ui::expect_return();
        let w2 = w.clone();
        let text = backup::write(&prefs::load(), &now_iso());
        d.save(Some(w.widget()), gio::Cancellable::NONE, move |r| {
            let Ok(file) = r else { return };
            let ok = file.path().is_some_and(|p| crate::data::save_as::write(&p, text.as_bytes()).is_ok());
            w2.toast(if ok { t("Settings saved") } else { t("Couldn't save the file") });
        });
    }));
    let w = win.clone();
    g.add(&nav_row(t("Restore settings from a file"), None, Some("document-open-symbolic"), move || {
        let d = gtk::FileDialog::builder().title(t("Restore settings from a file")).modal(true).build();
        let filter = gtk::FileFilter::new();
        filter.add_mime_type("application/json");
        filter.add_pattern("*.json");
        filter.set_name(Some("JSON"));
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        d.set_filters(Some(&filters));
        lock_ui::expect_return();
        let w2 = w.clone();
        d.open(Some(w.widget()), gio::Cancellable::NONE, move |r| {
            let Some(path) = r.ok().and_then(|f| f.path()) else { return };
            if std::fs::metadata(&path).map(|m| m.len() > backup::MAX_BYTES).unwrap_or(true) {
                w2.toast(t("That file is too big"));
                return;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            match backup::read(&text, &prefs::load()) {
                Err(e) => w2.toast(if e == backup::ReadError::TooNew { t("That settings file was made by a newer LinkCtrl. Update the app first.") } else { t("That isn't a LinkCtrl settings file") }),
                Ok(p) => {
                    let w3 = w2.clone();
                    widgets::confirm(w2.widget(), t("Replace your settings?"), Some(t("Your settings will be replaced by the ones in the file. Paired devices and the app lock stay as they are.")), t("Replace"), true, move || {
                        prefs::save(&p);
                        crate::theme::apply(&p.theme);
                        crate::theme::set_options(p.system_accent, p.reduce_transparency);
                        changed(&w3);
                        w3.toast(t("Settings restored"));
                    });
                }
            }
        });
    }));
    g
}

pub fn view(win: &Window) -> gtk::ScrolledWindow {
    let (sw, col) = widgets::page_column();
    let title = gtk::Label::builder().label(t("Settings")).css_classes(["page-title"]).xalign(0.0).margin_start(4).margin_top(4).margin_bottom(4).build();
    crate::ui::fit::number(&title, 44);
    col.append(&title);
    let w = win.clone();
    let p = prefs::load();
    let mut groups = vec![this_phone_group(&w, &p)];
    groups.extend(plugins_group(&w, &p));
    groups.extend([background_group(&w, &p), appearance_group(&w, &p), privacy_group(&w, &p), backup_group(&w)]);
    for g in groups {
        g.set_margin_top(14);
        col.append(&g);
    }
    sw
}
