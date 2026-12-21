"""What the threads in T3 Code are up to, from its MCP server on this machine.

T3 lets any local app read its threads once the user agrees, by OAuth: veron
opens T3's approval page when they press Connect in the control panel, and keeps the
token in FILE. It asks only to read. The token lasts a month, or until it is
revoked in T3, and then the control panel offers Connect again.

The now bar shows a few threads, and the latest messages of the one the user
has open there.
"""
import base64
import hashlib
import json
import os
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime
from http.client import HTTPException
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SERVER = Path(os.environ.get("T3CODE_HOME") or Path.home() / ".t3") / "userdata/server-runtime.json"
FILE = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "veron/t3.json"
SCOPE = "orchestration:read"
PROTOCOL = "2025-06-18"
INTERVAL = 4
# How often a thread that is open is read, and how much of it: so many
# messages, and so many characters of each.
READING = 1.5
MESSAGES = 12
LONGEST = 8000
# How long the approval page is waited for.
PATIENCE = 300
SHOWN = 3
# A thread that has finished, failed or woken is news for this long.
FRESH = 3600
ACTIVE = ("preparing", "queued", "starting", "running", "waiting")
# Those that need the user come first. The rest are in the sidebar's order.
ORDER = ("approval", "input", "failed", "preparing", "working", "waiting", "woke", "done")


class Refused(Exception):
    """The token is not, or no longer, any good."""


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """The token goes to T3 and nowhere else."""

    def redirect_request(self, *_):
        return None


opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect)


def origin():
    """Where T3's server listens, or None while it does not run."""
    try:
        server = json.loads(SERVER.read_text())
        os.kill(server["pid"], 0)
        url = server["origin"]
    except (OSError, ValueError, KeyError, TypeError):
        return None
    return url if urllib.parse.urlsplit(url).hostname in ("127.0.0.1", "localhost", "::1") else None


def post(url, body, headers):
    request = urllib.request.Request(url, body, headers)
    with opener.open(request, timeout=10) as answer:
        return answer.headers, answer.read().decode()


class Server:
    """An MCP session with T3."""

    def __init__(self, url, token):
        self.url = url
        self.headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json",
                        "Accept": "application/json, text/event-stream"}
        self.count = 0
        self.request("initialize", protocolVersion=PROTOCOL, capabilities={},
                     clientInfo=dict(name="Veron", version="1"))
        self.headers["MCP-Protocol-Version"] = PROTOCOL
        self.send(dict(method="notifications/initialized"))

    def send(self, message):
        try:
            headers, text = post(self.url + "/mcp", json.dumps(dict(jsonrpc="2.0", **message)).encode(),
                                 self.headers)
        except urllib.error.HTTPError as error:
            if error.code == 401:
                raise Refused from error
            raise
        if session := headers.get("Mcp-Session-Id"):
            self.headers["Mcp-Session-Id"] = session
        if "event-stream" in headers.get("Content-Type", ""):
            events = text.replace("\r\n", "\n").split("\n\n")
            return ["\n".join(line[5:].strip() for line in event.split("\n") if line.startswith("data:"))
                    for event in events]
        return [text]

    def request(self, method, **params):
        self.count += 1
        for text in self.send(dict(id=self.count, method=method, params=params)):
            message = json.loads(text) if text.strip() else {}
            if message.get("id") == self.count:
                if "error" in message:
                    raise ValueError(message["error"].get("message"))
                return message["result"]
        raise ValueError(f"no answer to {method}")

    def call(self, tool, **arguments):
        result = self.request("tools/call", name=tool, arguments=arguments)
        text = result["content"][0]["text"] if result.get("content") else ""
        if result.get("isError"):
            raise ValueError(text)
        return result.get("structuredContent") or json.loads(text)

    def threads(self):
        """Every thread that is not settled, snoozed ones too."""
        return self.call("t3_thread_list", allProjects=True, includeSubagents=False, settled=False,
                         limit=100)["threads"]

    def approval(self, thread):
        """Whether what a thread waits for is an approval, not an answer.
        The list does not tell the two apart."""
        detail = self.call("t3_thread_read", threadId=thread, limit=1, maxCharsPerItem=1)["thread"]
        return detail["pendingRequestCount"] > len(detail.get("pendingQuestionRequestIds") or ())

    def read(self, thread):
        """The latest messages of a thread, the oldest first, and since when it
        has been working, if it is."""
        said = self.call("t3_thread_read", threadId=thread, limit=MESSAGES, maxCharsPerItem=LONGEST,
                         runLimit=5)
        items = [dict(mine=i["type"] == "user_message",
                      text=i["text"] + ("…" if i.get("textTruncated") else ""))
                 for i in sorted(said["items"], key=lambda i: i["position"])
                 if i["type"] in ("user_message", "assistant_message") and (i.get("text") or "").strip()]
        active = said["thread"].get("activeRunId")
        since = next((seconds(run["startedAt"]) for run in said.get("recentRuns") or ()
                      if run["runId"] == active and run.get("startedAt")), None)
        return dict(items=items, since=since)


