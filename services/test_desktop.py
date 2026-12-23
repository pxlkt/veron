"""Run under dbus-run-session so the test owns only a private notification bus."""
import array
import json
import os
import struct
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from unittest.mock import patch
from pathlib import Path

from desktop import Gio, GLib, applications
import notices
import audio as audio_module
from audio import Audio, Sounds, decode


class ServicesTest(unittest.TestCase):
    @patch("audio.run")
    def test_route_restore(self, run):
        audio = Audio(lambda *a, **kw: None)
        stream = {"index": 7, "properties": {"application.process.id": "42", "object.serial": 9},
                  "volume": {"left": {"value": 100}, "right": {"value": 100}}, "sink": 2}
        audio.positions = {"42": 1}
        audio.route([stream])
        run.assert_called_with("pactl", "set-sink-input-volume", "7", "35", "100")
        stream["volume"]["left"]["value"] = 35
        audio.pid = 42
        audio.route([stream])
        run.assert_called_with("pactl", "set-sink-input-volume", "7", "100", "100")
        stream["volume"]["left"]["value"] = 100
        audio.filter = object()
        audio.route([stream])
        run.assert_called_with("pactl", "move-sink-input", "7", "veron.cinema")
        audio.filter = None
        audio.route([stream])
        run.assert_called_with("pactl", "move-sink-input", "7", "2")

    @patch("audio.run")
    def test_screen_volume(self, run):
        audio = Audio(lambda *a, **kw: None)
        audio.pid = os.getpid()
        with subprocess.Popen(["sleep", "5"]) as child:
            # Browsers play from a child of theirs.
            stream = {"index": 7, "properties": {"application.process.id": str(child.pid), "object.serial": 9},
                      "volume": {"left": {"value": 100}, "right": {"value": 80}}, "sink": 2}
            other = {"index": 8, "properties": {"application.process.id": "1", "object.serial": 10},
                     "volume": {"mono": {"value": 100}}, "sink": 2}

            def hear(left, right):
                run.assert_called_once_with("pactl", "set-sink-input-volume", str(stream["index"]), left, right)
                run.reset_mock()
                stream["volume"] = {"left": {"value": int(left)}, "right": {"value": int(right)}}
            audio.share = .5
            audio.route([stream, other])
            hear("50", "40")
            audio.route([stream, other])
            run.assert_not_called()
            # The app's next stream begins at that, and is no quieter for it.
            stream["index"], stream["properties"]["object.serial"] = 9, 11
            audio.route([stream, other])
            run.assert_not_called()
            audio.share = .2
            audio.route([stream, other])
            hear("20", "16")
            # Off the screen it is as it was.
            audio.pid = None
            audio.route([stream, other])
            hear("100", "80")
            # So is one that begins later as the last one was on the screen.
            stream["index"], stream["properties"]["object.serial"] = 11, 12
            stream["volume"] = {"left": {"value": 20}, "right": {"value": 16}}
            audio.route([stream, other])
            hear("100", "80")
            child.kill()

    def test_the_screens_app_is_heard_while_it_makes_sound(self):
        events = []
        audio = Audio(lambda event, **data: events.append(data) if event == "heard" else None)
        stream = {"index": 1, "corked": True, "sink": 0, "volume": {"l": {"value": 5}},
                  "properties": {"application.process.id": str(os.getpid())}}
        with patch("audio.run", side_effect=lambda *a: json.dumps([stream])):
            audio.pid = os.getpid()
            audio.refresh()
            self.assertEqual(events, [])
            stream["corked"] = False
            audio.refresh()
            audio.refresh()
            self.assertEqual(events, [{"on": True}])
            audio.pid = None
            audio.refresh()
            self.assertEqual(events, [{"on": True}, {"on": False}])

    def test_cinema_reports_missing_plugin(self):
        events = []
        with patch.dict(os.environ, {"LADSPA_PATH": "/nonexistent"}), patch("audio.run", return_value="[]") as run:
            audio = Audio(lambda event, **data: events.append((event, data)))
            self.assertEqual(events[-1], ("cinema", {"active": False,
                                                    "unavailable": "Install swh-plugins"}))
            audio.pid = 42
            with patch("audio.subprocess.Popen") as popen:
                audio.cinema(True)
                popen.assert_not_called()
            self.assertFalse(events[-1][1]["active"])
            run.assert_called()

    def test_apps_carry_their_window_class_and_program(self):
        with patch("desktop.emit") as emit:
            applications()
        for item in emit.call_args.kwargs["items"]:
            self.assertIsInstance(item["wm_class"], str)
            self.assertIsInstance(item["exec"], str)
            self.assertIsInstance(item["terminal"], bool)

    def test_mono_sounds_are_panned(self):
        sounds = Sounds(Path(audio_module.__file__).parent)
        sounds.cache["tick"] = (48000, 1, array.array("h", [1000, -1000]))
        with patch("audio.subprocess.Popen") as popen, patch("audio.threading.Thread") as thread:
            sounds.play("tick", 1.)
            self.assertIn("48000", popen.call_args.args[0])
            feed = thread.call_args.kwargs["target"]
            popen.return_value.stdin.__enter__.return_value = popen.return_value.stdin
            feed()
            written = popen.return_value.stdin.write.call_args.args[0]
            self.assertEqual(list(array.array("h", written)), [0, 1000, 0, -1000])

    def test_any_wav_decodes(self):
        def wav(kind, channels, rate, bits, body):
            fmt = struct.pack("<HHIIHH", kind, channels, rate, rate * channels * bits // 8,
                              channels * bits // 8, bits)
            chunks = b"fmt " + struct.pack("<I", len(fmt)) + fmt
            # An odd chunk before the audio is padded to an even length.
            chunks += b"LIST" + struct.pack("<I", 3) + b"abc\0"
            chunks += b"data" + struct.pack("<I", len(body)) + body
            return b"RIFF" + struct.pack("<I", 4 + len(chunks)) + b"WAVE" + chunks

        self.assertEqual(decode(wav(1, 1, 22050, 8, bytes([128, 255]))),
                         (22050, 1, array.array("h", [0, 127 << 8])))
        self.assertEqual(decode(wav(1, 2, 44100, 24, bytes([9, 0, 64, 9, 0, 192]))),
                         (44100, 2, array.array("h", [16384, -16384])))
        self.assertEqual(decode(wav(3, 1, 96000, 32, struct.pack("<2f", 1.5, -0.5))),
                         (96000, 1, array.array("h", [32767, -16383])))
        surround = struct.pack("<6h", 1, 2, 3, 4, 5, 6)
        self.assertEqual(decode(wav(1, 6, 48000, 16, surround)),
                         (48000, 2, array.array("h", [1, 2])))
        with self.assertRaises(ValueError):
            decode(b"OggS")

    def test_missing_sound_is_silent_and_a_broken_one_reported_once(self):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "place.wav").write_bytes(b"junk")
            sounds = Sounds(Path(folder))
            with patch("audio.subprocess.Popen") as popen, patch("sys.stderr") as stderr:
                for name in ("open", "place", "place"):
                    sounds.play(name, None)
                popen.assert_not_called()
                said = [str(c) for c in stderr.write.call_args_list]
                self.assertFalse(any("open" in c for c in said))
                self.assertEqual(sum("sound place" in c for c in said), 1)

    def test_launched_apps_cannot_reach_the_channel(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            (folder / "applications").mkdir()
            said = folder / "said"
            script = folder / "chatty.sh"
            # It prints junk, and looks at what it was given to read.
            script.write_text(f"echo junk; echo more junk >&2; cat > {said}.tmp; "
                              f"readlink /proc/$$/fd/* >> {said}.tmp; mv {said}.tmp {said}\n")
            (folder / "applications/chatty.desktop").write_text(
                f"[Desktop Entry]\nType=Application\nName=Chatty\nExec=sh {script}\n")
            env = dict(os.environ, XDG_DATA_HOME=str(folder), DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent")
            with subprocess.Popen([sys.executable, "-B", str(Path(__file__).with_name("desktop.py")), str(folder)],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  text=True, env=env) as helper:
                channel = {os.readlink(f"/proc/self/fd/{f.fileno()}") for f in (helper.stdin, helper.stdout)}
                helper.stdin.write('{"launch":"chatty.desktop"}\n')
                helper.stdin.flush()
                deadline = time.monotonic() + 10
                while not said.exists() and time.monotonic() < deadline:
                    time.sleep(0.02)
                output, _ = helper.communicate('{"quit":true}\n', timeout=10)
            self.assertFalse(channel & set(said.read_text().splitlines()))
            events = [json.loads(line)["event"] for line in output.splitlines()]
            self.assertIn("apps", events)

    @unittest.skipUnless(os.environ.get("VERON_PRIVATE_BUS"), "requires private test bus")
    def test_notifications_reach_both_the_desktop_and_veron(self):
        bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        info = Gio.DBusNodeInfo.new_for_xml("""<node><interface name="org.freedesktop.Notifications">
            <method name="Notify"><arg type="s"/><arg type="u"/><arg type="s"/><arg type="s"/><arg type="s"/>
            <arg type="as"/><arg type="a{sv}"/><arg type="i"/><arg type="u" direction="out"/></method></interface></node>""")
        got = []

        def desktop(conn, sender, path, interface, method, args, invocation):
            got.append(args.unpack()[3])
            invocation.return_value(GLib.Variant("(u)", (args.unpack()[1] or 70 + len(got),)))

        bus.register_object("/org/freedesktop/Notifications", info.interfaces[0], desktop)
        Gio.bus_own_name_on_connection(bus, notices.NAME, Gio.BusNameOwnerFlags.DO_NOT_QUEUE)
        said = []
        listener = notices.Notices(lambda event, **what: said.append(what))
        app = Gio.DBusConnection.new_for_address_sync(
            Gio.dbus_address_get_for_bus_sync(Gio.BusType.SESSION),
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION)
        loop = GLib.MainLoop()

        def notify(number, summary, hints, answered=lambda *_: None):
            app.call(notices.NAME, "/org/freedesktop/Notifications", notices.NAME, "Notify",
                     GLib.Variant("(susssasa{sv}i)", ("Example", number, "icon", summary, "", [], hints, -1)),
                     None, Gio.DBusCallFlags.NONE, 2000, None, answered)

        notify(0, "Test message", {"image-path": GLib.Variant("s", "file:///a%20b.png")})
        notify(71, "Changed", {"desktop-entry": GLib.Variant("s", "example")})
        # One that wants no answer.
        notify(0, "Bare", {}, None)
        end = time.monotonic() + 4
        GLib.timeout_add(20, lambda: len(said) < 3 and time.monotonic() < end or loop.quit())
        loop.run()
        self.assertEqual(got, ["Test message", "Changed", "Bare"])
        self.assertCountEqual([(n["id"], n["message"], n["icon"], n["image"]) for n in said],
                              [(71, "Test message", "icon", "file:/a b.png"), (71, "Changed", "example", ""),
                               (0, "Bare", "icon", "")])
        self.assertFalse(listener.bus.is_closed())
        self.assertFalse(listener.calls)


if __name__ == "__main__":
    unittest.main()
