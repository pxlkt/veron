"""Steam's games, for the launcher's Games tab.

Steam opens a game on the display Steam itself is on, which is the desktop's.
So veron starts the game itself, on its own display, with the command Steam
would have used. Steam still sees it as its own: the game finds the running
Steam through SteamAppId, and Steam counts it as played and uploads its saves
when it ends. What Steam only does for launches of its own is fetch newer
saves first, so that is asked of it with its console command
`cloud_sync_down <appid>`, which a second `steam` passes to the running one.
How it went is only told in logs/cloud_log.txt.

Nothing here changes a file of Steam's. Its game catalog, appcache/appinfo, is
undocumented: a game that cannot be read is left to Steam, on the desktop.
"""
import datetime
import filecmp
import json
import os
import re
import shlex
import shutil
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path

INFO_MAGIC = 0x0756442A
INFO_HEADER = 44
# A record starts with its checksum.
INFO_SKIP = 20
PROTON = 1493710
# Which app lists Valve's own compatibility tools.
TOOLS = 891390
STEAM_ID_BASE = 76561197960265728
# Where a Windows game's cloud files are, by the numbers in remotecache.vdf.
USER = "pfx/drive_c/users/steamuser"
ROOTS = {2: USER + "/Documents", 3: USER + "/AppData/Local", 4: USER + "/AppData/Roaming",
         9: USER + "/Saved Games", 12: USER + "/AppData/LocalLow"}
BACKUPS = 5
# A sync that says nothing for this long has failed.
SYNC_PATIENCE = 30
# Steam starts the upload by itself this soon after a game ends, or not at all.
UPLOAD_STARTS = 8
# A game that ends sooner than this did not start.
STARTS = 10
# What Steam's own tests run as. Its library does not show it either.
SPACEWAR = 480
# How long it is said that Steam is opening one.
HANDED_OVER = 5
TOKEN = re.compile(r'"((?:[^"\\]|\\.)*)"|([{}])|//[^\n]*')
CONFLICT = re.compile(r"failed due to conflicts|Sync conflict for file|creating a conflict")
FAILED = re.compile(r"Sync Failed|Job Canceled|(?:Download|Upload) complete, result (?!OK)|"
                    r"BYieldingBuildFileListToSync Failed|Failed to begin app upload batch")
DONE = {"down": re.compile(r"Successfully synced to ChangeNumber|Not running AutoCloud"),
        "up": re.compile(r"Upload complete(?: in build list|, result OK)|Not running AutoCloud")}


# What reading Steam's files, or running its programs, can come to.
ERRORS = (OSError, ValueError, KeyError, IndexError, AttributeError, struct.error,
          subprocess.SubprocessError, shutil.Error)


class Trouble(Exception):
    """Something to tell the user, in their words."""
    kind = "failed"


class Conflict(Trouble):
    """This machine and the cloud differ. Only the user can choose."""
    kind = "conflict"


class Off(Trouble):
    """Steam does not sync this game's saves."""


class Unsynced(Trouble):
    """The saves here may be old. Playing on is for the user to choose."""
    kind = "unsynced"


def text_vdf(text):
    """Steam's text KeyValues. Keys are lower case: Steam ignores theirs."""
    root = {}
    stack, key = [root], None
    for match in TOKEN.finditer(text):
        value, brace = match.groups()
        if brace == "{":
            stack.append(stack[-1].setdefault(key, {}))
            key = None
        elif brace == "}":
            stack.pop()
        elif value is not None:
            value = re.sub(r"\\(.)", r"\1", value)
            if key is None:
                key = value.lower()
            else:
                stack[-1][key], key = value, None
    return root


def read_vdf(path):
    try:
        return text_vdf(path.read_text(encoding="utf-8", errors="replace"))
    except OSError:
        return {}


def dig(tree, *keys):
    for key in keys:
        tree = tree.get(key, {}) if isinstance(tree, dict) else {}
    return tree