def seconds(time):
    return datetime.fromisoformat(time).timestamp()


class Snoozes:
    """Which threads' snoozes ran out, and when. T3 does not say: a woken
    thread is only no longer snoozed, as is one the user woke by hand."""

    def __init__(self):
        self.asleep = {}
        self.woke = {}

    def look(self, threads, now):
        asleep = {t["threadId"]: seconds(t["snoozedUntil"]) for t in threads
                  if t.get("snoozed") and t.get("snoozedUntil")}
        here = {t["threadId"]: t for t in threads}
        self.woke |= {i: until for i, until in self.asleep.items()
                      if i in here and i not in asleep and until <= now}
        # One that runs again has been seen to.
        self.woke = {i: at for i, at in self.woke.items()
                     if i in here and i not in asleep and here[i]["status"] not in ACTIVE
                     and now - at < FRESH}
        self.asleep = asleep


def status(thread, now, woke=()):
    """What T3's sidebar calls it, or None for a thread nothing goes on in."""
    if thread.get("snoozed"):
        return None
    if thread["status"] in ACTIVE:
        if thread.get("waitingForInput"):
            return "input"
        if thread["status"] == "preparing":
            return "preparing"
        return "waiting" if thread.get("blockedOnThreadWait") else "working"
    if thread.get("pendingBackgroundTasks"):
        return "waiting"
    # T3 itself takes these away once the thread is read, which it does not
    # tell others.
    fresh = now - seconds(thread["updatedAt"]) < FRESH
    if thread["status"] == "failed" and fresh:
        return "failed"
    if thread["threadId"] in woke:
        return "woke"
    return "done" if thread["status"] == "completed" and fresh else None


def going_on(threads, now, woke=(), approval=lambda thread: False):
    """The few to show, the newest first among those alike."""
    items = [(s, t) for t in threads if (s := status(t, now, woke))]
    items = sorted(items, key=lambda i: ORDER.index(i[0]))[:SHOWN]
    items = [("approval" if s == "input" and approval(t["threadId"]) else s, t) for s, t in items]
    return [dict(id=t["threadId"], title=t["title"], status=s) for s, t in sorted(items, key=lambda i: ORDER.index(i[0]))]


def browse(url):
    subprocess.Popen(["xdg-open", url], stdin=subprocess.DEVNULL, start_new_session=True)


