#!/usr/bin/env python3
# A fake notification server (org.freedesktop.Notifications) on the session bus; logs everything.
from gi.repository import Gio, GLib
XML = """<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s"/><arg type="u"/><arg type="s"/><arg type="s"/><arg type="s"/><arg type="as"/><arg type="a{sv}"/><arg type="i"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u"/></method>
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
<signal name="NotificationClosed"><arg type="u"/><arg type="u"/></signal>
</interface></node>"""
n = [0]
def call(c, sender, path, iface, method, params, inv):
    if method == "Notify":
        a = params.unpack()
        nid = a[1] or (n.__setitem__(0, n[0] + 1) or n[0])
        print("NOTIFY", nid, a[0], repr(a[3]), repr(a[4]), a[5], {k: v for k, v in a[6].items() if k == "desktop-entry"}, flush=True)
        inv.return_value(GLib.Variant("(u)", (nid,)))
    elif method == "CloseNotification":
        nid = params.unpack()[0]
        print("CLOSE", nid, flush=True)
        c.emit_signal(None, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "NotificationClosed", GLib.Variant("(uu)", (nid, 3)))
        inv.return_value(None)
    elif method == "GetCapabilities":
        inv.return_value(GLib.Variant("(as)", (["body", "actions", "body-markup"],)))
    else:
        inv.return_value(GLib.Variant("(ssss)", ("mock", "test", "1", "1.2")))
node = Gio.DBusNodeInfo.new_for_xml(XML)
Gio.bus_own_name(Gio.BusType.SESSION, "org.freedesktop.Notifications", 0, lambda c, name: c.register_object("/org/freedesktop/Notifications", node.interfaces[0], call, None, None), None, None)
GLib.MainLoop().run()
