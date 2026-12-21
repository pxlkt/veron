"""Notifications, as the desktop veron runs in gets them.

org.freedesktop.Notifications belongs to that desktop, and taking it over
would break its own notifications. So veron listens on the session bus, on a
connection of its own that can do nothing else, to the calls apps make and
the answers with each one's number. That is the same on every desktop.
"""
import sys
import time
from collections import OrderedDict

from gi.repository import Gio, GLib

NAME = "org.freedesktop.Notifications"
BUS = "org.freedesktop.DBus"
# The bus sends nothing but these.
RULES = [f"type='method_call',interface='{NAME}',member='Notify'",
         f"type='method_return',sender='{NAME}'"]
SIGNATURE = "(susssasa{sv}i)"
# Calls whose answers are waited for. The oldest go first.
WAITING = 64


def notice(args):
    app, _, icon, summary, body, _, hints, _ = args
    image = hints.get("image-path", "")
    if image.startswith("file:///"):
        image = Gio.File.new_for_uri(image).get_path()
    return dict(app=app, icon=hints.get("desktop-entry") or icon or app, message=body or summary,
                time=time.strftime("%H:%M"), image="file:" + image if image.startswith("/") else "")


class Notices:
    def __init__(self, emit):
        self.emit = emit
        self.calls = OrderedDict()
        self.bus = Gio.DBusConnection.new_for_address_sync(
            Gio.dbus_address_get_for_bus_sync(Gio.BusType.SESSION),
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        self.name = self.bus.get_unique_name()
        self.bus.add_filter(self.receive)
        self.bus.call_sync(BUS, "/org/freedesktop/DBus", BUS + ".Monitoring", "BecomeMonitor",
                           GLib.Variant("(asu)", (RULES, 0)), None, Gio.DBusCallFlags.NONE, 2000)

    def receive(self, _, message, incoming):
        # What is said to veron itself goes on to GLib. The rest is only
        # overheard, and GLib would answer it.
        if not incoming or message.get_destination() == self.name:
            return message
        try:
            self.overhear(message)
        except (TypeError, ValueError, GLib.Error) as error:
            print("notification:", error, file=sys.stderr)
        return None

    def overhear(self, message):
        kind, body = message.get_message_type(), message.get_body()
        if kind == Gio.DBusMessageType.METHOD_CALL:
            # A desktop may hand the call on inside itself. Once is enough.
            to = message.get_destination() or ""
            if body and body.get_type_string() == SIGNATURE and (to == NAME or to.startswith(":")):
                said = notice(body.unpack())
                if message.get_flags() & Gio.DBusMessageFlags.NO_REPLY_EXPECTED:
                    self.emit("notification", id=0, **said)
                    return
                self.calls[message.get_sender(), message.get_serial()] = said
                while len(self.calls) > WAITING:
                    self.calls.popitem(last=False)
        elif kind == Gio.DBusMessageType.METHOD_RETURN:
            said = self.calls.pop((message.get_destination(), message.get_reply_serial()), None)
            if said and body and body.get_type_string() == "(u)":
                self.emit("notification", id=body.unpack()[0], **said)