def sign_in(url):
    """The token T3 gives once the user agrees on its page, or None."""
    answer = {}
    state = os.urandom(16).hex()

    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            query = dict(urllib.parse.parse_qsl(urllib.parse.urlsplit(self.path).query))
            ours = query.get("state") == state
            if ours:
                answer.update(query)
            text = "Veron is connected. You can close this tab." if ours and "code" in query else "Not connected."
            self.send_response(200 if ours else 404)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.end_headers()
            self.wfile.write(text.encode())

        def log_message(self, *_):
            pass

    with HTTPServer(("127.0.0.1", 0), Page) as page:
        page.timeout = 1
        back = f"http://127.0.0.1:{page.server_port}/"
        client = json.loads(post(url + "/oauth/mcp/register", json.dumps(dict(
            client_name="Veron", redirect_uris=[back], token_endpoint_auth_method="none",
            grant_types=["authorization_code"], response_types=["code"])).encode(),
            {"Content-Type": "application/json"})[1])["client_id"]
        secret = base64.urlsafe_b64encode(os.urandom(48)).decode()
        challenge = base64.urlsafe_b64encode(hashlib.sha256(secret.encode()).digest()).decode().rstrip("=")
        browse(url + "/oauth/mcp/authorize?" + urllib.parse.urlencode(dict(
            response_type="code", client_id=client, redirect_uri=back, state=state, scope=SCOPE,
            code_challenge=challenge, code_challenge_method="S256", resource=url + "/mcp")))
        end = time.monotonic() + PATIENCE
        while not answer and time.monotonic() < end:
            page.handle_request()
    if "code" not in answer:
        return None
    form = urllib.parse.urlencode(dict(
        grant_type="authorization_code", code=answer["code"], redirect_uri=back,
        client_id=client, code_verifier=secret, resource=url + "/mcp")).encode()
    kind = {"Content-Type": "application/x-www-form-urlencoded"}
    return json.loads(post(url + "/oauth/mcp/token", form, kind)[1])["access_token"]


class Threads:
    def __init__(self, emit):
        self.emit = emit
        self.told = None
        self.snoozes = Snoozes()
        self.asked = False  # the user pressed Connect
        self.reading = None  # the thread the user has open
        self.read = None  # what was last told of it
        self.wake = threading.Event()
        try:
            self.token = json.loads(FILE.read_text())["token"]
        except (OSError, ValueError, KeyError, TypeError):
            self.token = None
        self.server = None

    def keep(self, token):
        self.token, self.server = token, None
        if token is None:
            FILE.unlink(missing_ok=True)
            return
        FILE.parent.mkdir(parents=True, exist_ok=True)
        with open(os.open(FILE, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o600), "w") as file:
            json.dump(dict(token=token), file)

    def tell(self, state, items=()):
        said = dict(state=state, items=list(items))
        if said != self.told:
            self.told = said
            self.emit("threads", **said)

    def look(self):
        url = origin()
        if not url:
            self.server = None
            self.asked = False
            self.tell("" if self.token else "closed")
            return
        if not self.token:
            if not self.asked:
                self.tell("locked")
                return
            self.asked = False
            self.tell("asking")
            token = sign_in(url)
            if not token:
                self.tell("locked")
                return
            self.keep(token)
        if not self.server or self.server.url != url:
            self.server = Server(url, self.token)
        threads, now = self.server.threads(), time.time()
        self.snoozes.look(threads, now)
        self.tell("live", going_on(threads, now, self.snoozes.woke, self.server.approval))

    def look_in(self):
        """Tell what the open thread says, when that has changed."""
        thread = self.reading
        if thread and self.server:
            said = dict(id=thread, **self.server.read(thread))
            if said != self.read and thread == self.reading:
                self.read = said
                self.emit("thread", **said)

    def run(self):
        listed = 0
        while True:
            self.wake.clear()
            try:
                if self.asked or time.monotonic() - listed >= INTERVAL:
                    self.look()
                    listed = time.monotonic()
                self.look_in()
            except Refused:
                self.keep(None)
                self.tell("locked")
            except (OSError, HTTPException, ValueError, KeyError, TypeError) as error:
                print("T3 Code:", error, file=sys.stderr)
                # A restarted server knows no old session.
                self.server, listed = None, time.monotonic()
                self.tell("live" if self.token else "locked")
            self.wake.wait(READING if self.reading else INTERVAL)

    def connect(self):
        self.asked = True
        self.wake.set()

    def open(self, thread):
        """The user looks at this thread, or at none."""
        self.reading, self.read = thread, None
        self.wake.set()
