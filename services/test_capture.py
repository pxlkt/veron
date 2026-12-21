import unittest
from fractions import Fraction
from pathlib import Path
from unittest.mock import patch

import capture


class CaptureTest(unittest.TestCase):
    def test_smooth_comes_before_sharp_and_sharp_before_small(self):
        full, sharp = ("nv12", 1920, 1080, Fraction(60)), ("nv12", 3840, 2160, Fraction(30))
        small, squeezed = ("yuyv422", 640, 480, Fraction(60)), ("mjpeg", 1920, 1080, Fraction(60))
        self.assertEqual(capture.best([small, sharp, squeezed, full]), full)
        self.assertEqual(capture.best([small, ("yuyv422", 1920, 1080, Fraction(5)), squeezed]), squeezed)
        self.assertEqual(capture.best([small, sharp]), sharp)
        self.assertIsNone(capture.best([]))

    def test_its_sound_is_on_the_same_hardware(self):
        usb = "/devices/pci0000:00/0000:08:00.0/usb6/6-"

        def source(name, port, **more):
            return dict(name=name, properties={"sysfs.path": f"{usb}{port}:1.2/sound/card4"}, **more)
        sources = [source("microphone", "2/6-2"), source("other", "11/6-11"),
                   source("played", "1/6-1", monitor_source="speaker"), source("card", "1/6-1"),
                   dict(name="virtual", properties={})]
        with patch("capture.hardware", return_value=Path(f"/sys{usb}1")):
            self.assertEqual(capture.sound("video0", sources), "card")
            self.assertIsNone(capture.sound("video0", sources[:3]))

    def test_a_window_that_could_not_open_is_told_of_and_a_closed_one_is_not(self):
        said = []
        captures = capture.Captures(lambda event, **data: said.append((event, data)))
        mode = ("nv12", 1920, 1080, Fraction(60000, 1001))

        class Child:
            pid, returncode = 7, None

            def poll(self):
                return self.returncode
        child = Child()
        with patch("capture.os.listdir", return_value=["radio0", "video0", "video1"]), \
                patch("capture.look", side_effect=lambda node: ("Card", mode) if node == "/dev/video0" else None), \
                patch("capture.shutil.which"), patch("capture.run", return_value="[]"), \
                patch("capture.subprocess.Popen", return_value=child):
            captures.refresh()
            card = dict(id="video0", name="Card", note="1920 × 1080, 60 fps", pid=None)
            self.assertEqual(said, [("captures", {"items": [card]})])
            for code, notices in (0, 0), (2, 1):
                said.clear()
                child.returncode = None
                captures.show("video0")
                self.assertEqual(said[-1][1]["items"][0]["pid"], 7)
                self.assertEqual(captures.pids(), {"7"})
                child.returncode = code
                captures.refresh()
                self.assertEqual(said[-1][1]["items"], [card])
                self.assertEqual(sum(event == "notification" for event, _ in said), notices)


if __name__ == "__main__":
    unittest.main()
