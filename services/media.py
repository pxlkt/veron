"""What is playing: the session's MPRIS players."""
import threading
import time

from gi.repository import Gio, GLib
import pictures

DBUS = "org.freedesktop.DBus"
PROPERTIES = DBUS + ".Properties"
MPRIS = "org.mpris.MediaPlayer2"
PLAYER = MPRIS + ".Player"
# It stands in for other players, which are there themselves.
PROXY = MPRIS + ".playerctld"
SECOND = 1000000
JUMP = 10 * SECOND
VOLUME_STEP = 0.05
# A paused player is still going on for this long.
LINGER = 300


def call(bus, dest, path, iface, method, params=None):
    return bus.call_sync(dest, path, iface, method, params, None,
                         Gio.DBusCallFlags.NONE, 600, None).unpack()


def daemon(bus, method, *args):
    params = GLib.Variant("(s)", args) if args else None
    return call(bus, DBUS, "/org/freedesktop/DBus", DBUS, method, params)[0]


def picture(url):
    if url.startswith("file://"):
        return Gio.File.new_for_uri(url).get_path() or ""
    return pictures.fetch(url)


class Media:
    """Tells of every player that plays, or lately did, and of the one whose
    window is on the theater screen."""

    def __init__(self, bus, emit):
        self.bus, self.emit = bus, emit
        self.screen = None
        self.owners = {}  # what veron calls each player: its unique bus name
        self.played = {}  # when each was last heard playing
        self.told = None
        self.lock = threading.RLock()

    def select(self, pid):
        with self.lock:
            self.screen = pid
        self.update()

    def invoke(self, owner, interface, method, params=None):
        return call(self.bus, owner, "/org/mpris/MediaPlayer2", interface, method, params)

    def properties(self, owner, interface):
        return self.invoke(owner, PROPERTIES, "GetAll", GLib.Variant("(s)", (interface,)))[0]

    def look(self):
        """Every player there is: its unique name, process and properties."""
        found = []
        for name in daemon(self.bus, "ListNames"):
            if not name.startswith(MPRIS + ".") or name == PROXY:
                continue
            try:
                owner = daemon(self.bus, "GetNameOwner", name)
                pid = daemon(self.bus, "GetConnectionUnixProcessID", owner)
                props = self.properties(owner, PLAYER)
                app = self.properties(owner, MPRIS)
            except GLib.Error:
                continue  # it left, or does not answer
            # Plasma's browser extension speaks for the browser it is in.
            whose = props.get("Metadata", {}).get("kde:pid")
            found.append((owner, whose or pid, bool(whose), props, app))
        own = {pid for _, pid, spoken_for, _, _ in found if not spoken_for}
        return [(owner, pid, props, app) for owner, pid, spoken_for, props, app in found
                if not (spoken_for and pid in own)]

    def update(self):
        if not self.bus:
            return
        with self.lock:
            try:
                found = self.look()
            except GLib.Error:
                found = []
            now = time.monotonic()
            known = {owner: number for number, owner in self.owners.items()}
            items = []
            for owner, pid, props, app in found:
                number = known.get(owner) or max(self.owners, default=0) + 1
                self.owners[number] = owner
                playing = props.get("PlaybackStatus") == "Playing"
                if playing:
                    self.played[owner] = now
                screen = self.screen is not None and pid == self.screen
                if not screen and now - self.played.get(owner, -LINGER) >= LINGER:
                    continue
                about = props.get("Metadata", {})
                name = app.get("Identity", "")
                items.append(dict(
                    id=number, screen=screen, playing=playing,
                    app=name, icon=app.get("DesktopEntry") or name,
                    title=about.get("xesam:title", ""),
                    artist=", ".join(about.get("xesam:artist", [])),
                    art=picture(about.get("mpris:artUrl", "")),
                    position=max(0, props.get("Position", 0) // SECOND),
                    length=max(0, about.get("mpris:length", 0) // SECOND),
                    skips=bool(props.get("CanGoNext")),
                    seeks=bool(props.get("CanSeek")),
                    volume="Volume" in props))
            here = {owner for owner, *_ in found}
            self.owners = {n: o for n, o in self.owners.items() if o in here}
            self.played = {o: t for o, t in self.played.items() if o in here}
            if items != self.told:
                self.told = items
                self.emit("media", items=items)

    def action(self, arg):
        with self.lock:
            owner = self.owners.get(arg["id"])
            if not owner:
                return
            action = arg["action"]
            plain = dict(toggle="PlayPause", next="Next", previous="Previous")
            if action in plain:
                self.invoke(owner, PLAYER, plain[action])
            elif action in ("back", "forward"):
                by = -JUMP if action == "back" else JUMP
                self.invoke(owner, PLAYER, "Seek", GLib.Variant("(x)", (by,)))
            elif action in ("quieter", "louder"):
                name = (PLAYER, "Volume")
                was = self.invoke(owner, PROPERTIES, "Get", GLib.Variant("(ss)", name))[0]
                step = VOLUME_STEP if action == "louder" else -VOLUME_STEP
                level = GLib.Variant("d", max(0., min(1., was + step)))
                self.invoke(owner, PROPERTIES, "Set", GLib.Variant("(ssv)", (*name, level)))
        self.update()
