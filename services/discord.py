"""The voice call in Discord's desktop app, over its local RPC server.

Discord lets only approved applications see and control calls. Its own
StreamKit overlay is one, and the overlays for Linux (Discover among them)
connect as it; so does this. Discord asks the user once, when they press
Connect on the call's pill, and the token it gives is kept in FILE.
"""
import base64
import json
import os
import re
import socket
import struct
import subprocess
import sys
import threading
import time
import urllib.request
from pathlib import Path

import pictures

CLIENT = "207646673902501888"
ORIGIN = "https://streamkit.discord.com"
SCOPES = ["rpc"]
PORTS = range(6463, 6473)
FILE = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "veron/discord.json"
# How often to look for Discord, or for a call in it.
INTERVAL = 3
PEOPLE = ("VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE",
          "SPEAKING_START", "SPEAKING_STOP")
PROGRAM = re.compile(r"discord", re.I)


class Socket:
    """The client's end of a WebSocket that carries JSON."""

    def __init__(self, port):
        self.lock = threading.Lock()
        self.link = socket.create_connection(("127.0.0.1", port), timeout=2)
        try:
            self.greet(port)
        except BaseException:
            self.link.close()
            raise

    def greet(self, port):
        key = base64.b64encode(os.urandom(16)).decode()
        self.link.sendall((f"GET /?v=1&client_id={CLIENT}&encoding=json HTTP/1.1\r\n"
                           f"Host: 127.0.0.1:{port}\r\nOrigin: {ORIGIN}\r\n"
                           "Upgrade: websocket\r\nConnection: Upgrade\r\n"
                           f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        self.stream = self.link.makefile("rb")
        if b" 101 " not in self.stream.readline(4096):
            raise OSError("not Discord's RPC server")
        while self.stream.readline(4096).strip():
            pass
        self.link.settimeout(None)

    def frame(self, kind, data):
        mask = os.urandom(4)
        size = len(data)
        head = bytes([0x80 | kind])
        if size < 126:
            head += bytes([0x80 | size])
        elif size < 1 << 16:
            head += struct.pack(">BH", 0x80 | 126, size)
        else:
            head += struct.pack(">BQ", 0x80 | 127, size)
        body = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
        with self.lock:
            self.link.sendall(head + mask + body)

    def send(self, message):
        self.frame(1, json.dumps(message).encode())

    def take(self, size):
        data = self.stream.read(size)
        if len(data) < size:
            raise OSError("Discord closed the connection")
        return data

    def __iter__(self):
        text = b""
        while True:
            first, size = self.take(2)
            if size == 126:
                size, = struct.unpack(">H", self.take(2))
            elif size == 127:
                size, = struct.unpack(">Q", self.take(8))
            data = self.take(size)
            kind = first & 15
            if kind == 8:
                return
            if kind == 9:
                self.frame(10, data)
            elif kind < 3:
                text += data
                if first & 0x80:
                    yield json.loads(text)
                    text = b""

    def close(self):
        # Closing alone does not wake a thread that is reading.
        try:
            self.link.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass
        self.link.close()


def connect():
    """Discord's RPC server, which takes the first free port of ten."""
    for port in PORTS:
        try:
            return Socket(port)
        except OSError:
            continue
    return None


def listening():
    """Whether Discord has a microphone open, as it does in a call."""
    try:
        streams = json.loads(subprocess.check_output(
            ["pactl", "-f", "json", "list", "source-outputs"], text=True, timeout=1))
    except (OSError, ValueError, subprocess.SubprocessError):
        return False
    return any(PROGRAM.search(s["properties"].get("application.process.binary", ""))
               for s in streams)


def exchange(code):
    """The token for the code Discord gave once the user agreed."""
    request = urllib.request.Request(
        ORIGIN + "/overlay/token", json.dumps(dict(code=code)).encode(),
        {"Content-Type": "application/json", "User-Agent": "Mozilla/5.0"})
    with urllib.request.urlopen(request, timeout=10) as answer:
        return json.loads(answer.read())["access_token"]


class Discord:
    def __init__(self, emit):
        self.emit = emit
        self.told = None
        self.socket = None
        self.wanted = threading.Event()  # the user pressed Connect
        try:
            self.token = json.loads(FILE.read_text())["token"]
        except (OSError, ValueError, KeyError, TypeError):
            self.token = None
        self.reset()

    def reset(self):
        self.me = self.channel = None
        self.name = ""
        self.people = {}
        self.muted = self.deafened = False

    def keep(self, token):
        self.token = token
        if token is None:
            FILE.unlink(missing_ok=True)
            return
        FILE.parent.mkdir(parents=True, exist_ok=True)
        with open(os.open(FILE, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o600), "w") as file:
            json.dump(dict(token=token), file)

    def tell(self, state=None):
        """Say how the call stands. `state` is how far getting to see it is."""
        if state is None:
            state = "live" if self.channel else ""
        people = [dict(name=p["name"], picture=pictures.fetch(p["picture"]),
                       speaking=p["speaking"], muted=p["muted"]) for p in self.people.values()]
        said = dict(state=state, name=self.name, people=people,
                    muted=self.muted, deafened=self.deafened)
        if said != self.told:
            self.told = said
            self.emit("call", **said)

    def run(self):
        while True:
            try:
                self.follow()
            except (OSError, ValueError, KeyError, TypeError) as error:
                print("Discord:", error, file=sys.stderr)
            self.socket = None
            self.reset()
            if self.token:
                self.tell("")
            self.wanted.wait(INTERVAL)

    def follow(self):
        """One connection, from start to end. Without leave to see calls,
        only say that there is one."""
        if not self.token and not self.wanted.is_set():
            self.tell("locked" if listening() else "")
            return
        wanted = self.wanted.is_set()
        self.wanted.clear()
        link = connect()
        if not link:
            return
        self.socket = link
        try:
            for message in link:
                if not self.receive(message, wanted):
                    return
        finally:
            link.close()

    def ask(self, command, event=None, **args):
        if self.socket:
            message = dict(cmd=command, args=args, nonce=os.urandom(8).hex())
            if event:
                message["evt"] = event
            self.socket.send(message)

    def receive(self, message, wanted):
        """Take one message in. Whether to go on."""
        command, event, data = message["cmd"], message.get("evt"), message.get("data") or {}
        if event == "ERROR":
            print("Discord:", command, data.get("message"), file=sys.stderr)
            if command == "AUTHENTICATE":
                self.keep(None)
            return command not in ("AUTHENTICATE", "AUTHORIZE")
        if event == "READY":
            if self.token:
                self.ask("AUTHENTICATE", access_token=self.token)
            elif wanted:
                self.tell("asking")
                self.ask("AUTHORIZE", client_id=CLIENT, scopes=SCOPES, prompt="none")
        elif command == "AUTHORIZE":
            self.keep(exchange(data["code"]))
            self.ask("AUTHENTICATE", access_token=self.token)
        elif command == "AUTHENTICATE":
            self.me = data["user"]["id"]
            self.ask("SUBSCRIBE", "VOICE_CHANNEL_SELECT")
            self.ask("SUBSCRIBE", "VOICE_SETTINGS_UPDATE")
            self.ask("GET_VOICE_SETTINGS")
            self.ask("GET_SELECTED_VOICE_CHANNEL")
        elif command in ("GET_VOICE_SETTINGS", "SET_VOICE_SETTINGS") or event == "VOICE_SETTINGS_UPDATE":
            self.muted = data.get("mute", self.muted)
            self.deafened = data.get("deaf", self.deafened)
            self.tell()
        elif command == "GET_SELECTED_VOICE_CHANNEL":
            self.enter(data)
        elif command == "DISPATCH":
            if event == "VOICE_CHANNEL_SELECT":
                if data.get("channel_id") != self.channel:
                    self.leave()
                    if data.get("channel_id"):
                        self.ask("GET_SELECTED_VOICE_CHANNEL")
            elif event in PEOPLE and self.channel:
                self.person(event, data)
        return True

    def enter(self, channel):
        if channel.get("id") != self.channel:
            self.leave()
        self.channel = channel.get("id")
        self.name = channel.get("name") or ""
        self.people = {}
        for state in channel.get("voice_states") or []:
            self.person("VOICE_STATE_CREATE", state)
        if self.channel:
            for event in PEOPLE:
                self.ask("SUBSCRIBE", event, channel_id=self.channel)
        self.tell()

    def leave(self):
        if self.channel:
            for event in PEOPLE:
                self.ask("UNSUBSCRIBE", event, channel_id=self.channel)
        self.channel, self.name, self.people = None, "", {}
        self.tell()

    def person(self, event, data):
        if event.startswith("SPEAKING"):
            if data["user_id"] in self.people:
                self.people[data["user_id"]]["speaking"] = event == "SPEAKING_START"
        else:
            user = data["user"]
            key = user["id"]
            if event == "VOICE_STATE_DELETE":
                self.people.pop(key, None)
            else:
                state = data.get("voice_state", {})
                was = self.people.get(key, {})
                if user.get("avatar"):
                    face = f"avatars/{key}/{user['avatar']}.png?size=128"
                else:
                    face = f"embed/avatars/{(int(key) >> 22) % 6}.png"
                self.people[key] = dict(
                    name=data.get("nick") or user.get("global_name") or user.get("username", ""),
                    picture="https://cdn.discordapp.com/" + face,
                    speaking=was.get("speaking", False),
                    muted=any(state.get(k) for k in ("mute", "self_mute", "deaf", "self_deaf")))
        self.tell()

    def refresh(self):
        """Pick up faces that have been fetched since."""
        if self.channel:
            self.tell()

    def action(self, action):
        if action == "connect":
            self.wanted.set()
        elif action == "mute":
            # Unmuting while deafened undeafens too, as in Discord.
            if self.deafened:
                self.ask("SET_VOICE_SETTINGS", mute=False, deaf=False)
            else:
                self.ask("SET_VOICE_SETTINGS", mute=not self.muted)
        elif action == "deafen":
            self.ask("SET_VOICE_SETTINGS", deaf=not self.deafened)
        elif action == "leave":
            self.ask("SELECT_VOICE_CHANNEL", channel_id=None, force=True)
