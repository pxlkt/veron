#!/usr/bin/env python3
"""Sends each app's request to share the screen to the desktop the app is in.

Apps ask xdg-desktop-portal, which has one backend for all of them. This is
that backend, and it decides nothing: a request from an app inside veron goes
to veron, which shows its own windows to pick from (sharing.py), and any
other to the backend of the desktop outside, as if this were not here.

The session bus starts it when it is first wanted. scripts/portal.py puts it
in place.
"""
import os
import sys
from configparser import ConfigParser
from configparser import Error as Unreadable
from pathlib import Path

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

NAME = "org.freedesktop.impl.portal.desktop.veron"
# Where a running veron answers.
VERON = "pxl.veron.ScreenCast"
PATH = "/org/freedesktop/portal/desktop"
CAST = "org.freedesktop.impl.portal.ScreenCast"
REQUEST = "org.freedesktop.impl.portal.Request"
SESSION = "org.freedesktop.impl.portal.Session"
# The answer to a request that went wrong.
FAILED = (2, {})
# The name of veron's Wayland sockets begins with this (src/host.rs).
SOCKET = b"WAYLAND_DISPLAY=veron"
# People take their time to choose.
FOREVER = GLib.MAXINT
CALL = """<method name="%s"><arg type="o" name="handle" direction="in"/>
<arg type="o" name="session_handle" direction="in"/><arg type="s" name="app_id" direction="in"/>%s
<arg type="a{sv}" name="options" direction="in"/><arg type="u" name="response" direction="out"/>
<arg type="a{sv}" name="results" direction="out"/></method>"""
INTERFACES = Gio.DBusNodeInfo.new_for_xml(f"""<node><interface name="{CAST}">
{CALL % ("CreateSession", "")}{CALL % ("SelectSources", "")}
{CALL % ("Start", '<arg type="s" name="parent_window" direction="in"/>')}
<property name="AvailableSourceTypes" type="u" access="read"/>
<property name="AvailableCursorModes" type="u" access="read"/>
<property name="version" type="u" access="read"/></interface>
<interface name="{REQUEST}"><method name="Close"/></interface>
<interface name="{SESSION}"><method name="Close"/><signal name="Closed"/>
<property name="version" type="u" access="read"/></interface></node>""")
RESULTS = GLib.VariantType("(ua{sv})")


class Backend:
    """The D-Bus side of a screen share backend. A subclass answers `call`,
    and hears of what the app gives up in `cancel` and `end`."""

    def __init__(self, bus, properties):
        self.bus = bus
        self.properties = properties
        self.exported = {}
        self.callers = {}
        self.export(PATH, CAST, self.asked, properties)

    def export(self, path, interface, called, properties=None):
        properties = properties or {"version": 1}
        self.exported[path] = self.bus.register_object(
            path, INTERFACES.lookup_interface(interface), called,
            lambda _bus, _sender, _path, _interface, name: GLib.Variant("u", properties[name]), None)

    def withdraw(self, path):
        if path in self.exported:
            self.bus.unregister_object(self.exported.pop(path))

    def asked(self, _bus, sender, _path, _interface, method, args, invocation):
        # Apps' requests end with the portal that handed them on.
        if sender not in self.callers:
            self.callers[sender] = Gio.bus_watch_name_on_connection(
                self.bus, sender, Gio.BusNameWatcherFlags.NONE, None, lambda *_: self.left(sender))
        handle, session = args[0], args[1]

        def answer(response, results):
            self.withdraw(handle)
            if method == "CreateSession" and response:
                self.close(session)
            invocation.return_value(GLib.Variant("(ua{sv})", (response, results)))

        def give_up(*call):
            call[-1].return_value(None)
            self.withdraw(handle)
            self.cancel(handle, session)

        def close(*call):
            call[-1].return_value(None)
            self.close(session)

        self.export(handle, REQUEST, give_up)
        if method == "CreateSession":
            self.export(session, SESSION, close)
        self.call(method, args, answer)

    def close(self, session):
        """The app is done with the session."""
        self.withdraw(session)
        self.end(session)

    def closed(self, session):
        """The session is over from this side, and the app is told."""
        if session in self.exported:
            self.bus.emit_signal(None, session, SESSION, "Closed", None)
            self.withdraw(session)

    def left(self, sender):
        Gio.bus_unwatch_name(self.callers.pop(sender))
        for path in [p for p in self.exported if p.startswith(PATH + "/session/")]:
            self.close(path)


def caller(bus, handle):
    """The process an app's request comes from. The portal names the request
    after the app's connection: .../request/1_234/token is from :1.234."""
    name = ":" + handle.split("/")[-2].replace("_", ".")
    return bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
                         "GetConnectionUnixProcessID", GLib.Variant("(s)", (name,)), None,
                         Gio.DBusCallFlags.NONE, 2000).unpack()[0]


