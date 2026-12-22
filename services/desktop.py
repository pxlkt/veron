"""Session services for veron: app catalog, notifications, media, calls,
T3 Code's threads and audio.

stdin and stdout are the private channel to veron, one JSON object per line.
They are taken off descriptors 0 and 1 at the start, so that nothing launched
from here can read or write them.
Requests are {name: argument}; events are {"event": name, ...}. The Rust side
of the protocol is src/ui/shell/services.rs. argv[1] is the sounds directory.
"""
import json
import os
import re
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib
import pictures
from audio import Audio, Sounds
from capture import Captures
from discord import Discord
from media import Media
from microphones import Microphones
from notices import Notices
from sharing import Sharing
from steam import Steam
from t3 import Threads

STEAM_GAME = re.compile(r"\bsteam steam://rungameid/(\d+)$")
output = threading.Lock()
channel = sys.stdout


def take_channel():
    """Move the channel to descriptors children do not inherit. What is left
    on 0 and 1 is an empty input, and the log. Where that is the journal,
    GLib gives each app a stream under its own name."""
    global channel
    requests = os.fdopen(os.dup(0), encoding="utf-8")
    channel = os.fdopen(os.dup(1), "w", encoding="utf-8")
    nothing = os.open(os.devnull, os.O_RDONLY)
    os.dup2(nothing, 0)
    os.close(nothing)
    os.dup2(2, 1)
    return requests


def emit(event, **data):
    with output:
        print(json.dumps(dict(event=event, **data)), file=channel, flush=True)


def applications():
    entries = {a.get_id(): a for a in Gio.AppInfo.get_all() if a.get_id() and a.should_show()}
    items = []
    for key, app in entries.items():
        icon = app.get_icon()
        name = icon.get_names()[0] if isinstance(icon, Gio.ThemedIcon) else key[:-8]
        if isinstance(icon, Gio.FileIcon):
            name = "file:" + icon.get_file().get_path()
        # Only desktop entries name the X11 class of their windows.
        wm_class = getattr(app, "get_startup_wm_class", lambda: None)()
        # Steam's entry for a game, which says neither.
        game = STEAM_GAME.search(app.get_commandline() or "")
        game = int(game[1]) if game else None
        if game:
            wm_class = wm_class or f"steam_app_{game}"
        # The program it runs, so veron can tell when it is already open
        # on the host desktop.
        items.append(dict(id=key, name=app.get_display_name(), icon=name, wm_class=wm_class or "",
                          exec=app.get_executable() or "", game=game,
                          terminal="TerminalEmulator" in (app.get_categories() or "").split(";")))
    emit("apps", items=sorted(items, key=lambda v: v["name"].casefold()))
    return entries


def main():
    requests = take_channel()
    loop = GLib.MainLoop()
    apps = applications()
    try:
        bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    except GLib.Error as error:
        print(error, file=sys.stderr)
        bus = None
    notices = None
    try:
        notices = Notices(emit)
    except GLib.Error as error:
        print("notifications:", error, file=sys.stderr)
    sharing = bus and Sharing(bus, emit)
    media = Media(bus, emit)
    discord = Discord(emit)
    threads = Threads(emit)
    audio = Audio(emit)
    captures = Captures(emit)
    microphones = Microphones(captures.pids)
    sounds = Sounds(Path(sys.argv[1]))
    steam = Steam(emit)

    def nested():
        context = Gio.AppLaunchContext()
        for k in ("DISPLAY", "WAYLAND_DISPLAY"):
            if k in os.environ:
                context.setenv(k, os.environ[k])
        return context

    def launch(key):
        # Launch only entries from our own GIO catalog. Pass the nested displays.
        apps[key].launch([], nested())

    def folder(path):
        Gio.AppInfo.launch_default_for_uri(Path(path).as_uri(), nested())

    def page(url):
        Gio.AppInfo.launch_default_for_uri(url, nested())

    def screen(arg):
        media.select(arg["pid"])
        audio.screen(arg["pid"])

    handlers = {
        "launch": launch,
        "folder": folder,
        "page": page,
        "sound": lambda arg: sounds.play(arg["name"], arg["pan"]),
        "screen": screen,
        "media": media.action,
        "call": discord.action,
        "threads": lambda arg: threads.connect(),
        "thread": threads.open,
        "cinema": audio.cinema,
        "volume": audio.volume,
        "positions": audio.place,
        "dictating": microphones.dictating,
        "capture": captures.show,
        "games": lambda arg: steam.tell(),
        "shared": lambda arg: sharing.shared(arg),
        "unshared": lambda number: sharing.unshared(number),
        "play": lambda arg: steam.play(arg["id"], arg["anyway"]),
    }

    def commands():
        try:
            steam.tell()
            for line in requests:
                try:
                    (name, arg), = json.loads(line).items()
                    if name == "quit":
                        break
                    handlers[name](arg)
                except (KeyError, TypeError, GLib.Error, OSError, ValueError,
                        subprocess.SubprocessError) as error:
                    print("veron service:", error, file=sys.stderr)
        finally:
            loop.quit()

    def refresh():
        while True:
            media.update()
            discord.refresh()
            audio.refresh()
            microphones.refresh()
            captures.refresh()
            time.sleep(0.5)

    threading.Thread(target=commands, daemon=True).start()
    threading.Thread(target=refresh, daemon=True).start()
    threading.Thread(target=discord.run, daemon=True).start()
    threading.Thread(target=threads.run, daemon=True).start()
    pictures.prune()
    # systemd ends this along with veron; what was changed is still put back.
    signal.signal(signal.SIGTERM, lambda *_: loop.quit())
    try:
        loop.run()
    finally:
        captures.close()
        microphones.close()
        audio.close()


if __name__ == "__main__":
    main()
