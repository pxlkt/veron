#!/usr/bin/env python3
"""Install veron's service, put veron in SteamVR's library, and download the
speech models for dictation.

veron runs on its own, as a service of the desktop session. SteamVR sees a
scene application, like a game, that comes and goes while the service runs.

- systemd: writes veron.service, from scripts/veron.service, to the user's
  units. A package of the system's has its own, so then an earlier one here is
  removed. It
  is neither enabled nor started: the library entry starts it.
- SteamVR: writes a .vrmanifest for scripts/steam-launch.sh as a scene
  application, with its pictures from assets/steam, and adds it to SteamVR's
  appconfig.json. SteamVR rewrites its configuration on exit, so SteamVR
  must not be running.
- Screen sharing: runs scripts/portal.py, so that apps in veron can share its
  windows.
- Speech: runs scripts/speech.py, which gets about 730 MB the first time.

Steam's own library gets no shortcut unless --steam asks for one. SteamVR
passes veron on to Steam while it runs, under an app ID that is new each time,
so Steam has no pictures for that entry. The shortcut keeps its ID and has them
all: poster, banner, hero, logo and icon. It is left out of SteamVR's library,
but Steam's shows both entries while SteamVR runs. Steam rewrites its shortcuts
on exit, so it must not be running for this.

The script refuses while SteamVR runs. Run it again at any
time; it updates its own entries and leaves the rest alone. --remove takes
them out again, and leaves the user's own files.
"""
import argparse
import json
import os
import shutil
import subprocess
import struct
import sys
import zlib
from pathlib import Path

APP_KEY = "pxl.veron"
NAME = "veron"
REPO = Path(__file__).resolve().parent.parent
# Installed, this is share/veron, and the program is in bin beside share.
PREFIX = REPO.parent.parent
BINARY = next((p for p in (REPO / "target/release/veron", PREFIX / "bin/veron") if p.exists()), None)
PACKAGED = (PREFIX / "lib/systemd/user/veron.service").exists()
LAUNCH = REPO / "scripts" / "steam-launch.sh"
ART = REPO / "assets" / "steam"
# Debian's Steam is in a folder of its own, and links to it from here.
STEAM = next((p for p in (Path.home() / ".local/share/Steam", Path.home() / ".steam/steam") if (p / "config").is_dir()),
             Path.home() / ".local/share/Steam").resolve()
CONFIG = STEAM / "config"
UNITS = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "systemd/user"
DATA = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "veron"


def write_json(path: Path, value) -> None:
    tmp = path.with_suffix(path.suffix + ".tmp")
    tmp.write_text(json.dumps(value, indent=3) + "\n")
    tmp.replace(path)


def running(*names: str) -> bool:
    return any(subprocess.run(["pgrep", "-x", n], capture_output=True).returncode == 0 for n in names)


def service(wanted: bool) -> None:
    unit = UNITS / "veron.service"
    if wanted:
        # A % starts a specifier in a unit file.
        text = (REPO / "scripts/veron.service").read_text().replace("@VERON@", str(BINARY).replace("%", "%%"))
        UNITS.mkdir(parents=True, exist_ok=True)
        unit.write_text(text)
        print(f"installed {unit}")
    elif unit.exists():
        unit.unlink()
        print(f"removed {unit}")
    else:
        return
    subprocess.run(["systemctl", "--user", "daemon-reload"], check=True)


def steamvr(wanted: bool) -> None:
    appconfig = CONFIG / "appconfig.json"
    config = json.loads(appconfig.read_text()) if appconfig.exists() else {}
    paths = config.setdefault("manifest_paths", [])
    manifest = DATA / "veron.vrmanifest"
    if not wanted:
        for name in ("veron.vrmanifest", "wide.png", "tall.png"):
            (DATA / name).unlink(missing_ok=True)
        if str(manifest) in paths:
            paths.remove(str(manifest))
            write_json(appconfig, config)
        return
    DATA.mkdir(parents=True, exist_ok=True)
    # Beside the manifest, which names them relative to itself.
    for picture in ("wide.png", "tall.png"):
        shutil.copyfile(ART / picture, DATA / picture)
    write_json(manifest, {
        "source": "builtin",
        "applications": [{
            "app_key": APP_KEY,
            "launch_type": "binary",
            "binary_path_linux": str(LAUNCH),
            "image_path": "wide.png",
            "image_path_capsule": "tall.png",
            "strings": {"en_us": {"name": NAME, "description": "VR desktop"}},
        }],
    })
    if str(manifest) not in paths:
        paths.append(str(manifest))
    write_json(appconfig, config)


