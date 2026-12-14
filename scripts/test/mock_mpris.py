#!/usr/bin/env python3
# A fake MPRIS player on the session bus (test data only). Logs calls to stdout.
import sys
from gi.repository import Gio, GLib
NAME = sys.argv[1]
XML = """<node>
<interface name="org.mpris.MediaPlayer2"><property name="Identity" type="s" access="read"/></interface>
<interface name="org.mpris.MediaPlayer2.Player">
<method name="Play"/><method name="Pause"/><method name="PlayPause"/><method name="Stop"/><method name="Next"/><method name="Previous"/>
<method name="Seek"><arg type="x" direction="in"/></method>
<property name="PlaybackStatus" type="s" access="read"/><property name="Metadata" type="a{sv}" access="read"/>
<property name="Position" type="x" access="read"/><property name="Volume" type="d" access="readwrite"/>
<property name="CanPlay" type="b" access="read"/><property name="CanPause" type="b" access="read"/>
<property name="CanGoNext" type="b" access="read"/><property name="CanGoPrevious" type="b" access="read"/><property name="CanSeek" type="b" access="read"/>
</interface></node>"""
st = {"status": "Paused", "pos": 30_000_000, "vol": 0.5, "track": 0}
TRACKS = ["Test Track One", "Test Track Two"]
conn = None
def meta():
    return GLib.Variant("a{sv}", {"xesam:title": GLib.Variant("s", TRACKS[st["track"]]), "xesam:artist": GLib.Variant("as", ["Test Artist"]), "xesam:album": GLib.Variant("s", "Test Album"), "mpris:length": GLib.Variant("x", 200_000_000), "mpris:trackid": GLib.Variant("o", "/t/1")})
def changed(props):
    conn.emit_signal(None, "/org/mpris/MediaPlayer2", "org.freedesktop.DBus.Properties", "PropertiesChanged", GLib.Variant("(sa{sv}as)", ("org.mpris.MediaPlayer2.Player", props, [])))
def call(c, sender, path, iface, method, params, inv):
    print("CALL", iface, method, params.unpack(), flush=True)
    if method in ("Play", "PlayPause", "Pause", "Stop"):
        st["status"] = {"Play": "Playing", "Pause": "Paused", "Stop": "Stopped"}.get(method, "Paused" if st["status"] == "Playing" else "Playing")
        changed({"PlaybackStatus": GLib.Variant("s", st["status"])})
    elif method in ("Next", "Previous"):
        st["track"] = (st["track"] + 1) % 2
        changed({"Metadata": meta()})
    elif method == "Seek":
        st["pos"] = max(0, st["pos"] + params.unpack()[0])
    inv.return_value(None)
def get(c, sender, path, iface, prop):
    print("GET", prop, flush=True)
    return {"Identity": GLib.Variant("s", NAME), "PlaybackStatus": GLib.Variant("s", st["status"]), "Metadata": meta(), "Position": GLib.Variant("x", st["pos"]), "Volume": GLib.Variant("d", st["vol"]),
            "CanPlay": GLib.Variant("b", True), "CanPause": GLib.Variant("b", True), "CanGoNext": GLib.Variant("b", True), "CanGoPrevious": GLib.Variant("b", True), "CanSeek": GLib.Variant("b", True)}[prop]
def set_(c, sender, path, iface, prop, value):
    print("SET", prop, value.unpack(), flush=True)
    if prop == "Volume":
        st["vol"] = value.unpack()
    return True
node = Gio.DBusNodeInfo.new_for_xml(XML)
def acquired(c, name):
    global conn
    conn = c
    for i in node.interfaces:
        c.register_object("/org/mpris/MediaPlayer2", i, call, get, set_)
Gio.bus_own_name(Gio.BusType.SESSION, "org.mpris.MediaPlayer2." + NAME.lower().replace(" ", ""), 0, acquired, lambda *a: print("NAME OK", flush=True), lambda *a: print("NAME LOST", flush=True))
GLib.MainLoop().run()
