import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gdk, GLib

css = Gtk.CssProvider()
css.load_from_data(b"""
window.idle { background-color: #0000ff; }
window.done { background-color: #00ff00; }
menu, menu menuitem {
    background-color: #ff0000;
    color: #ffffff;
    min-height: 28px;
    min-width: 160px;
}
""")
Gtk.StyleContext.add_provider_for_screen(
    Gdk.Screen.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
)

w = Gtk.Window(type=Gtk.WindowType.TOPLEVEL)
w.set_decorated(False)
w.set_default_size(240, 100)
w.move(100, 100)
w.get_style_context().add_class("idle")

box = Gtk.EventBox()
box.set_visible_window(False)
w.add(box)

menu = Gtk.Menu()

def on_activate(_item):
    w.get_style_context().remove_class("idle")
    w.get_style_context().add_class("done")
    print("MENU_ACTIVATED", flush=True)

for i in range(6):
    item = Gtk.MenuItem(label=f"Item {i}")
    item.connect("activate", on_activate)
    menu.append(item)
menu.show_all()

def on_press(_widget, event):
    menu.popup_at_widget(
        box, Gdk.Gravity.SOUTH_WEST, Gdk.Gravity.NORTH_WEST, event
    )
    return True

box.add_events(Gdk.EventMask.BUTTON_PRESS_MASK)
box.connect("button-press-event", on_press)

w.connect("destroy", Gtk.main_quit)
w.show_all()
GLib.timeout_add_seconds(12, Gtk.main_quit)
Gtk.main()