def read_vdf(data: bytes, at: int = 0) -> tuple[list, int]:
    """A map of Steam's binary format as [kind, key, value], in its order."""
    entries = []
    while (kind := data[at]) != 8:
        end = data.index(0, at + 1)
        key, at = data[at + 1:end], end + 1
        if kind == 0:
            value, at = read_vdf(data, at)
        elif kind == 1:
            end = data.index(0, at)
            value, at = data[at:end], end + 1
        elif kind == 2:
            value, at = data[at:at + 4], at + 4
        else:
            raise ValueError(f"unknown kind {kind} in Steam's shortcuts")
        entries.append([kind, key, value])
    return entries, at + 1


def write_vdf(entries: list) -> bytes:
    return b"".join(
        bytes([kind]) + key + b"\0" + (write_vdf(value) if kind == 0 else value + b"\0" * (kind == 1))
        for kind, key, value in entries) + b"\x08"


def shortcuts() -> list[Path]:
    """Where each of Steam's users here keeps theirs."""
    return [p / "config/shortcuts.vdf" for p in sorted((STEAM / "userdata").glob("[1-9]*"))
            if (p / "config").is_dir()]


def is_veron(entry: list) -> bool:
    return any(key.lower() == b"exe" and value.strip(b'"') == str(LAUNCH).encode() for _, key, value in entry[2])


def listed(path: Path) -> bool:
    return path.exists() and str(LAUNCH).encode() in path.read_bytes()


def steam(wanted: bool) -> None:
    exe = f'"{LAUNCH}"'
    app = zlib.crc32((exe + NAME).encode()) | 0x80000000
    art = {f"{app}.png": "wide.png", f"{app}p.png": "tall.png",
           f"{app}_hero.png": "hero.png", f"{app}_logo.png": "logo.png"}
    for path in shortcuts():
        if not wanted and not listed(path):
            continue
        tree = read_vdf(path.read_bytes())[0] if path.exists() else [[0, b"shortcuts", []]]
        # They are numbered from 0.
        entries = [value for _, _, value in tree[0][2] if not is_veron([0, b"", value])]
        grid = path.parent / "grid"
        if wanted:
            icon = DATA / "icon.png"
            shutil.copyfile(ART / "icon.png", icon)
            grid.mkdir(exist_ok=True)
            for name, picture in art.items():
                shutil.copyfile(ART / picture, grid / name)
            texts = {"AppName": NAME, "Exe": exe, "StartDir": f'"{REPO}"', "icon": str(icon)}
            entries.append(
                [[2, b"appid", struct.pack("<I", app)]]
                + [[1, key.encode(), value.encode()] for key, value in texts.items()]
                + [[2, b"AllowOverlay", struct.pack("<I", 0)], [2, b"OpenVR", struct.pack("<I", 0)]])
        else:
            (DATA / "icon.png").unlink(missing_ok=True)
            for name in art:
                (grid / name).unlink(missing_ok=True)
        tree[0][2] = [[0, str(i).encode(), entry] for i, entry in enumerate(entries)]
        if path.exists():
            shutil.copyfile(path, path.with_suffix(".vdf.veron-backup"))
        tmp = path.with_suffix(".vdf.tmp")
        tmp.write_bytes(write_vdf(tree))
        tmp.replace(path)
        print("veron is in Steam's library" if wanted else "veron is out of Steam's library")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--remove", action="store_true", help="take veron out of SteamVR's library")
    parser.add_argument("--steam", action="store_true", help="put it in Steam's own library too, with its pictures")
    options = parser.parse_args()
    wanted = not options.remove
    # One that is there already is kept up to date.
    shortcut = options.steam or any(map(listed, shortcuts()))
    # Check before the first write, so a refusal leaves nothing half done.
    if running("vrserver", "vrmonitor"):
        sys.exit("SteamVR is running; quit it first, it rewrites its app configuration on exit")
    if wanted and not CONFIG.is_dir():
        sys.exit(f"no Steam in {STEAM}; install SteamVR and open Steam once first")
    if shortcut and running("steam"):
        sys.exit("Steam is running; quit it first, it rewrites its shortcuts on exit")
    service(wanted and BINARY is not None and not PACKAGED)
    steamvr(wanted)
    if shortcut:
        steam(wanted)
    portal = [sys.executable, "-B", REPO / "scripts/portal.py", *([] if wanted else ["--remove"])]
    if subprocess.run(portal).returncode:
        print("apps in veron share the desktop's screens, not veron's windows", file=sys.stderr)
    print("veron is in SteamVR's library" if wanted else "veron is out of SteamVR's library", flush=True)
    # Last, as veron works without it.
    if wanted and subprocess.run([sys.executable, "-B", REPO / "scripts/speech.py"]).returncode:
        sys.exit("dictation has no speech model yet; run this again to get it. The rest is ready")


if __name__ == "__main__":
    main()
