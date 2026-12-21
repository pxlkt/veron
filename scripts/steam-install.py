#!/usr/bin/env python3
"""Install veron's service, put veron in SteamVR's library, and download the
speech models for dictation.

veron runs on its own, as a service of the desktop session. SteamVR sees a
scene application, like a game, that comes and goes while the service runs.

- systemd: writes veron.service, from scripts/veron.service, to the user's
  units. A package has its own, so then an earlier one here is removed. It
  is neither enabled nor started: the library entry starts it.
- SteamVR: writes a .vrmanifest for scripts/steam-launch.sh as a scene
  application, with its pictures from assets/steam, and adds it to SteamVR's
  appconfig.json. SteamVR rewrites its configuration on exit, so SteamVR
  must not be running.
- Screen sharing: runs scripts/portal.py, so that apps in veron can share its
  windows.
- Speech: runs scripts/speech.py, which gets about 730 MB the first time.

Steam's own library gets no shortcut: SteamVR lists those as well, and would
show veron twice. The script refuses while SteamVR runs. Run it again at any
time; it updates its own entries and leaves the rest alone. --remove takes
them out again, and leaves the user's own files.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

APP_KEY = "pxl.veron"
NAME = "veron"
REPO = Path(__file__).resolve().parent.parent
BINARY = REPO / "target/release/veron"
LAUNCH = REPO / "scripts" / "steam-launch.sh"
ART = REPO / "assets" / "steam"
STEAM = Path.home() / ".local/share/Steam"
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


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--remove", action="store_true", help="take veron out of SteamVR's library")
    wanted = not parser.parse_args().remove
    # Check before the first write, so a refusal leaves nothing half done.
    if running("vrserver", "vrmonitor"):
        sys.exit("SteamVR is running; quit it first, it rewrites its app configuration on exit")
    if wanted and not CONFIG.is_dir():
        sys.exit(f"no Steam in {STEAM}; install SteamVR and open Steam once first")
    service(wanted and BINARY.exists())
    steamvr(wanted)
    portal = [sys.executable, "-B", REPO / "scripts/portal.py", *([] if wanted else ["--remove"])]
    if subprocess.run(portal).returncode:
        print("apps in veron share the desktop's screens, not veron's windows", file=sys.stderr)
    print("veron is in SteamVR's library" if wanted else "veron is out of SteamVR's library", flush=True)
    # Last, as veron works without it.
    if wanted and subprocess.run([sys.executable, "-B", REPO / "scripts/speech.py"]).returncode:
        sys.exit("dictation has no speech model yet; run this again to get it. The rest is ready")


if __name__ == "__main__":
    main()