def binary_vdf(data, i, names):
    """Binary KeyValues whose keys are numbers into `names`."""
    out = {}
    while True:
        kind = data[i]
        i += 1
        if kind == 8:
            return out, i
        key = names[struct.unpack_from("<I", data, i)[0]].lower()
        i += 4
        if kind == 0:
            out[key], i = binary_vdf(data, i, names)
        elif kind == 1:
            end = data.index(0, i)
            out[key], i = data[i:end].decode("utf-8", "replace"), end + 1
        elif kind == 2:
            out[key], i = struct.unpack_from("<i", data, i)[0], i + 4
        elif kind == 7:
            out[key], i = struct.unpack_from("<Q", data, i)[0], i + 8
        else:
            raise ValueError(f"unknown field type {kind}")


def read_info(folder, wanted):
    """The catalog's records for `wanted` app IDs."""
    found = {}
    for path in folder.glob("*.vdf"):
        try:
            data = path.read_bytes()
            magic, _, _, _, count, table, _, strings, records = struct.unpack_from("<9I", data)
            if magic != INFO_MAGIC or not count:
                continue
            first = INFO_HEADER + table + strings
            if first + records != len(data) or table % count:
                raise ValueError("unknown layout")
            names = None
            for i in range(count):
                app, offset, _, _ = struct.unpack_from("<4I", data, INFO_HEADER + i * (table // count))
                if app not in wanted:
                    continue
                names = names or [n.decode("utf-8", "replace")
                                  for n in data[INFO_HEADER + table:first].split(b"\0")]
                record, _ = binary_vdf(data, first + offset + INFO_SKIP, names)
                found[app] = record.get("appinfo", {})
        except ERRORS as error:
            print(f"Steam catalog {path.name}: {error!r}", file=sys.stderr)
    return found


class Game:
    def __init__(self, app, name):
        self.app, self.name = app, name
        self.installed = False
        self.folder = self.library = self.compat = None
        self.program = self.directory = None
        self.arguments = ""
        # Where it opens when it is left to Steam.
        self.desktop = None
        self.vr = self.cloud = self.updating = False
        self.played = self.minutes = 0


class Steam:
    def __init__(self, emit, home=None, data=None):
        self.emit = emit
        home = Path(home or Path.home())
        self.pid = home / ".steam/steam.pid"
        # Debian's is in a folder of its own, and links to it from ~/.steam.
        self.root = home / ".local/share/Steam"
        if not self.root.is_dir() and (home / ".steam/steam").is_dir():
            self.root = (home / ".steam/steam").resolve()
        data = data or os.environ.get("XDG_DATA_HOME") or home / ".local/share"
        self.saves = Path(data) / "veron/saves"
        self.log = self.root / "logs/cloud_log.txt"
        self.games, self.info = {}, {}
        # The user's own categories: names, and the games in each.
        self.categories = []
        self.lock = threading.Lock()
        self.busy = set()

    # The catalog.

    def refresh(self):
        libraries = {self.root / "steamapps"}
        listed = read_vdf(self.root / "steamapps/libraryfolders.vdf").get("libraryfolders", {})
        libraries |= {Path(v["path"]) / "steamapps" for v in listed.values()
                      if isinstance(v, dict) and "path" in v}
        # The same folder can be listed by two names.
        manifests = {}
        for library in {path.resolve() for path in libraries}:
            for path in library.glob("appmanifest_*.acf"):
                state = read_vdf(path).get("appstate", {})
                if state.get("appid", "").isdigit() and "installdir" in state:
                    manifests[int(state["appid"])] = (state, library)
        self.settings = self.account()
        self.categories, hidden = self.collections()
        known = self.known() | set(manifests)
        self.info = read_info(self.root / "appcache/appinfo", known | {TOOLS})
        self.folders = {app: library / "common" / state["installdir"]
                        for app, (state, library) in manifests.items()}
        games = {}
        for app in known - hidden - {SPACEWAR}:
            info = self.info.get(app, {})
            # Tools, SteamVR and runtimes are installed the same way.
            if str(dig(info, "common", "type")).lower() == "game":
                games[app] = self.describe(app, info, *manifests.get(app, ()))
        self.games = games

    def known(self):
        """The games of this account that Steam has written something down
        for: that were played, put in a category or looked at in the library.
        The list of all it owns is Steam's alone to read."""
        pages = (self.root / f"userdata/{self.user}/config/librarycache").glob("*.json")
        names = {*self.settings, *(page.stem for page in pages)}
        return {int(name) for name in names if name.isdigit()}.union(*(c[1] for c in self.categories))

    def collections(self):
        """The categories in Steam's library, and what is hidden there. Those
        Steam fills by itself are not written down with their games."""
        path = self.root / f"userdata/{self.user}/config/cloudstorage/cloud-storage-namespace-1.json"
        found, hidden = [], set()
        try:
            entries = json.loads(path.read_text())
            for key, entry in entries:
                if not key.startswith("user-collections.") or entry.get("is_deleted") or not entry.get("value"):
                    continue
                collection = json.loads(entry["value"])
                games = [int(app) for app in collection.get("added") or []]
                if collection.get("id") == "hidden":
                    hidden = set(games)
                elif games:
                    found.append((collection["name"], games, collection.get("id") == "favorite"))
        except ERRORS + (TypeError,) as error:
            if not isinstance(error, FileNotFoundError):
                print(f"Steam categories: {error!r}", file=sys.stderr)
        found.sort(key=lambda c: (not c[2], c[0].casefold()))
        return [(name, games) for name, games, _ in found], hidden

    def account(self):
        users = read_vdf(self.root / "config/loginusers.vdf").get("users", {})
        latest = max(users, key=lambda k: int(users[k].get("timestamp") or 0), default=STEAM_ID_BASE)
        self.user = int(latest) - STEAM_ID_BASE
        path = self.root / f"userdata/{self.user}/config/localconfig.vdf"
        return dig(read_vdf(path), "userlocalconfigstore", "software", "valve", "steam", "apps")

    def describe(self, app, info, state=None, library=None):
        game = Game(app, dig(info, "common", "name") or (state or {}).get("name", str(app)))
        mine = dig(self.settings, str(app))
        game.played = int(mine.get("lastplayed") or 0)
        game.minutes = int(mine.get("playtime") or 0)
        if state is None:
            return game
        game.installed = True
        game.folder, game.library = self.folders[app], library
        game.compat = library / "compatdata" / str(app)
        ufs = info.get("ufs", {})
        game.cloud = bool(int(ufs.get("quota") or 0) and int(ufs.get("maxnumfiles") or 0)
                          and not ufs.get("hidecloudui") and mine.get("cloudenabled") != "0")
        # 4 is installed and nothing else; more flags are an update.
        game.updating = state.get("stateflags") != "4"
        entry = self.entry(info)
        if entry is None:
            game.desktop = "On desktop"
        elif entry.get("type") in ("vr", "openxr"):
            game.vr = True
            game.desktop = "In VR"
        else:
            game.program = game.folder / entry["executable"].replace("\\", "/")
            game.directory = game.folder / entry.get("workingdir", "").replace("\\", "/")
            game.arguments = entry.get("arguments", "")
            if not entry.get("workingdir"):
                game.directory = game.program.parent
            if not game.program.is_file():
                game.desktop = "On desktop"
            elif not (game.compat / "pfx").is_dir():
                game.desktop = "On desktop"
        return game

    def entry(self, info):
        """How Steam starts it with Proton, or none for a Linux game."""
        app = info.get("appid") or info.get("common", {}).get("gameid")
        entries = [e for e in dig(info, "config", "launch").values()
                   if isinstance(e, dict) and e.get("executable") and not dig(e, "config").get("betakey")]
        systems = [str(dig(e, "config").get("oslist", "")) for e in entries]
        if any("linux" in s for s in systems) and not self.mapping(app):
            return None
        for entry, system in zip(entries, systems):
            if not system or "windows" in system:
                return entry
        return None

    def mapping(self, app):
        """The compatibility tool chosen for it in Steam."""
        config = read_vdf(self.root / "config/config.vdf")
        chosen = dig(config, "installconfigstore", "software", "valve", "steam", "compattoolmapping")
        return dig(chosen, str(app)).get("name") or dig(chosen, "0").get("name")

    def tool(self, game):
        """The folder of its Proton: the one chosen in Steam, else the one
        it last ran in."""
        name = self.mapping(game.app)
        if name:
            for manifest in (self.root / "compatibilitytools.d").glob("*/compatibilitytool.vdf"):
                if name.lower() in dig(read_vdf(manifest), "compatibilitytools", "compat_tools"):
                    return manifest.parent
            listed = dig(self.info.get(TOOLS, {}), "extended", "compat_tools", name.lower())
            if listed.get("appid") in self.folders:
                return self.folders[listed["appid"]]
            raise Trouble(f"{name} isn't installed. Start it once from Steam")
        try:
            for line in (game.compat / "config_info").read_text().splitlines():
                head, files, _ = line.partition("/files/")
                if files and (Path(head) / "proton").is_file():
                    return Path(head)
        except OSError:
            pass
        if PROTON in self.folders:
            return self.folders[PROTON]
        raise Trouble("Start it once from Steam, on your desktop")

    def art(self, app, name):
        folder = self.root / f"appcache/librarycache/{app}"
        return next((str(p) for p in sorted(folder.glob(f"**/{name}"))), "")

    def achievements(self, app):
        """How many are unlocked, and of how many, as Steam last counted."""
        path = self.root / f"userdata/{self.user}/config/librarycache/{app}.json"
        try:
            counted = dict(json.loads(path.read_text()))["achievements"]["data"]
            return counted["nAchieved"], counted["nTotal"]
        except ERRORS + (TypeError,):
            return 0, 0

    def stats(self, game):
        """What there is to know of a game, as labels and values."""
        if game.played:
            yield "Last played", when(game.played)
        if game.minutes:
            hours = game.minutes / 60
            yield "Play time", (f"{game.minutes} min" if hours < 1 else
                                f"{hours:.1f} hours" if hours < 100 else f"{hours:,.0f} hours")
        unlocked, total = self.achievements(game.app)
        if total:
            yield "Achievements", f"{unlocked} / {total}"
        if game.desktop:
            yield "Opens", game.desktop

    def tell(self):
        """Read the games again and list them: the installed ones first, and
        of those and of the others the last played."""
        try:
            self.refresh()
        except ERRORS as error:
            print(f"Steam games: {error!r}", file=sys.stderr)
        games = sorted(self.games.values(), key=lambda g: (not g.installed, -g.played, g.name.casefold()))
        in_order = [g.app for g in games]
        categories = [dict(name=name, games=[app for app in in_order if app in mine])
                      for name, mine in self.categories]
        self.emit("games", items=[dict(
            id=g.app, name=g.name, installed=g.installed, outside=bool(g.desktop), stats=list(self.stats(g)),
            banner=self.art(g.app, "library_header.jpg") or self.art(g.app, "header.jpg"),
            poster=self.art(g.app, "library_600x900.jpg"), hero=self.art(g.app, "library_hero.jpg"),
            logo=self.art(g.app, "logo.png")) for g in games],
                  categories=[c for c in categories if c["games"]])

    # Steam itself.

    def running(self):
        try:
            return "steam" in Path(f"/proc/{int(self.pid.read_text())}/comm").read_text()
        except (OSError, ValueError):
            return False

    def ask(self, *arguments):
        """Pass a request to the running Steam. With none running this would
        start one in veron, which it is not to be in."""
        if not self.running():
            raise Trouble("Steam isn't running. Start it on your desktop")
        subprocess.run(["steam", *arguments], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=20, check=False)

    def heard(self, app, offset):
        """What the cloud log says of a game from `offset` on."""
        try:
            with open(self.log, "rb") as file:
                # Steam starts the file over when it is full.
                file.seek(offset if offset <= os.fstat(file.fileno()).st_size else 0)
                text = file.read().decode("utf-8", "replace")
        except OSError:
            return []
        # A line still being written is read next time.
        return [line for line in text[:text.rfind("\n") + 1].splitlines() if f"[AppID {app}]" in line]

    def mark(self):
        try:
            return self.log.stat().st_size
        except OSError:
            return 0

    def outcome(self, app, way, offset, starts=SYNC_PATIENCE):
        """Wait for a sync to end. False if none started in time."""
        begun, since = False, time.monotonic()
        while True:
            lines = self.heard(app, offset)
            if any("Starting sync (" in line and "Sync Disabled" in line for line in lines):
                raise Off("Steam Cloud is off for this game")
            at = next((i for i, line in enumerate(lines)
                       if "Starting sync (" in line and way in re.split(r"[(,)]", line)), None)
            if at is not None:
                begun = True
                said = "\n".join(lines[at:])
                if CONFLICT.search(said):
                    raise Conflict("Pick which save to keep in Steam, on your desktop")
                if FAILED.search(said):
                    raise Trouble("Steam couldn't sync the saves")
                if DONE[way].search(said):
                    return True
            waited = time.monotonic() - since
            if not begun and waited > starts:
                return False
            if waited > SYNC_PATIENCE:
                raise Trouble("Steam didn't finish syncing the saves")
            time.sleep(0.1)

    def ask_cloud(self, app, way):
        offset = self.mark()
        self.ask(f"+cloud_sync_{way}", str(app))
        if not self.outcome(app, way, offset):
            raise Trouble("Steam didn't answer about the saves")

    # Saves.

    def files(self, game):
        """The game's cloud files on this machine, with their place in a
        backup."""
        folder = self.root / f"userdata/{self.user}/{game.app}"
        listed = read_vdf(folder / "remotecache.vdf").get(str(game.app), {})
        for name, entry in listed.items():
            if not isinstance(entry, dict):
                continue
            root = int(entry.get("root") or 0)
            base = (folder / "remote" if root == 0 else game.folder if root == 1
                    else game.compat / ROOTS[root] if root in ROOTS else None)
            if base is None or ".." in Path(name).parts or Path(name).is_absolute():
                continue
            if path := exact(base, name):
                yield path, Path(str(root)) / path.relative_to(base)

    def back_up(self, game):
        """Keep a copy of the saves as they are, unless the newest copy is
        the same."""
        files = list(self.files(game))
        if not files:
            return
        folder = self.saves / str(game.app)
        kept = sorted(p for p in folder.glob("*") if p.is_dir() and p.name[:1].isdigit())
        if kept and all((kept[-1] / to).is_file() and filecmp.cmp(path, kept[-1] / to, shallow=False)
                        for path, to in files):
            return
        copy = folder / time.strftime("%Y%m%d-%H%M%S")
        partial = folder / ("." + copy.name)
        for path, to in files:
            (partial / to).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, partial / to)
        partial.rename(copy)
        for old in kept[:max(0, len(kept) + 1 - BACKUPS)]:
            shutil.rmtree(old)

    # Playing.

    def command(self, game):
        """The shell command Steam would run, its launch options included."""
        tool = self.tool(game)
        manifest = read_vdf(tool / "toolmanifest.vdf").get("manifest", {})
        parts, tools = [str(tool / "proton"), "waitforexitandrun", str(game.program)], [tool]
        needs = manifest.get("require_tool_appid", "")
        if needs:
            runtime = self.folders.get(int(needs))
            if runtime is None:
                raise Trouble("Start it once from Steam, on your desktop")
            tools.append(runtime)
            parts = [str(runtime / "_v2-entry-point"), "--verb=waitforexitandrun", "--", *parts]
        line = " ".join([shlex.join(parts), game.arguments]).strip()
        options = dig(self.settings, str(game.app)).get("launchoptions", "").strip()
        if "%command%" in options:
            line = options.replace("%command%", line)
        elif options:
            line = f"{line} {options}"
        return line, tools

    def environment(self, game, tools):
        app = str(game.app)
        env = dict(os.environ, SteamAppId=app, SteamGameId=app, SteamOverlayGameId=app,
                   STEAM_COMPAT_APP_ID=app, STEAM_COMPAT_CLIENT_INSTALL_PATH=str(self.root),
                   STEAM_COMPAT_DATA_PATH=str(game.compat), STEAM_COMPAT_INSTALL_PATH=str(game.folder),
                   STEAM_COMPAT_LIBRARY_PATHS=str(game.library),
                   STEAM_COMPAT_TOOL_PATHS=":".join(map(str, tools)),
                   STEAM_COMPAT_SHADER_PATH=str(game.library / "shadercache" / app))
        # Proton draws through X11; this would lead nowhere.
        env.pop("WAYLAND_DISPLAY", None)
        return env

    def open_already(self, app):
        mark = f"SteamAppId={app}".encode()
        for path in Path("/proc").glob("[0-9]*/environ"):
            try:
                if mark in path.read_bytes().split(b"\0"):
                    return True
            except OSError:
                continue
        return False

    def say(self, app, phase="", note="", trouble=""):
        self.emit("game", id=app, phase=phase, note=note, trouble=trouble)

    def start(self, app, job):
        """Do `job` for a game in the background, one at a time."""
        with self.lock:
            if app in self.busy or app not in self.games:
                return
            self.busy.add(app)

        def work():
            try:
                job(self.games[app])
            except Trouble as trouble:
                self.say(app, note=str(trouble), trouble=trouble.kind)
            except ERRORS as error:
                print(f"Steam game {app}: {error!r}", file=sys.stderr)
                self.say(app, note="Something went wrong. Try it from Steam", trouble="failed")
            finally:
                with self.lock:
                    self.busy.discard(app)

        threading.Thread(target=work, daemon=True).start()

    def play(self, app, anyway=False):
        self.start(app, lambda game: self.run(game, anyway))

    def run(self, game, anyway):
        app = game.app
        # The options, the Proton chosen and the updates may have changed.
        self.refresh()
        game = self.games.get(app, game)
        if not game.installed:
            # Where to, and whether there is room, is asked in Steam.
            self.ask(f"steam://install/{app}")
            self.say(app, "starting", "Confirm it in the SteamVR menu")
            time.sleep(HANDED_OVER)
            self.say(app)
            return
        if game.desktop:
            self.ask(f"steam://rungameid/{app}")
            self.say(app, "starting", "Starting in VR" if game.vr else "Opening on your desktop")
            time.sleep(HANDED_OVER)
            self.say(app)
            return
        if not self.running():
            raise Trouble("Steam isn't running. Start it on your desktop")
        if game.updating:
            raise Trouble("It needs an update. Open Steam on your desktop")
        if self.open_already(app):
            raise Trouble("It's already open")
        if "DISPLAY" not in os.environ:
            raise Trouble("veron has no X11 display for it")
        line, tools = self.command(game)
        self.back_up(game)
        cloud = game.cloud
        if cloud and not anyway:
            self.say(app, "syncing", "Getting your latest saves")
            try:
                self.ask_cloud(app, "down")
            except Off:
                cloud = False
            except Conflict:
                raise
            except Trouble as trouble:
                raise Unsynced(str(trouble)) from trouble
        self.say(app, "starting")
        offset, since = self.mark(), time.monotonic()
        process = subprocess.Popen(["/bin/sh", "-c", line], cwd=game.directory,
                                   env=self.environment(game, tools), start_new_session=True)
        try:
            process.wait(STARTS)
        except subprocess.TimeoutExpired:
            self.say(app, "running")
            process.wait()
        lasted = time.monotonic() - since
        if cloud:
            self.say(app, "saving", "Saving to Steam Cloud")
            # Steam sees it end and uploads. If it did not, it is asked to.
            if not self.outcome(app, "up", offset, UPLOAD_STARTS):
                self.ask_cloud(app, "up")
        if lasted < STARTS and process.returncode:
            raise Trouble("It closed right away. Try it from Steam")
        self.say(app)


def when(stamp):
    """A day, as one would say it."""
    day, today = (datetime.date.fromtimestamp(t) for t in (stamp, time.time()))
    if day >= today:
        return "Today"
    if (today - day).days == 1:
        return "Yesterday"
    return f"{day:%b} {day.day}" + (f", {day.year}" if day.year != today.year else "")


def exact(base, name):
    """`name` under `base`. Windows games do not mind the case of a name, and
    keys of remotecache.vdf are read in lower case."""
    path = base
    for part in Path(name).parts:
        if not (path / part).exists():
            try:
                part = next(p.name for p in path.iterdir() if p.name.lower() == part.lower())
            except (OSError, StopIteration):
                return None
        path = path / part
    return path if path.is_file() else None
