// SPDX-License-Identifier: GPL-3.0-only
//! Small helpers over GDBus for the plugins: calls, properties and signals on the session and
//! system buses, all on the GTK main loop.

use gtk::gio;
use gtk::glib::{self, Variant};
use gtk::prelude::*;

pub fn session() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()
}

pub fn system() -> Option<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()
}

pub async fn call(conn: &gio::DBusConnection, dest: &str, path: &str, iface: &str, method: &str, args: Option<&Variant>) -> Result<Variant, glib::Error> {
    conn.call_future(Some(dest), path, iface, method, args, None, gio::DBusCallFlags::NONE, 10_000).await
}

/// A property's value (unwrapped from its variant).
pub async fn prop(conn: &gio::DBusConnection, dest: &str, path: &str, iface: &str, name: &str) -> Option<Variant> {
    let r = call(conn, dest, path, "org.freedesktop.DBus.Properties", "Get", Some(&(iface, name).to_variant())).await.ok()?;
    r.child_value(0).as_variant()
}

/// All properties of an interface, as a dictionary variant (a{sv}).
pub async fn props(conn: &gio::DBusConnection, dest: &str, path: &str, iface: &str) -> Option<glib::VariantDict> {
    let r = call(conn, dest, path, "org.freedesktop.DBus.Properties", "GetAll", Some(&(iface,).to_variant())).await.ok()?;
    Some(glib::VariantDict::new(Some(&r.child_value(0))))
}

pub async fn set_prop(conn: &gio::DBusConnection, dest: &str, path: &str, iface: &str, name: &str, value: Variant) -> bool {
    call(conn, dest, path, "org.freedesktop.DBus.Properties", "Set", Some(&(iface, name, value).to_variant())).await.is_ok()
}

pub fn dict_str(d: &glib::VariantDict, k: &str) -> Option<String> {
    d.lookup_value(k, None).and_then(|v| v.get::<String>().or_else(|| v.as_variant().and_then(|x| x.get::<String>())))
}

pub fn dict_get<T: FromVariant>(d: &glib::VariantDict, k: &str) -> Option<T> {
    d.lookup_value(k, None).and_then(|v| v.get::<T>().or_else(|| v.as_variant().and_then(|x| x.get::<T>())))
}

/// Calls `f(sender, path, member, args)` for every matching signal. Keep the returned ID to stop.
pub fn subscribe(conn: &gio::DBusConnection, sender: Option<&str>, iface: Option<&str>, member: Option<&str>, path: Option<&str>, f: impl Fn(&str, &str, &str, &Variant) + 'static) -> gio::SignalSubscriptionId {
    #[allow(deprecated)]
    conn.signal_subscribe(sender, iface, member, path, None, gio::DBusSignalFlags::NONE, move |_, sender, path, _, member, args| f(sender, path, member, args))
}
