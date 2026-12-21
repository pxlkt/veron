import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import microphones
from microphones import OWN, Microphones


def stream(index, name, source=1, mute=False, **props):
    return {"index": index, "source": source, "mute": mute,
            "properties": {"module-stream-restore.id": name, "node.name": name, **props}}


class MicrophonesTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.streams = []
        sources = [{"index": 1, "monitor_source": ""}, {"index": 2, "monitor_source": "speakers"}]
        for name, value in (("FILE", Path(folder.name) / "veron/muted.json"), ("run", self.run_),
                            ("listing", lambda kind: sources if kind == "sources" else self.streams)):
            patcher = patch.object(microphones, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def run_(self, _pactl, _command, index, on):
        next(s for s in self.streams if str(s["index"]) == index)["mute"] = on == "1"

    def muted(self):
        return [s["index"] for s in self.streams if s["mute"]]

    def test_only_microphones_of_other_apps_are_muted_and_come_back(self):
        self.streams = [stream(1, "call"), stream(2, OWN), stream(3, "recorder", source=2),
                        stream(4, "filter", **{"node.link-group": "g"}), stream(5, "quiet", mute=True)]
        mics = Microphones()
        mics.refresh()
        self.assertEqual(self.muted(), [5])
        mics.dictating(True)
        self.assertEqual(self.muted(), [1, 5])
        # One that starts meanwhile.
        self.streams.append(stream(6, "game"))
        mics.refresh()
        self.assertEqual(self.muted(), [1, 5, 6])
        # What was muted before stays so.
        mics.dictating(False)
        self.assertEqual(self.muted(), [5])
        self.assertEqual(mics.muted, set())

    def test_the_sound_of_a_capture_card_is_not_muted(self):
        self.streams = [stream(1, "call"), stream(2, "card", **{"application.process.id": "7"})]
        Microphones(lambda: {"7"}).dictating(True)
        self.assertEqual(self.muted(), [1])

    def test_a_call_that_ended_muted_is_not_muted_the_next_time(self):
        self.streams = [stream(1, "call")]
        mics = Microphones()
        mics.dictating(True)
        self.streams = []
        mics.dictating(False)
        # Even after a restart.
        mics = Microphones()
        self.streams = [stream(9, "call", mute=True)]
        mics.refresh()
        self.assertEqual(self.muted(), [])
        self.assertEqual(Microphones().muted, set())


if __name__ == "__main__":
    unittest.main()
