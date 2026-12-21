"""Capture cards. Each device the kernel can capture video from is told of,
and opened as a window by mpv, with the sound that comes in beside it."""
import fcntl
import json
import os
import shutil
import struct
import subprocess
import sys
import threading
from fractions import Fraction
from pathlib import Path

from audio import run

DEVICES = Path("/sys/class/video4linux")
# The window's app ID, which src/icons.rs has an icon for.
APP = "veron-capture"
# From linux/videodev2.h.
QUERYCAP, ENUM_FMT, ENUM_SIZES, ENUM_RATES = 0x80685600, 0xC0405602, 0xC02C564A, 0xC034564B
VIDEO_CAPTURE = 1
DISCRETE = 1
# What ffmpeg calls the pixel formats, best first.
FORMATS = {b"NV12": "nv12", b"YUYV": "yuyv422", b"UYVY": "uyvy422", b"YU12": "yuv420p",
           b"BGR3": "bgr24", b"MJPG": "mjpeg", b"JPEG": "mjpeg"}


def ask(fd, request, layout, *values):
    """An ioctl that fills in a structure, or None at the end of a list."""
    data = bytearray(struct.pack(layout, *values).ljust(request >> 16 & 0x3FFF, b"\0"))
    try:
        fcntl.ioctl(fd, request, data)
    except OSError:
        return None
    return data


def listed(fd, request, layout, *values):
    index = 0
    while index < 256 and (data := ask(fd, request, layout, index, *values)):
        yield data
        index += 1


def modes(fd):
    """The (format, width, height, frames a second) a device names. One that
    takes any size gets it from the signal, and names none."""
    for data in listed(fd, ENUM_FMT, "II", VIDEO_CAPTURE):
        code = bytes(data[44:48])
        if code not in FORMATS:
            continue
        pixels, = struct.unpack("I", code)
        for size in listed(fd, ENUM_SIZES, "II", pixels):
            kind, width, height = struct.unpack_from("III", size, 8)
            if kind != DISCRETE:
                break
            for rate in listed(fd, ENUM_RATES, "IIII", pixels, width, height):
                kind, over, under = struct.unpack_from("III", rate, 16)
                if over:
                    yield FORMATS[code], width, height, Fraction(under, over)
                if kind != DISCRETE:
                    break


def best(choices):
    """Smooth comes first, as long as it is sharp enough, then sharp."""
    order = list(FORMATS.values())

    def worth(mode):
        name, width, height, rate = mode
        smooth = rate >= 50 and width * height >= 1280 * 720
        return smooth, width * height, min(round(rate), 60), -order.index(name)
    return max(choices, key=worth, default=None)


def look(node):
    """What a device is called and its best mode, or None when it is not one
    video comes from."""
    fd = os.open(node, os.O_RDWR | os.O_NONBLOCK)
    try:
        data = ask(fd, QUERYCAP, "")
        if not data or not struct.unpack_from("I", data, 88)[0] & VIDEO_CAPTURE:
            return None
        name = bytes(data[16:48]).split(b"\0")[0].decode(errors="replace")
        # Some drivers give the name twice over.
        first, _, second = name.partition(": ")
        return (first if second and first.startswith(second) else name), best(modes(fd))
    finally:
        os.close(fd)


def hardware(name):
    """Where the whole device is in sysfs. On USB, the video and the sound
    are two interfaces of it."""
    path = (DEVICES / name / "device").resolve()
    return path.parent if (path.parent / "idVendor").exists() else path


def sound(name, sources):
    """The PipeWire source on the same hardware."""
    root = str(hardware(name)).removeprefix("/sys")
    for source in sources:
        path = source["properties"].get("sysfs.path") or source["properties"].get("device.sysfs.path", "")
        if not source.get("monitor_source") and path.removeprefix("/sys").startswith(root + "/"):
            return source["name"]
    return None


def command(node, title, mode, source):
    args = ["mpv", "--no-config", "--no-terminal", "--profile=low-latency", "--untimed",
            "--hwdec=auto-safe", "--force-window=immediate", "--no-osc", "--osd-level=0",
            "--no-input-default-bindings", f"--wayland-app-id={APP}", f"--title={title}",
            # By the clock the sound goes by. By its own, the sound would wait
            # for a time that never comes.
            "--demuxer-lavf-o-add=timestamps=abs"]
    if mode:
        name, width, height, rate = mode
        args.append(f"--demuxer-lavf-o-add=input_format={name}")
        args.append(f"--demuxer-lavf-o-add=video_size={width}x{height}")
        args.append(f"--demuxer-lavf-o-add=framerate={rate}")
    if source:
        args.append(f"--audio-file=av://pulse:{source}")
    return [*args, f"av://v4l2:{node}"]


class Captures:
    def __init__(self, emit):
        self.emit = emit
        self.lock = threading.Lock()
        self.names = None
        self.cards = {}
        self.open = {}
        self.told = []
        # How many more times to look at devices that did not open.
        self.missing = 0

    def pids(self):
        return {str(child.pid) for child in list(self.open.values())}

    def refresh(self):
        with self.lock:
            for name, child in list(self.open.items()):
                if child.poll() is None:
                    continue
                del self.open[name]
                if child.returncode > 0:
                    self.fail(name, "It didn't open. Another app may be using it.")
            try:
                # Radios, teletext and touch sensors are listed too.
                names = sorted(n for n in os.listdir(DEVICES) if n.startswith("video"))
            except FileNotFoundError:
                names = []
            if names != self.names:
                self.names = names
                self.cards = {name: self.cards.get(name) for name in names}
                self.missing = 10
            # A device just plugged in is not the user's to open at once.
            if self.missing:
                self.missing -= 1
                for name, card in self.cards.items():
                    if card is None:
                        try:
                            self.cards[name] = look(f"/dev/{name}") or False
                        except OSError:
                            pass
                if None not in self.cards.values():
                    self.missing = 0
            self.tell()

    def tell(self):
        items = []
        for name, card in self.cards.items():
            if card:
                title, mode = card
                note = f"{mode[1]} × {mode[2]}, {round(mode[3])} fps" if mode else "Follows the signal"
                child = self.open.get(name)
                items.append(dict(id=name, name=title, note=note, pid=child and child.pid))
        if items != self.told:
            self.told = items
            self.emit("captures", items=items)

    def fail(self, name, message):
        card = self.cards.get(name)
        self.emit("notification", app=card[0] if card else "Capture card", icon=APP, message=message)

    def show(self, name):
        with self.lock:
            card = self.cards.get(name)
            if not card or name in self.open:
                return
            if not shutil.which("mpv"):
                return self.fail(name, "Install mpv to see it.")
            title, mode = card
            try:
                source = sound(name, json.loads(run("pactl", "-f", "json", "list", "sources")))
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                print("capture card's sound:", error, file=sys.stderr)
                source = None
            self.open[name] = subprocess.Popen(command(f"/dev/{name}", title, mode, source),
                                               stdin=subprocess.DEVNULL)
            self.tell()

    def close(self):
        for child in list(self.open.values()):
            child.terminate()
