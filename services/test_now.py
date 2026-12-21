"""What the now bar shows: players, the Discord call and T3 Code's threads."""
import base64
import hashlib
import json
import socket
import struct
import tempfile
import threading
import time
import unittest
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from unittest.mock import patch

import discord
import media
import t3
from media import GLib, Media


def wait(until):
    end = time.monotonic() + 5
    while not until():
        if time.monotonic() > end:
            raise AssertionError("nothing came")
        time.sleep(0.01)


class MediaTest(unittest.TestCase):
    def setUp(self):
        self.said = []
        self.media = Media(object(), lambda event, items: self.said.append(items))
        self.players = {}
        self.calls = []
        patch.object(media, "daemon", self.daemon).start()
        patch.object(self.media, "invoke", self.invoke).start()
        self.addCleanup(patch.stopall)

    def player(self, name, pid, status, **about):
        self.players[":" + name] = (media.MPRIS + "." + name, pid, dict(
            PlaybackStatus=status, Metadata=about, CanSeek=True, Volume=0.5))

    def daemon(self, _, method, *args):
        if method == "ListNames":
            return ["org.other"] + [name for name, *_ in self.players.values()]
        if method == "GetNameOwner":
            return next(owner for owner, p in self.players.items() if p[0] == args[0])
        return self.players[args[0]][1]

    def invoke(self, owner, interface, method, params=None):
        if method == "GetAll":
            return (self.players[owner][2] if params.unpack()[0] == media.PLAYER
                    else dict(Identity=owner[1:].title()),)
        if method == "Get":
            return (self.players[owner][2]["Volume"],)
        self.calls.append((owner, method, params and params.unpack()))

    def test_it_tells_of_what_plays_and_of_the_screen(self):
        self.player("music", 1, "Playing", **{"xesam:title": "Song", "xesam:artist": ["A", "B"],
                                            "mpris:length": 90 * media.SECOND})
        self.player("film", 2, "Paused")
        self.player("idle", 3, "Stopped")
        self.media.select(2)
        music, film = self.said[-1]
        self.assertEqual((music["title"], music["artist"], music["length"]), ("Song", "A, B", 90))
        self.assertFalse(music["screen"])
        self.assertTrue(film["screen"])
        # A lately paused one stays for a while, a stopped screen does not.
        self.players[":music"][2]["PlaybackStatus"] = "Paused"
        self.media.select(None)
        self.assertEqual([p["app"] for p in self.said[-1]], ["Music"])
        self.media.played[":music"] -= media.LINGER
        self.media.update()
        self.assertEqual(self.said[-1], [])

    def test_a_browser_is_told_of_once(self):
        self.player("chromium", 5, "Playing")
        self.player("plasma", 9, "Playing", **{"kde:pid": 5})
        self.media.update()
        self.assertEqual([p["app"] for p in self.said[-1]], ["Chromium"])

    def test_actions_reach_the_player_they_are_for(self):
        self.player("one", 1, "Playing")
        self.player("two", 2, "Playing")
        self.media.update()
        two = next(p["id"] for p in self.said[-1] if p["app"] == "Two")
        for action in ("back", "next", "louder"):
            self.media.action(dict(id=two, action=action))
        self.assertEqual(self.calls, [
            (":two", "Seek", (-media.JUMP,)), (":two", "Next", None),
            (":two", "Set", (media.PLAYER, "Volume", 0.55))])


class FakeDiscord:
    """Discord's side of the socket."""

    def __init__(self):
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self.link = None

    def accept(self):
        self.link, _ = self.listener.accept()
        self.link.settimeout(5)
        self.stream = self.link.makefile("rb")
        while self.stream.readline().strip():
            pass
        self.link.sendall(b"HTTP/1.1 101 Switching Protocols\r\n\r\n")

    def send(self, cmd, data=None, evt=None):
        body = json.dumps(dict(cmd=cmd, data=data, evt=evt)).encode()
        self.link.sendall(struct.pack(">BBH", 0x81, 126, len(body)) + body)

    def take(self, cmd):
        while True:
            _, size = self.stream.read(2)
            size &= 127
            if size == 126:
                size, = struct.unpack(">H", self.stream.read(2))
            mask = self.stream.read(4)
            message = json.loads(bytes(b ^ mask[i % 4] for i, b in enumerate(self.stream.read(size))))
            if message["cmd"] == cmd:
                return message["args"]


def person(number, nick, **state):
    return dict(nick=nick, user=dict(id=str(number << 22), username="u"), voice_state=state)


class DiscordTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.file = Path(folder.name) / "state/discord.json"
        self.fake = FakeDiscord()
        self.addCleanup(self.fake.listener.close)
        for name, value in dict(FILE=self.file, PORTS=[self.fake.port], INTERVAL=0.05,
                                exchange=lambda code: "token for " + code, running=lambda: True).items():
            patch.object(discord, name, value).start()
        patch.object(discord.pictures, "fetch", lambda url: "").start()
        self.addCleanup(patch.stopall)
        self.said = []
        self.discord = discord.Discord(lambda event, **call: self.said.append(call))

    def last(self, key):
        return self.said[-1][key] if self.said else None

    def test_a_call_from_connecting_to_hanging_up(self):
        threading.Thread(target=self.discord.run, daemon=True).start()
        wait(lambda: self.last("state") == "locked")
        self.discord.action("connect")
        self.fake.accept()
        self.fake.send("DISPATCH", {}, "READY")
        self.assertEqual(self.fake.take("AUTHORIZE")["client_id"], discord.CLIENT)
        self.assertEqual(self.last("state"), "asking")
        self.fake.send("AUTHORIZE", dict(code="yes"))
        self.assertEqual(self.fake.take("AUTHENTICATE"), dict(access_token="token for yes"))
        self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)
        self.fake.send("AUTHENTICATE", dict(user=dict(id="1")))
        self.fake.take("GET_SELECTED_VOICE_CHANNEL")
        self.fake.send("GET_SELECTED_VOICE_CHANNEL", dict(id="7", name="General", voice_states=[
            person(1, "Ada"), person(2, "Bo", self_mute=True)]))
        wait(lambda: self.last("state") == "live")
        self.assertEqual(self.last("name"), "General")
        self.assertEqual([p["muted"] for p in self.last("people")], [False, True])
        self.fake.send("DISPATCH", dict(user_id=str(1 << 22)), "SPEAKING_START")
        wait(lambda: self.last("people")[0]["speaking"])
        self.discord.action("mute")
        self.assertEqual(self.fake.take("SET_VOICE_SETTINGS"), dict(mute=True))
        self.fake.send("SET_VOICE_SETTINGS", dict(mute=True, deaf=False))
        wait(lambda: self.last("muted"))
        self.discord.action("leave")
        self.assertIsNone(self.fake.take("SELECT_VOICE_CHANNEL")["channel_id"])
        self.fake.send("DISPATCH", dict(channel_id=None), "VOICE_CHANNEL_SELECT")
        wait(lambda: self.last("state") == "")
        self.assertEqual(self.last("people"), [])

    def test_a_token_discord_refuses_is_forgotten(self):
        self.discord.keep("old")
        self.assertFalse(self.discord.receive(
            dict(cmd="AUTHENTICATE", evt="ERROR", data=dict(message="no")), False))
        self.assertIsNone(self.discord.token)
        self.assertFalse(self.file.exists())


class FakeT3(BaseHTTPRequestHandler):
    """T3's sign-in and thread list, as its server does them."""
    threads, items, reads, revoked, challenge = [], [], [], False, None

    def log_message(self, *_):
        pass

    def answer(self, body, code=200, kind="application/json", **headers):
        self.send_response(code)
        self.send_header("Content-Type", kind)
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body.encode())

    def do_POST(self):
        fake = type(self)
        body = self.rfile.read(int(self.headers["Content-Length"])).decode()
        if self.path == "/oauth/mcp/register":
            return self.answer(json.dumps(dict(client_id="veron")))
        if self.path == "/oauth/mcp/token":
            form = dict(urllib.parse.parse_qsl(body))
            digest = hashlib.sha256(form["code_verifier"].encode()).digest()
            good = base64.urlsafe_b64encode(digest).decode().rstrip("=") == fake.challenge
            return self.answer(json.dumps(dict(access_token="good" if good else "bad")))
        if fake.revoked or self.headers["Authorization"] != "Bearer good":
            return self.answer("{}", 401)
        message = json.loads(body)
        if message["method"] == "initialize":
            return self.answer(json.dumps(dict(jsonrpc="2.0", id=message["id"], result={})), Mcp_Session_Id="s")
        if self.headers["Mcp-Session-Id"] != "s":
            return self.answer("{}", 404)
        if "id" not in message:
            return self.answer("", 202)
        if message["params"]["name"] == "t3_thread_read":
            self.reads.append(message["params"]["arguments"])
            answer = dict(thread=dict(pendingRequestCount=1, activeRunId="r2"), items=fake.items, recentRuns=[
                dict(runId="r1", startedAt="2026-12-20T11:00:00.000Z"),
                dict(runId="r2", startedAt="2026-12-20T12:00:00.000Z")])
        else:
            answer = dict(threads=fake.threads)
        result = dict(content=[dict(type="text", text=json.dumps(answer))])
        text = json.dumps(dict(jsonrpc="2.0", id=message["id"], result=result))
        self.answer(f": keepalive\n\ndata: {text}\n\n", kind="text/event-stream")


def thread(title, status, updated="2026-12-20T12:00:00.000Z", **more):
    return dict(threadId=title, title=title, status=status, updatedAt=updated, **more)


NOON = 1797768000


