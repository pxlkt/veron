"""Against a made-up Steam folder, with stand-ins for Steam and a game."""
import json
import os
import struct
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

import steam
from steam import Steam

ME = 1000
APP = 10


def catalog(records):
    """A shard of appcache/appinfo."""
    names, blobs, table = [], b"", b""

    def pack(tree):
        out = b""
        for key, value in tree.items():
            if key not in names:
                names.append(key)
            kind = 0 if isinstance(value, dict) else 1 if isinstance(value, str) else 2
            out += struct.pack("<BI", kind, names.index(key))
            out += (pack(value) if kind == 0 else value.encode() + b"\0" if kind == 1
                    else struct.pack("<i", value))
        return out + b"\x08"

    for app, record in records.items():
        blob = b"#" * 20 + pack({"appinfo": record})
        table += struct.pack("<4I", app, len(blobs), len(blob), 64) + bytes(64)
        blobs += blob
    strings = b"".join(n.encode() + b"\0" for n in names)
    head = struct.pack("<9I", steam.INFO_MAGIC, 1, 0, 256, len(records), len(table),
                       len(names), len(strings), len(blobs))
    return head.ljust(44, b"\0") + table + strings + blobs


def game(name, *entries, kind="Game", quota=100):
    return {"appid": 0, "common": {"name": name, "type": kind}, "ufs": {"quota": quota, "maxnumfiles": 5},
            "config": {"launch": {str(i): e for i, e in enumerate(entries)}}}


class SteamTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.root = self.home / ".local/share/Steam"
        self.events = []
        self.write("config/loginusers.vdf", '"users" { "%d" { "Timestamp" "5" } "%d" { "Timestamp" "9" } }'
                   % (steam.STEAM_ID_BASE + 1, steam.STEAM_ID_BASE + ME))
        self.options("")
        windows = {"executable": "bin\\Run.exe", "config": {"oslist": "windows"}}
        self.install(APP, "Hedgehog", "bin/Run.exe")
        self.install(20, "Native", "run")
        self.install(30, "Goggles", "vr.exe")
        self.install(steam.PROTON, "Proton", "proton")
        self.install(40, "Runtime", "_v2-entry-point")
        self.write("steamapps/common/Proton/toolmanifest.vdf", '"manifest" { "require_tool_appid" "40" }')
        self.records = {
            APP: game("Hedgehog", windows),
            20: game("Native", windows, {"executable": "run", "config": {"oslist": "linux"}}),
            30: game("Goggles", {"executable": "vr.exe", "type": "vr"}),
            steam.PROTON: game("Proton", kind="Tool"), 40: game("Runtime", kind="Tool")}
        (self.root / "appcache/appinfo").mkdir(parents=True)
        (self.root / "appcache/appinfo/appinfo_00.vdf").write_bytes(catalog(self.records))
        self.save = self.write(f"steamapps/compatdata/{APP}/{steam.ROOTS[4]}/Sega/Slot.sav", "one")
        self.write(f"userdata/{ME}/{APP}/remotecache.vdf",
                   '"10" { "ChangeNumber" "3" "Sega/Slot.sav" { "root" "4" } "../../x" { "root" "4" } }')
        self.write(f"userdata/{ME}/config/librarycache/{APP}.json",
                   '[["achievements", {"data": {"nAchieved": 3, "nTotal": 9}}]]')
        self.log = self.write("logs/cloud_log.txt", "")
        self.steam = Steam(lambda event, **data: self.events.append((event, data)),
                           self.home, self.home / "data")
        self.steam.refresh()

    def write(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def options(self, options):
        self.write(f"userdata/{ME}/config/localconfig.vdf",
                   '"UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" { "10" {'
                   '"LastPlayed" "7" "Playtime" "120" "LaunchOptions" "%s" } } } } } }' % options.replace('"', '\\"'))

    def install(self, app, name, program):
        self.write(f"steamapps/appmanifest_{app}.acf",
                   '"AppState" { "appid" "%d" "name" "%s" "StateFlags" "4" "installdir" "%s" }'
                   % (app, name, name))
        self.write(f"steamapps/common/{name}/{program}", "")

    def says(self, *lines, app=APP):
        with open(self.log, "a") as file:
            file.writelines(f"[now] [AppID {app}] {line}\n" for line in lines)

    def test_the_games_and_who_starts_them(self):
        self.steam.tell()
        (event, data), = self.events
        self.assertEqual(event, "games")
        # The one played first, then by name. Tools are not games.
        self.assertEqual([g["name"] for g in data["items"]], ["Hedgehog", "Goggles", "Native"])
        self.assertEqual([g["outside"] for g in data["items"]], [False, True, True])
        self.assertTrue(self.steam.games[30].vr)
        hedgehog = dict(data["items"][0]["stats"])
        self.assertEqual(hedgehog, {"Last played": hedgehog["Last played"], "Play time": "2.0 hours",
                                    "Achievements": "3 / 9"})
        self.assertEqual(data["items"][1]["stats"], [("Opens", "In VR")])
        # A layout that has changed leaves no games rather than wrong ones.
        path = self.root / "appcache/appinfo/appinfo_00.vdf"
        path.write_bytes(path.read_bytes() + b"more")
        self.steam.tell()
        self.assertEqual(self.events[-1][1]["items"], [])

    def test_games_that_are_not_installed_and_the_categories(self):
        def collection(name, games, key=None, **more):
            key = key or name.lower()
            value = json.dumps({"id": key, "name": name, "added": games, "removed": []})
            return [f"user-collections.{key}", {"key": key, "value": value, **more}]

        self.write(f"userdata/{ME}/config/cloudstorage/cloud-storage-namespace-1.json", json.dumps([
            ["something-else", {"value": "[]"}], collection("Next", [50, APP]), collection("Empty", []),
            collection("Old", [20], is_deleted=True), collection("Favorites", [20], "favorite"),
            collection("Hidden", [30], "hidden")]))
        self.write(f"userdata/{ME}/config/librarycache/60.json", "[]")
        art = self.write("appcache/librarycache/50/abc/header.jpg", "")
        self.records |= {50: game("Wanted"), 60: game("Looked at"), 480: game("Spacewar")}
        (self.root / "appcache/appinfo/appinfo_00.vdf").write_bytes(catalog(self.records))
        self.steam.tell()
        data = self.events[-1][1]
        # What is hidden in Steam is hidden here, and the installed ones lead.
        self.assertEqual([(g["name"], g["installed"]) for g in data["items"]],
                         [("Hedgehog", True), ("Native", True), ("Looked at", False), ("Wanted", False)])
        self.assertEqual(data["items"][3]["banner"], str(art))
        self.assertEqual(data["categories"], [dict(name="Favorites", games=[20]), dict(name="Next", games=[APP, 50])])
        # To play one is to have Steam install it.
        with patch.object(self.steam, "ask") as ask, patch("steam.HANDED_OVER", 0):
            self.steam.run(self.steam.games[50], False)
        ask.assert_called_once_with("steam://install/50")
        self.assertEqual([e[1]["phase"] for e in self.events[-2:]], ["starting", ""])

    def test_days_are_said_plainly(self):
        now = time.mktime((2026, 1, 2, 12, 0, 0, 0, 0, -1))
        with patch("steam.time.time", lambda: now):
            days = [steam.when(now - 86400 * n) for n in (0, 1, 2)]
        self.assertEqual(days, ["Today", "Yesterday", "Dec 31, 2025"])

    def test_the_command_is_steams_own(self):
        tools = self.root / "steamapps/common"
        program = f"{tools}/Runtime/_v2-entry-point --verb=waitforexitandrun -- " \
                  f"{tools}/Proton/proton waitforexitandrun {tools}/Hedgehog/bin/Run.exe"
        line, used = self.steam.command(self.steam.games[APP])
        self.assertEqual(line, program)
        env = self.steam.environment(self.steam.games[APP], used)
        self.assertEqual(env["STEAM_COMPAT_TOOL_PATHS"], f"{tools}/Proton:{tools}/Runtime")
        for options, wanted in [('A="b c" %command% -x', f'A="b c" {program} -x'), ("-fast", f"{program} -fast")]:
            self.options(options)
            self.steam.refresh()
            self.assertEqual(self.steam.command(self.steam.games[APP])[0], wanted)

    def test_backups_keep_what_changed(self):
        hedgehog = self.steam.games[APP]
        stamps = iter(f"2026010{i}-000000" for i in range(9))
        with patch("steam.time.strftime", lambda _: next(stamps)):
            self.steam.back_up(hedgehog)
            self.steam.back_up(hedgehog)
            kept = lambda: sorted((self.home / "data/veron/saves/10").iterdir())
            self.assertEqual(len(kept()), 1)
            for i in range(6):
                self.save.write_text(f"later {i}")
                self.steam.back_up(hedgehog)
        self.assertEqual(len(kept()), steam.BACKUPS)
        self.assertEqual([(p / "4/Sega/Slot.sav").read_text() for p in kept()],
                         [f"later {i}" for i in range(1, 6)])

    def test_what_the_cloud_log_says(self):
        down = "Starting sync (AC Launch,down,)"
        cases = [
            (["Upload complete in build list", down, "Successfully synced to ChangeNumber 0"], True),
            ([down, "no conflicting files found", "Not running AutoCloud. No config data found"], True),
            ([down, "Download failed due to conflicts in build list"], steam.Conflict),
            ([down, "Download complete, result No Connection"], steam.Trouble),
            ([down, "Sync Failed"], steam.Trouble),
            ([down], steam.Trouble),
            (["Starting sync (up,AC Exit,)", "Successfully synced to ChangeNumber 0"], False),
        ]
        with patch("steam.SYNC_PATIENCE", 0.3):
            for lines, wanted in cases:
                mark = self.steam.mark()
                self.says(*lines)
                self.says("Sync Failed", app=11)
                if isinstance(wanted, bool):
                    self.assertEqual(self.steam.outcome(APP, "down", mark, 0.2), wanted, lines)
                else:
                    with self.assertRaises(wanted) as raised:
                        self.steam.outcome(APP, "down", mark, 0.2)
                    self.assertIs(type(raised.exception), wanted, lines)
        # Steam starts the file over.
        mark = self.steam.mark()
        self.log.write_text("")
        self.says(down, "Successfully synced to ChangeNumber 0")
        self.assertTrue(self.steam.outcome(APP, "down", mark))

    def play(self, ask, anyway=False, line="exit 0"):
        self.events.clear()
        asked = []

        def answer(*arguments):
            asked.append(arguments[0])
            ask(arguments[0])

        with patch.object(self.steam, "ask", answer), patch.object(self.steam, "running", lambda: True), \
                patch.object(self.steam, "open_already", lambda _: False), \
                patch.object(self.steam, "command", lambda _: (line, [])), \
                patch.dict(os.environ, DISPLAY=":9"), \
                patch("steam.SYNC_PATIENCE", 0.3), patch("steam.UPLOAD_STARTS", 0.3):
            self.steam.play(APP, anyway)
            deadline = time.monotonic() + 5
            while self.steam.busy:
                self.assertLess(time.monotonic(), deadline)
                time.sleep(0.01)
        return asked, [(e["phase"], e["trouble"]) for _, e in self.events]

    def answer(self, request):
        way = request.removeprefix("+cloud_sync_")
        self.says(f"Starting sync ({way},)", "Successfully synced to ChangeNumber 0" if way == "down"
                  else "Upload complete, result OK")

    def test_a_game_is_played_between_two_syncs(self):
        out = self.home / "out"
        line = f'echo "$SteamAppId $PWD" > {out}'
        asked, phases = self.play(self.answer, line=line)
        self.assertEqual(asked, ["+cloud_sync_down", "+cloud_sync_up"])
        self.assertEqual(phases, [("syncing", ""), ("starting", ""), ("saving", ""), ("", "")])
        self.assertEqual(out.read_text().strip(), f"10 {self.root}/steamapps/common/Hedgehog/bin")
        # Steam's own upload is enough.
        upload = f"printf '[AppID 10] Starting sync (up,AC Exit,)\\n[AppID 10] Upload complete in build list\\n'"
        asked, _ = self.play(self.answer, line=f"{upload} >> {self.log}")
        self.assertEqual(asked, ["+cloud_sync_down"])

    def test_old_saves_are_the_users_choice_and_conflicts_steams(self):
        asked, phases = self.play(lambda _: None)
        self.assertEqual((asked, phases[-1]), (["+cloud_sync_down"], ("", "unsynced")))
        asked, phases = self.play(self.answer, anyway=True)
        self.assertEqual((asked, phases[-1]), (["+cloud_sync_up"], ("", "")))
        asked, phases = self.play(lambda _: self.says("Starting sync (down,)", "creating a conflict"))
        self.assertEqual((asked, phases[-1]), (["+cloud_sync_down"], ("", "conflict")))
        # Where Steam syncs nothing there is nothing to wait for.
        asked, phases = self.play(lambda _: self.says("Starting sync (AC Launch,Sync Disabled,)"))
        self.assertEqual((asked, phases[-1]), (["+cloud_sync_down"], ("", "")))
        # The saves were kept before anything was asked of Steam.
        self.assertTrue(any((self.home / "data").rglob("Slot.sav")))

    def test_nothing_is_asked_of_a_steam_that_is_not_there(self):
        with patch("steam.subprocess.run") as run, self.assertRaises(steam.Trouble):
            self.steam.ask("+cloud_sync_down", "10")
        run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
