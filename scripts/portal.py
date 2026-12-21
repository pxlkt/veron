#!/usr/bin/env python3
"""Let apps in veron share veron's windows, such as in a call.

Apps ask xdg-desktop-portal for a window or a screen, which asks one backend
for all of them. This makes that services/portal.py, which hands requests
from apps in veron to veron and leaves every other to the desktop's own
backend. Three files of the user's do it, and --remove takes them out again:

- xdg-desktop-portal/portals/veron.portal says that there is such a backend.
- dbus-1/services/...desktop.veron.service starts it when it is wanted.
- xdg-desktop-portal/<desktop>-portals.conf prefers it for screen sharing. It
  is what the desktop has there, or the user, with that one line changed.

The portal reads them when it starts, so it is restarted, unless --later is
given. That ends what apps are sharing just then.
"""
import argparse
import os
import subprocess
import sys
from configparser import ConfigParser
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
NAME = "org.freedesktop.impl.portal.desktop.veron"
CAST = "org.freedesktop.impl.portal.ScreenCast"
DATA = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
CONFIG = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config")
PORTAL = DATA / "xdg-desktop-portal/portals/veron.portal"
SERVICE = DATA / f"dbus-1/services/{NAME}.service"
# The line that says a file here is made by this script alone.
MADE = "# Made by veron. Without this file the desktop's own is used.\n"


def folders(variable: str, default: str) -> list[Path]:
    return [Path(p) for p in (os.environ.get(variable) or default).split(":") if p]


def desktop() -> str:
    names = [n for n in os.environ.get("XDG_CURRENT_DESKTOP", "").casefold().split(":") if n]
    return names[0] if names else ""


def reader() -> ConfigParser:
    config = ConfigParser(interpolation=None, delimiters=("=",))
    # Interfaces have capitals.
    config.optionxform = str
    return config


def standing(name: str) -> ConfigParser:
    """What the portal goes by without this script's file."""
    config = reader()
    places = [CONFIG, *folders("XDG_CONFIG_DIRS", "/etc/xdg"), Path("/etc"), DATA,
              *folders("XDG_DATA_DIRS", "/usr/local/share:/usr/share"), Path("/usr/share")]
    for place in places:
        for file in (f"{name}-portals.conf", "portals.conf") if name else ("portals.conf",):
            path = place / "xdg-desktop-portal" / file
            if path.is_file() and not path.read_text().startswith(MADE):
                config.read(path)
                return config
    return config


def preference(name: str) -> Path:
    return CONFIG / "xdg-desktop-portal" / (f"{name}-portals.conf" if name else "portals.conf")


def write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(text)
    tmp.replace(path)
    print(f"installed {path}")


def install(name: str) -> None:
    path = preference(name)
    if path.is_file() and not path.read_text().startswith(MADE):
        # The user's own. It stays theirs, with the one line in it.
        text = path.read_text()
        if f"{CAST}=" not in text:
            write(path, text.rstrip("\n") + f"\n{CAST}=veron\n")
        elif f"{CAST}=veron" not in text:
            sys.exit(f"{path} says who shares the screen already; set {CAST}=veron there to let veron")
    else:
        config = standing(name)
        if "preferred" not in config:
            config["preferred"] = {"default": "*"}
        config["preferred"][CAST] = "veron"
        lines = [f"{key}={value}" for key, value in config["preferred"].items()]
        write(path, MADE + "\n".join(["[preferred]", *lines]) + "\n")
    write(PORTAL, f"[portal]\nDBusName={NAME}\nInterfaces={CAST};\n")
    # Quotes would become part of the path.
    script = str(REPO / "services/portal.py").replace("\\", "\\\\").replace(" ", "\\ ")
    write(SERVICE, f"[D-BUS Service]\nName={NAME}\nExec=/usr/bin/python3 -B {script}\n")


def remove(name: str) -> None:
    path = preference(name)
    if path.is_file():
        text = path.read_text()
        if text.startswith(MADE):
            path.unlink()
            print(f"removed {path}")
        elif f"{CAST}=veron\n" in text:
            write(path, text.replace(f"{CAST}=veron\n", ""))
    for file in PORTAL, SERVICE:
        if file.is_file():
            file.unlink()
            print(f"removed {file}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--remove", action="store_true", help="leave screen sharing to the desktop again")
    parser.add_argument("--later", action="store_true", help="wait for the next login to use it")
    options = parser.parse_args()
    (remove if options.remove else install)(desktop())
    if not options.later:
        subprocess.run(["busctl", "--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
                        "org.freedesktop.DBus", "ReloadConfig"], check=False, stdout=subprocess.DEVNULL)
        subprocess.run(["systemctl", "--user", "try-restart", "xdg-desktop-portal"], check=False)


if __name__ == "__main__":
    main()
