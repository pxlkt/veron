"""Scope every route and volume change to streams owned by desktop clients."""
import array
import json
import math
import os
import shutil
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path


def run(*args):
    return subprocess.check_output(args, text=True, timeout=1)


CINEMA_SINK = "veron.cinema"
CINEMA_CONFIG = Path(__file__).with_name("cinema.conf")
# The compressor in cinema.conf is a LADSPA plugin from the SWH set.
CINEMA_PLUGIN = "sc4m_1916.so"
LADSPA_DEFAULT = "/usr/lib/ladspa:/usr/local/lib/ladspa:/usr/lib64/ladspa"
# WAV format tags.
WAVE_PCM, WAVE_FLOAT, WAVE_EXTENSIBLE = 1, 3, 0xFFFE


def cinema_unavailable():
    """Why the Cinema sound chain cannot run here, or None when it can."""
    if not shutil.which("pipewire") or not shutil.which("pactl"):
        return "Needs PipeWire"
    folders = os.environ.get("LADSPA_PATH", LADSPA_DEFAULT).split(":")
    if not any(Path(folder, CINEMA_PLUGIN).is_file() for folder in folders if folder):
        return "Install swh-plugins"
    return None


def decode(data):
    """A WAV file of any rate, width and channel count as (rate, channels, s16 samples).

    More than two channels keep their front pair.
    """
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError("not a WAV file")
    chunks, at = {}, 12
    while at + 8 <= len(data):
        tag, size = struct.unpack_from("<4sI", data, at)
        chunks.setdefault(tag, data[at + 8:at + 8 + size])
        at += 8 + size + (size & 1)
    fmt, body = chunks.get(b"fmt "), chunks.get(b"data")
    if fmt is None or body is None or len(fmt) < 16:
        raise ValueError("no audio in it")
    kind, channels, rate, _, _, bits = struct.unpack_from("<HHIIHH", fmt)
    if kind == WAVE_EXTENSIBLE and len(fmt) >= 26:
        kind, = struct.unpack_from("<H", fmt, 24)
    width = bits // 8
    if not channels or not rate or width * 8 != bits:
        raise ValueError("unsupported layout")
    body = body[:len(body) - len(body) % (width * channels)]
    if kind == WAVE_PCM and width == 1:
        samples = array.array("h", ((v - 128) << 8 for v in body))
    elif kind == WAVE_PCM and 2 <= width <= 4:
        # The two most significant bytes of each little-endian sample.
        top = bytearray(2 * (len(body) // width))
        top[0::2], top[1::2] = body[width - 2::width], body[width - 1::width]
        samples = array.array("h", bytes(top))
    elif kind == WAVE_FLOAT and width in (4, 8):
        floats = array.array("f" if width == 4 else "d", body)
        samples = array.array("h", (int(max(-1., min(1., v)) * 32767) for v in floats))
    else:
        raise ValueError(f"unsupported encoding {kind}, {bits} bit")
    if channels > 2:
        front = array.array("h", bytes(4 * (len(samples) // channels)))
        front[0::2], front[1::2] = samples[0::channels], samples[1::channels]
        samples, channels = front, 2
    return rate, channels, samples


class Sounds:
    """UI sounds, decoded once and played through one short-lived pw-cat each.

    Mono sounds are positioned with a constant-power pan; stereo ones play as they are.
    veron comes with none: a missing one is silent, and an unreadable one is
    reported once.
    """

    def __init__(self, directory):
        self.directory = directory
        self.cache = {}

    def load(self, name):
        if name not in self.cache:
            try:
                self.cache[name] = decode((self.directory / (name + ".wav")).read_bytes())
            except FileNotFoundError:
                self.cache[name] = None
            except (OSError, ValueError, struct.error) as error:
                print(f"veron sound {name}: {error}; it stays silent", file=sys.stderr)
                self.cache[name] = None
        return self.cache[name]

    def play(self, name, pan):
        sound = self.load(name)
        if not sound:
            return
        rate, channels, samples = sound
        if channels == 1:
            p = max(-1., min(1., pan or 0.))
            left, right = math.sqrt((1 - p) / 2), math.sqrt((1 + p) / 2)
            stereo = array.array("h", bytes(4 * len(samples)))
            stereo[0::2] = array.array("h", (int(v * left) for v in samples))
            stereo[1::2] = array.array("h", (int(v * right) for v in samples))
            samples = stereo
        child = subprocess.Popen(
            ["pw-cat", "--playback", "--raw", "--format", "s16", "--rate", str(rate),
             "--channels", "2", "--media-role", "Notification", "-"],
            stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        def feed():
            with child.stdin:
                child.stdin.write(samples.tobytes())
            child.wait()
        threading.Thread(target=feed, daemon=True).start()


def descends(pid, family):
    """Whether a process is this one or was started by it, at any remove."""
    while pid > 1:
        if pid == family:
            return True
        try:
            # The name before the closing bracket may have anything in it.
            pid = int(Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[1])
        except (OSError, ValueError, IndexError):
            return False
    return False


class Audio:
    def __init__(self, emit):
        self.emit = emit
        # How loud the screen is, of what its app makes it.
        self.share = 1.
        # What the streams of each app that has been there were at before that, and
        # with it.
        self.was = {}
        self.positions = {}
        self.pid = self.filter = None
        self.saved = {}
        self.lock = threading.RLock()
        self.unavailable = cinema_unavailable()
        self.heard = False
        self.report()

    def report(self):
        self.emit("cinema", active=self.filter is not None, unavailable=self.unavailable)

    def place(self, positions):
        # JSON object keys arrive as strings, like the pids PipeWire reports.
        self.positions = positions

    def screen(self, pid):
        with self.lock:
            self.cinema(False)
            self.pid = pid
            self.refresh()

    def volume(self, percent):
        with self.lock:
            # At nothing at all there would be nothing left for a lobby's guests.
            self.share = max(percent, 1) / 100
            self.refresh()

    @staticmethod
    def plays(pid, app):
        """Whether a stream of this process is that app's. Browsers play from a
        process of their own. veron itself, for a lobby's guest, has started every
        app there is."""
        if app is None or not pid.isdigit():
            return False
        return int(pid) == app if app == os.getppid() else descends(int(pid), app)

    def cinema(self, enabled):
        with self.lock:
            if self.filter:
                old, self.filter = self.filter, None
                self.refresh()
                old.terminate()
                old.wait()
            if enabled and self.pid and not self.unavailable:
                self.filter = subprocess.Popen(
                    ["pipewire", "-c", str(CINEMA_CONFIG)],
                    cwd=CINEMA_CONFIG.parent, stdout=subprocess.DEVNULL)
                for _ in range(20):
                    if self.filter.poll() is not None:
                        break
                    if CINEMA_SINK in run("pactl", "list", "short", "sinks"):
                        break
                    time.sleep(.05)
                else:
                    self.filter.terminate()
                    self.filter.wait()
                if self.filter.poll() is not None:
                    print("Cinema sound: the PipeWire filter chain did not start.", file=sys.stderr)
                    self.unavailable = "Filter failed to start"
                    self.filter = None
            self.refresh()
            self.report()

    def hear(self, streams):
        """Says when the screen's app begins to make sound, and when it stops."""
        heard = any(not stream["corked"] and self.plays(
            stream["properties"].get("application.process.id", ""), self.pid) for stream in streams)
        if heard != self.heard:
            self.heard = heard
            self.emit("heard", on=heard)

    def refresh(self):
        with self.lock:
            if not self.pid:
                self.hear([])
            if not (self.saved or self.positions or self.pid or self.was):
                return
            try:
                streams = json.loads(run("pactl", "-f", "json", "list", "sink-inputs"))
                self.hear(streams)
                self.route(streams)
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                print("PipeWire:", error, file=sys.stderr)

    def route(self, streams):
        live = set()
        for stream in streams:
            props = stream["properties"]
            pid = props.get("application.process.id", "")
            index = str(stream["index"])
            key = (index, props.get("object.serial"), pid)
            live.add(key)
            screen = self.plays(pid, self.pid)
            volumes = [c["value"] for c in stream["volume"].values()]
            # The system gives an app's next stream the volume of its last, which has our
            # share in it already.
            was = key not in self.saved and next(
                (base for app, (base, ours) in self.was.items()
                 if ours == volumes != base and self.plays(pid, app)), None)
            if not (screen or was or pid in self.positions or key in self.saved):
                continue
            if key not in self.saved:
                self.saved[key] = dict(sink=stream["sink"], base=was or volumes, applied=volumes, routed=False)
            state = self.saved[key]
            if state["applied"] != volumes:
                state["base"] = volumes
            route = screen and self.filter is not None
            if route != state["routed"]:
                sink = CINEMA_SINK if route else str(state["sink"])
                run("pactl", "move-sink-input", index, sink)
                state["routed"] = route
            desired = state["base"].copy()
            if not screen and pid in self.positions and len(desired) == 2:
                p = self.positions[pid] * .65
                desired = [round(v * min(1., gain)) for v, gain in zip(desired, [1-p, 1+p])]
            if screen:
                desired = [round(v * self.share) for v in desired]
                self.was[self.pid] = state["base"], desired
            if desired and desired != volumes:
                run("pactl", "set-sink-input-volume", index, *map(str, desired))
            state["applied"] = desired
            if not screen and pid not in self.positions:
                del self.saved[key]
        self.saved = {k: v for k, v in self.saved.items() if k in live}

    def close(self):
        self.positions = {}
        self.screen(None)
