"""Windows like a Proton game's: a small one that gives way to the game's own.
Told on stdin, the newest goes fullscreen or borderless and back, and the
oldest closes."""
import sys
import gi
gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk

GLib.set_prgname(sys.argv[1])
Gdk.set_program_class(sys.argv[1])


def window(width, height):
    w = Gtk.Window(type=Gtk.WindowType.TOPLEVEL)
    w.set_wmclass(sys.argv[1], sys.argv[1])
    w.set_decorated(False)
    w.set_default_size(width, height)
    w.show_all()
    return w


windows = [window(320, 180)]


def told(source, _):
    what = source.readline().strip()
    if what == "main":
        windows.append(window(800, 600))
    elif what == "full":
        windows[-1].fullscreen()
    elif what == "window":
        windows[-1].unfullscreen()
    elif what == "borderless":
        windows[-1].resize(1600, 900)
    elif windows:
        windows.pop(0).destroy()
    return True


GLib.io_add_watch(sys.stdin, GLib.IO_IN, told)
Gtk.main()