def inside(pid):
    """Whether the process was started in a veron."""
    try:
        environment = Path(f"/proc/{pid}/environ").read_bytes()
    except OSError:
        return False
    return any(entry.startswith(SOCKET) for entry in environment.split(b"\0"))


def outside():
    """The backend that the desktop outside uses for this by itself."""
    desktops = os.environ.get("XDG_CURRENT_DESKTOP", "").casefold().split(":")
    found = {}
    for folder in [GLib.get_user_data_dir(), *GLib.get_system_data_dirs()]:
        for file in sorted(Path(folder, "xdg-desktop-portal/portals").glob("*.portal")):
            portal = ConfigParser(interpolation=None)
            try:
                portal.read(file)
                name = portal["portal"]["DBusName"]
                if name == NAME or CAST not in portal["portal"]["Interfaces"].split(";"):
                    continue
            except (KeyError, OSError, UnicodeError, Unreadable):
                continue
            for desktop in portal["portal"].get("UseIn", "").casefold().split(";"):
                found.setdefault(desktop, name)
    return next((found[d] for d in desktops if d in found), next(iter(found.values()), None))


class Router(Backend):
    def __init__(self, bus, backend, ready=lambda: None):
        self.outside = backend
        self.ready = ready
        # Where each session lives, and the subscription to its end.
        self.sessions = {}
        # What apps are told they may ask for is what the desktop outside
        # can do. veron offers its windows whatever they ask for.
        self.known = {"AvailableSourceTypes": 3, "AvailableCursorModes": 7, "version": 4}
        super().__init__(bus, self.known)
        if backend:
            bus.call(backend, PATH, "org.freedesktop.DBus.Properties", "GetAll", GLib.Variant("(s)", (CAST,)),
                     None, Gio.DBusCallFlags.NONE, 5000, None, self.learn)
        else:
            ready()

    def learn(self, bus, result):
        try:
            said = bus.call_finish(result).unpack()[0]
            self.known.update((k, v) for k, v in said.items() if k in self.known)
        except GLib.Error as error:
            print("screen sharing outside veron:", error.message, file=sys.stderr)
        self.ready()

    def place(self, handle):
        """Who answers the app that makes this request."""
        try:
            if inside(caller(self.bus, handle)) and self.bus.call_sync(
                    "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner",
                    GLib.Variant("(s)", (VERON,)), None, Gio.DBusCallFlags.NONE, 2000).unpack()[0]:
                return VERON
        except (GLib.Error, IndexError) as error:
            print("screen sharing:", error, file=sys.stderr)
        return self.outside

    def call(self, method, args, answer):
        handle, session = args[0], args[1]
        if method == "CreateSession":
            place = self.place(handle)
            watch = self.bus.signal_subscribe(place, SESSION, "Closed", session, None, Gio.DBusSignalFlags.NONE,
                                              lambda *_: self.over(session))
            self.sessions[session] = (place, watch)
        # A session made elsewhere is one of the desktop's own, such as a
        # remote desktop's, which adds a screen to it here.
        place = self.sessions.get(session, (self.outside,))[0]
        if not place:
            return answer(*FAILED)

        def done(bus, result):
            try:
                said = bus.call_finish(result)
                answer(said.get_child_value(0).get_uint32(),
                       {k: v for k, v in entries(said.get_child_value(1))})
            except GLib.Error as error:
                print("screen sharing:", error.message, file=sys.stderr)
                answer(*FAILED)
        self.bus.call(place, PATH, CAST, method, args, RESULTS, Gio.DBusCallFlags.NONE, FOREVER, None, done)

    def cancel(self, handle, session):
        self.tell(self.sessions.get(session, (self.outside,))[0], handle, REQUEST)

    def end(self, session):
        place = self.forget(session)
        if place:
            self.tell(place, session, SESSION)

    def over(self, session):
        self.forget(session)
        self.closed(session)

    def forget(self, session):
        place, watch = self.sessions.pop(session, (None, None))
        if watch is not None:
            self.bus.signal_unsubscribe(watch)
        return place

    def tell(self, place, path, interface):
        if place:
            self.bus.call(place, path, interface, "Close", None, None, Gio.DBusCallFlags.NO_AUTO_START, 5000,
                          None, None)


def entries(results):
    """What a dictionary holds, each value as it came."""
    for i in range(results.n_children()):
        entry = results.get_child_value(i)
        yield entry.get_child_value(0).get_string(), entry.get_child_value(1).get_variant()


def main():
    loop = GLib.MainLoop()
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    # The portal reads what can be asked for as soon as it is found.
    router = Router(bus, outside(), lambda: Gio.bus_own_name_on_connection(
        bus, NAME, Gio.BusNameOwnerFlags.NONE, None, lambda *_: loop.quit()))
    bus.connect("closed", lambda *_: loop.quit())
    loop.run()
    del router


if __name__ == "__main__":
    main()
