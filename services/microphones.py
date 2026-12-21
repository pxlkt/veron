"""Mute other apps' microphones while dictation listens, so a call does not
hear what is being typed."""
import json
import os
import subprocess
import sys
import threading
from pathlib import Path

from audio import run

# The name dictation gives its own stream, in src/dictation/worker.rs.
OWN = "veron-dictation"
# WirePlumber remembers a muted stream by the app and mutes its next one too.
# What is still to be unmuted is therefore kept across restarts.
FILE = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "veron/muted.json"


def listing(kind):
    return json.loads(run("pactl", "-f", "json", "list", kind))


def owner(stream):
    """What WirePlumber remembers a stream by."""
    props = stream["properties"]
    return props.get("module-stream-restore.id") or props.get("node.name", "")


class Microphones:
    def __init__(self, captures=set):
        # The processes that show capture cards, whose sound is no microphone.
        self.captures = captures
        self.listening = False
        self.lock = threading.Lock()
        try:
            self.muted = set(json.loads(FILE.read_text()))
        except FileNotFoundError:
            self.muted = set()
        except (OSError, TypeError, ValueError) as error:
            print("microphones:", error, file=sys.stderr)
            self.muted = set()

    def dictating(self, listening):
        self.listening = listening
        self.refresh()

    def refresh(self):
        """Streams come and go, so this runs again and again while there is
        something to mute or unmute."""
        with self.lock:
            if not (self.listening or self.muted):
                return
            try:
                self.follow(listing("source-outputs"), listing("sources"))
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                print("microphones:", error, file=sys.stderr)

    def follow(self, streams, sources):
        # Recording what an output plays is not a microphone: the headset's
        # own sound may be taken that way.
        monitors = {s["index"] for s in sources if s.get("monitor_source")}
        if not self.listening:
            back = {owner(s) for s in streams} & self.muted
            for stream in streams:
                if stream["mute"] and owner(stream) in back:
                    self.mute(stream, False)
            if back:
                self.keep(self.muted - back)
            return
        # A filter between the microphone and dictation has a link group.
        captures = self.captures()
        heard = [s for s in streams if not s["mute"] and s["source"] not in monitors
                 and s["properties"].get("node.name") != OWN
                 and s["properties"].get("application.process.id") not in captures
                 and "node.link-group" not in s["properties"]]
        names = {owner(s) for s in heard}
        if names - self.muted:
            self.keep(self.muted | names)
        for stream in heard:
            self.mute(stream, True)

    def mute(self, stream, on):
        try:
            run("pactl", "set-source-output-mute", str(stream["index"]), str(int(on)))
        except subprocess.CalledProcessError:
            pass  # It ended since it was listed.

    def keep(self, muted):
        FILE.parent.mkdir(parents=True, exist_ok=True)
        FILE.write_text(json.dumps(sorted(muted)))
        self.muted = muted

    def close(self):
        self.dictating(False)