class ThreadsTest(unittest.TestCase):
    def test_statuses_are_those_of_the_sidebar(self):
        for expected, given in [
            ("working", thread("", "running")),
            ("waiting", thread("", "running", blockedOnThreadWait=True)),
            ("waiting", thread("", "completed", pendingBackgroundTasks=[{}])),
            ("input", thread("", "waiting", waitingForInput=True)),
            ("preparing", thread("", "preparing")),
            ("failed", thread("", "failed")),
            (None, thread("", "failed", "2026-12-20T10:00:00.000Z")),
            (None, thread("", "completed", snoozed=True)),
            ("done", thread("", "completed")),
            (None, thread("", "completed", "2026-12-20T10:00:00.000Z")),
            # Left over from a run that ended long ago.
            (None, thread("", "completed", "2026-11-23T11:08:38.428Z", waitingForInput=True)),
            (None, thread("", "interrupted")),
            (None, thread("", "idle")),
        ]:
            self.assertEqual(t3.status(given, NOON + 60), expected, given)

    def test_three_are_shown_and_those_that_need_the_user_come_first(self):
        items = t3.going_on([thread("a", "completed"), thread("b", "running"), thread("c", "running"),
                             thread("d", "running", waitingForInput=True)], NOON)
        self.assertEqual([i["title"] for i in items], ["d", "b", "c"])

    def test_an_approval_is_told_from_a_question(self):
        waiting = [thread(i, "running", waitingForInput=True) for i in ("question", "approval")]
        items = t3.going_on(waiting, NOON, approval=lambda i: i == "approval")
        self.assertEqual([i["status"] for i in items], ["approval", "input"])

    def test_a_thread_whose_snooze_ran_out_woke(self):
        def asleep(title, until):
            return thread(title, "completed", "2026-12-20T09:00:00.000Z", snoozed=True, snoozedUntil=until)
        noon, later = "2026-12-20T12:00:00.000Z", "2026-12-20T15:00:00.000Z"
        snoozes = t3.Snoozes()
        snoozes.look([asleep("timer", noon), asleep("by hand", later), asleep("still", later)], NOON - 5)
        self.assertEqual(snoozes.woke, {})
        up = [thread(i, "completed", "2026-12-20T09:00:00.000Z") for i in ("timer", "by hand")]
        now = up + [asleep("still", later)]
        snoozes.look(now, NOON + 5)
        self.assertEqual(t3.going_on(now, NOON + 5, snoozes.woke), [dict(id="timer", title="timer", status="woke")])
        snoozes.look(now, NOON + 60)
        self.assertEqual(list(snoozes.woke), ["timer"])
        # Running again, it has been seen to.
        snoozes.look([thread("timer", "running")], NOON + 90)
        snoozes.look(now, NOON + 120)
        self.assertEqual(snoozes.woke, {})

    def test_signing_in_reading_and_being_revoked(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        class Fake(FakeT3):
            pass
        server = HTTPServer(("127.0.0.1", 0), Fake)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}"

        def approve(page):
            query = dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(page).query))
            self.assertEqual(query["scope"], "orchestration:read")
            Fake.challenge = query["code_challenge"]

            def visit():
                # Anything else that finds the port is not an answer.
                with self.assertRaises(urllib.error.HTTPError):
                    urllib.request.urlopen(query["redirect_uri"] + "?code=x&state=wrong")
                urllib.request.urlopen(f"{query['redirect_uri']}?code=c&state={query['state']}").read()
            threading.Thread(target=visit, daemon=True).start()

        for name, value in dict(FILE=Path(folder.name) / "state/t3.json", origin=lambda: url,
                                browse=approve).items():
            patch.object(t3, name, value).start()
        self.addCleanup(patch.stopall)
        said = []
        threads = t3.Threads(lambda event, **what: said.append(what))
        Fake.threads = [thread("Fix it", "running")]
        threads.look()
        self.assertEqual(said[-1]["state"], "locked")
        threads.connect()
        threads.look()
        self.assertEqual([s["state"] for s in said], ["locked", "asking", "live"])
        self.assertEqual(said[-1]["items"], [dict(id="Fix it", title="Fix it", status="working")])
        Fake.threads = [thread("Fix it", "running", waitingForInput=True)]
        threads.look()
        self.assertEqual(said[-1]["items"], [dict(id="Fix it", title="Fix it", status="approval")])
        # Open, its messages are told, the oldest first, and again when they change.
        def message(position, kind, text, **more):
            return dict(position=position, type=kind, text=text, **more)
        Fake.items = [message(9, "assistant_message", "On it", textTruncated=True),
                      message(4, "user_message", "Fix it"), message(6, "command_execution", "$ ls"),
                      message(7, "assistant_message", None)]
        count = len(said)
        threads.look_in()
        self.assertEqual(len(said), count, "nothing is open")
        threads.open("Fix it")
        threads.look_in()
        threads.look_in()
        self.assertEqual(len(said), count + 1)
        self.assertEqual(said[-1], dict(id="Fix it", since=NOON, items=[
            dict(mine=True, text="Fix it"), dict(mine=False, text="On it…")]))
        self.assertEqual(Fake.reads[-1]["threadId"], "Fix it")
        self.assertEqual(t3.FILE.stat().st_mode & 0o777, 0o600)
        Fake.revoked = True
        with self.assertRaises(t3.Refused):
            threads.look()


if __name__ == "__main__":
    unittest.main()
