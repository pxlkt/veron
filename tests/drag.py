"""A window with, from the top, a handle that moves it, a word to drag away and
a field that says how far a press on it has been dragged. A word dropped on it
is printed."""
import gi
gi.require_version("Gdk", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gtk, GLib


def say(*words):
    print(*words, flush=True)


loop = GLib.MainLoop()
w = Gtk.Window(decorated=False, default_width=400, default_height=300)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, homogeneous=True)

handle = Gtk.WindowHandle(child=Gtk.Label(label="title"))
box.append(handle)

word = Gtk.Label(label="word")
source = Gtk.DragSource(actions=Gdk.DragAction.COPY)
source.connect("prepare", lambda *_: Gdk.ContentProvider.new_for_value("a word"))
word.add_controller(source)
box.append(word)

field = Gtk.Label(label="field")
drag = Gtk.GestureDrag()
drag.connect("drag-update", lambda _, x, y: say("by", round(x), round(y)))
drag.connect("drag-end", lambda _, x, y: say("end", round(x), round(y)))
field.add_controller(drag)
box.append(field)

target = Gtk.DropTarget.new(str, Gdk.DragAction.COPY)
target.connect("drop", lambda _, value, x, y: say("dropped", value) or True)
w.add_controller(target)

w.set_child(box)
w.present()
GLib.timeout_add_seconds(40, loop.quit)
loop.run()
