// SPDX-License-Identifier: GPL-3.0-only
// The shared Ctrl file: not every app uses all of it (set_radius, set_backdrop).
mod title_slot;
pub mod unreadable;
#[allow(dead_code)]
pub mod blurbar;
pub mod release;
#[cfg(feature = "testhooks")]
pub mod soak;
#[cfg(feature = "testhooks")]
pub mod frametest;
pub mod fit;
pub mod device;
pub mod devices;
pub mod home;
pub mod cover;
pub mod calm;
pub mod inview;
pub mod passing;
pub mod room;
pub mod slider;
pub mod lock;
pub mod remote;
pub mod number;
pub mod settings;
#[cfg(feature = "testhooks")]
pub mod testhooks;
pub mod sharesheet;
pub mod tools;
pub mod touchpad;
pub mod touchtext;
pub mod hint;
pub mod widgets;
pub mod window;
pub mod you;

use window::Window;

/// Opens a screen by name: from a notification, after unlocking, or for testing
/// (LINKCTRL_PAGE=device:ID|touchpad:ID|presenter:ID|commands:ID|volume:ID|notifications|commands-local|you|lock|pin|pair:ID|ring).
pub fn open_target(win: &Window, target: &str) {
    let (kind, arg) = target.split_once(':').unwrap_or((target, ""));
    let first = || win.device_list().into_iter().find(|d| d.paired).map(|d| d.id).unwrap_or_default();
    let id = if arg.is_empty() { first() } else { arg.to_string() };
    match kind {
        "device" => device::open(win, &id),
        "touchpad" => touchpad::open(win, &id, false),
        "presenter" => touchpad::open(win, &id, true),
        "commands" => tools::commands(win, &id),
        "volume" => tools::volume(win, &id),
        "notifications" => settings::notification_apps(win),
        "commands-local" => settings::local_commands(win),
        "plugins" => device::plugins_page(win, &id),
        "you" => you::open(win),
        "lock" => lock::lock_screen(win),
        "pin" => lock::pin_request(win, lock::Request::Enable, || {}),
        "pair" => device::pair_dialog(win, &id),
        "ring" if crate::test_mode() => crate::plugins::findmyphone::ring(win, &id),
        "share" => sharesheet::open(win, sharesheet::waiting()),
        "reply" => crate::plugins::notifications::reply(win, arg),
        "toast" if crate::test_mode() => win.toast("A message that is long enough to wrap over two lines"),
        _ => {}
    }
}
