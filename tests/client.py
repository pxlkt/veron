import os
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib

loop = GLib.MainLoop()
w = Gtk.Window(decorated=False, default_width=240, default_height=100)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, homogeneous=True)
box.append(Gtk.Entry())
box.append(Gtk.DropDown.new_from_strings(["item " + str(i) for i in range(12)]))
w.set_child(box)
if os.getenv("VERON_TEST_FULLSCREEN"):
    w.fullscreen()
w.present()
GLib.timeout_add_seconds(40, loop.quit)
loop.run()
