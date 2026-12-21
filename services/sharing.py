"""Apps in veron that want to show the user's screen to others: the user
is asked in the headset for their whole view, or which of veron's windows.

portal.py hands on what apps ask of the desktop portal. The picture itself is
a PipeWire stream that veron makes (src/share.rs), whose number the app gets.
"""
import itertools
import json
import uuid

from gi.repository import Gio, GLib
from portal import VERON, Backend, caller

# The kinds of picture there are: the user's whole view, or a window.
MONITOR, WINDOW = 1, 2
DECLINED = (1, {})
# Permission lasts as long as the app runs, at most.
WHILE_RUNNING = 1


class Sharing(Backend):
    def __init__(self, bus, emit):
        self.emit = emit
        self.numbers = itertools.count(1)
        # Each session's number for veron, what it was picked before, and who
        # waits for the user to pick.
        self.sessions = {}
        # Windows have the same numbers in every veron, so what one of them
        # promised says which it was.
        self.run = uuid.uuid4().hex
        super().__init__(bus, {"AvailableSourceTypes": MONITOR | WINDOW, "AvailableCursorModes": 7, "version": 4})
        Gio.bus_own_name_on_connection(bus, VERON, Gio.BusNameOwnerFlags.DO_NOT_QUEUE, None, None)

    def call(self, method, args, answer):
        handle, session, *_, options = args.unpack()
        if method == "CreateSession":
            self.sessions[session] = dict(id=next(self.numbers), pid=caller(self.bus, handle), what=None,
                                          kinds=MONITOR,
                                          keep=0, answer=None)
            return answer(0, {})
        share = self.sessions.get(session)
        if not share:
            return answer(2, {})
        if method == "SelectSources":
            # A screen, when the app does not say.
            share["kinds"] = options.get("types", MONITOR)
            share["keep"] = min(options.get("persist_mode", 0), WHILE_RUNNING)
            vendor, _, picked = options.get("restore_data", ("", 0, None))
            if vendor == "veron" and isinstance(picked, tuple) and picked[0] == self.run:
                share["what"] = json.loads(picked[1])
            return answer(0, {})
        share["answer"] = answer
        self.emit("share", id=share["id"], pid=share["pid"], what=share["what"],
                  view=bool(share["kinds"] & MONITOR), windows=bool(share["kinds"] & WINDOW))

    def cancel(self, handle, session):
        self.end(session)

    def end(self, session):
        """The app gave up, or is done."""
        share = self.sessions.pop(session, None)
        if share:
            self.emit("unshare", id=share["id"])
            self.reply(share, *DECLINED)

    @staticmethod
    def reply(share, *answer):
        waiting, share["answer"] = share["answer"], None
        if waiting:
            waiting(*answer)

    def find(self, number):
        return next(((s, share) for s, share in self.sessions.items() if share["id"] == number), (None, None))

    def shared(self, arg):
        """The user has picked something and its picture is there to be had."""
        GLib.idle_add(self._shared, arg)

    def _shared(self, arg):
        _, share = self.find(arg["id"])
        if share:
            kind = MONITOR if arg["what"] == "view" else WINDOW
            stream = {"size": GLib.Variant("(ii)", arg["size"]), "source_type": GLib.Variant("u", kind),
                      "pipewire-serial": GLib.Variant("t", arg["serial"])}
            results = {"streams": GLib.Variant("a(ua{sv})", [(arg["node"], stream)]),
                       "persist_mode": GLib.Variant("u", share["keep"])}
            if share["keep"]:
                picked = GLib.Variant("(ss)", (self.run, json.dumps(arg["what"])))
                results["restore_data"] = GLib.Variant("(suv)", ("veron", 1, picked))
            self.reply(share, 0, results)

    def unshared(self, number):
        """The user would rather not, or has stopped it."""
        GLib.idle_add(self._unshared, number)

    def _unshared(self, number):
        session, share = self.find(number)
        if share:
            if share["answer"]:
                self.reply(share, *DECLINED)
            else:
                del self.sessions[session]
                self.closed(session)
