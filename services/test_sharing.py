"""Screen sharing over a session bus of its own, from an app to veron or to
the desktop outside."""
import os
import subprocess
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

import gi

gi.require_version("Gio", "2.0")
import portal
import sharing
from gi.repository import Gio, GLib

DESKTOP = "test.Desktop"


class Desktop(portal.Backend):
    """The backend of the desktop outside."""

    def __init__(self, bus):
        self.calls = []
        super().__init__(bus, {"AvailableSourceTypes": 7, "AvailableCursorModes": 3, "version": 6})
        Gio.bus_own_name_on_connection(bus, DESKTOP, Gio.BusNameOwnerFlags.NONE, None, None)

    def call(self, method, args, answer):
        self.calls.append(method)
        self.args = args
        answer(0, {"restore_data": GLib.Variant("(suv)", ("KDE", 1, GLib.Variant("s", "x")))})

    def cancel(self, handle, session):
        self.calls.append("cancel")

    def end(self, session):
        self.calls.append("end")


class SharingTest(unittest.TestCase):
    def setUp(self):
        self.daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address"],
                                       stdout=subprocess.PIPE, text=True)
        self.address = self.daemon.stdout.readline().strip()
        self.said = []
        self.desktop = Desktop(self.connect())
        self.router_bus = self.connect()
        self.sharing = sharing.Sharing(self.connect(), lambda event, **data: self.said.append((event, data)))
        self.router = portal.Router(self.router_bus, DESKTOP)
        Gio.bus_own_name_on_connection(self.router_bus, portal.NAME, Gio.BusNameOwnerFlags.NONE, None, None)
        # The portal, and an app it speaks for.
        self.bus, self.app = self.connect(), self.connect()
        self.until(lambda: self.router.known["version"] == 6)

    def tearDown(self):
        self.daemon.terminate()
        self.daemon.wait()
        self.daemon.stdout.close()

    def connect(self):
        bus = Gio.DBusConnection.new_for_address_sync(
            self.address, Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
            | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        bus.set_exit_on_close(False)
        return bus

    def until(self, done):
        late = []
        timer = GLib.timeout_add(3000, lambda: late.append(1))
        while not done():
            self.assertFalse(late, "it never came")
            GLib.MainContext.default().iteration(True)
        if not late:
            GLib.source_remove(timer)

    def settle(self):
        """Let what was sent arrive."""
        waited = []
        GLib.timeout_add(150, lambda: waited.append(1))
        self.until(lambda: waited)

    def path(self, kind, token):
        return f"{portal.PATH}/{kind}/{self.app.get_unique_name()[1:].replace('.', '_')}/{token}"

    def ask(self, method, token, options={}):
        """Returns where the answer comes in."""
        args = [self.path("request", token), self.path("session", "s"), "app"]
        shape = "(oosa{sv})"
        if method == "Start":
            args, shape = args + [""], "(oossa{sv})"
        got = []

        def done(bus, result):
            try:
                got.append(bus.call_finish(result).unpack())
            except GLib.Error as error:
                got.append(error)
        self.bus.call(portal.NAME, portal.PATH, portal.CAST, method, GLib.Variant(shape, (*args, options)),
                      None, Gio.DBusCallFlags.NONE, 5000, None, done)
        return got

    def answer(self, *request):
        got = self.ask(*request)
        self.until(lambda: got)
        return got[0]

    def close(self, kind, token):
        interface = {"request": portal.REQUEST, "session": portal.SESSION}[kind]
        self.bus.call(portal.NAME, self.path(kind, token), interface, "Close", None, None,
                      Gio.DBusCallFlags.NONE, 5000, None, None)

    def watch(self):
        closed = []
        self.bus.signal_subscribe(portal.NAME, portal.SESSION, "Closed", self.path("session", "s"), None,
                                  Gio.DBusSignalFlags.NONE, lambda *_: closed.append(1))
        return closed

    def begin(self, inside=True, options={}):
        with patch("portal.inside", return_value=inside):
            self.assertEqual(self.answer("CreateSession", "a"), (0, {}) if inside else self.desktop_says)
        self.assertEqual(self.answer("SelectSources", "b", options)[0], 0)

    desktop_says = (0, {"restore_data": ("KDE", 1, "x")})

    def test_an_app_in_veron_gets_the_window_picked_there(self):
        self.begin(options={"persist_mode": GLib.Variant("u", 2), "types": GLib.Variant("u", 3)})
        got = self.ask("Start", "c")
        self.until(lambda: self.said)
        self.assertEqual(self.said, [("share", dict(id=1, pid=os.getpid(), what=None, view=True, windows=True))])
        self.settle()
        self.assertEqual(got, [], "the user takes their time")
        self.sharing.shared(dict(id=1, node=42, serial=99, size=[800, 600], what={"window": 5}))
        self.until(lambda: got)
        response, results = got[0]
        self.assertEqual(response, 0)
        self.assertEqual(results["streams"], [(42, {"size": (800, 600), "source_type": 2, "pipewire-serial": 99})])
        self.assertEqual(results["persist_mode"], 1)
        self.assertEqual(self.desktop.calls, [])
        # The app is done with it.
        self.close("session", "s")
        self.until(lambda: len(self.said) == 2)
        self.assertEqual(self.said[1], ("unshare", dict(id=1)))
        # It asks for the same again, and is not asked again.
        self.said.clear()
        vendor, version, picked = results["restore_data"]
        again = GLib.Variant("(suv)", (vendor, version, GLib.Variant("(ss)", picked)))
        self.begin(options={"restore_data": again})
        self.ask("Start", "c")
        self.until(lambda: self.said)
        self.assertEqual(self.said[0][1]["what"], {"window": 5})

    def test_the_user_declines_and_later_stops_it(self):
        self.begin()
        closed = self.watch()
        got = self.ask("Start", "c")
        self.until(lambda: self.said)
        self.assertEqual([self.said[0][1][kind] for kind in ("view", "windows")], [True, False])
        self.sharing.unshared(1)
        self.until(lambda: got)
        self.assertEqual((got[0], closed), ((1, {}), []))
        got = self.ask("Start", "d")
        self.until(lambda: len(self.said) == 2)
        self.sharing.shared(dict(id=1, node=42, serial=99, size=[8, 6], what="view"))
        self.until(lambda: got)
        self.assertEqual(got[0][1]["streams"][0][1]["source_type"], 1)
        self.sharing.unshared(1)
        self.until(lambda: closed)

    def test_the_app_gives_up_while_the_user_picks(self):
        self.begin()
        got = self.ask("Start", "c")
        self.until(lambda: self.said)
        self.close("request", "c")
        self.until(lambda: got)
        self.assertEqual((got[0][0], self.said[-1]), (1, ("unshare", dict(id=1))))

    def test_the_portal_goes(self):
        self.begin()
        self.ask("Start", "c")
        self.until(lambda: self.said)
        self.bus.close_sync()
        self.until(lambda: len(self.said) == 2)
        self.assertEqual(self.said[1][0], "unshare")

    def test_an_app_outside_gets_what_the_desktop_answers(self):
        self.begin(inside=False)
        self.assertEqual(self.answer("Start", "c"), self.desktop_says)
        self.assertEqual(self.desktop.args.unpack()[:3],
                         (self.path("request", "c"), self.path("session", "s"), "app"))
        closed = self.watch()
        self.desktop.closed(self.path("session", "s"))
        self.until(lambda: closed)
        self.assertEqual(self.said, [])

    def test_a_session_the_desktop_made_itself_is_the_desktops(self):
        self.assertEqual(self.answer("SelectSources", "b"), self.desktop_says)

    def test_who_is_inside(self):
        for display, inside in ("veron-0", True), ("wayland-0", False):
            child = subprocess.Popen([sys.executable, "-c", "input()"], stdin=subprocess.PIPE,
                                     env={"WAYLAND_DISPLAY": display})
            # Its environment is there once it runs.
            self.until(lambda: Path(f"/proc/{child.pid}/environ").read_bytes() == f"WAYLAND_DISPLAY={display}\0".encode()
                       or not GLib.timeout_add(5, lambda: False))
            self.assertEqual(portal.inside(child.pid), inside)
            child.communicate(b"\n")
        self.assertFalse(portal.inside(0))

    def test_the_backend_outside_is_the_desktops_own(self):
        folder = Path(self.enterContext(__import__("tempfile").TemporaryDirectory()))
        portals = folder / "xdg-desktop-portal/portals"
        portals.mkdir(parents=True)

        def write(name, desktop, *interfaces):
            (portals / f"{name}.portal").write_text(
                f"[portal]\nDBusName={name}\nInterfaces={';'.join(interfaces)}\nUseIn={desktop}\n")
        write(portal.NAME, "KDE;GNOME", portal.CAST)
        write("a.gnome", "GNOME", portal.CAST, "other")
        write("b.gtk", "KDE", "other")
        write("c.kde", "KDE", "other", portal.CAST)
        with patch("portal.GLib.get_user_data_dir", return_value=str(folder)), \
                patch("portal.GLib.get_system_data_dirs", return_value=[]):
            for desktop, backend in ("KDE", "c.kde"), ("ubuntu:GNOME", "a.gnome"), ("other", "a.gnome"):
                with patch.dict(os.environ, XDG_CURRENT_DESKTOP=desktop):
                    self.assertEqual(portal.outside(), backend)


if __name__ == "__main__":
    unittest.main()
