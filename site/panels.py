#!/usr/bin/env python3
"""Writes the panels in img/ as Veron draws them, transparent around the glass.

    ./panels.py [a `games` event of services/steam.py, as JSON]

Without that the picture of the games stays as it is. Needs Pillow, and what building Veron and its Vulkan tests needs.
"""
import os
import pathlib
import re
import subprocess
import sys
import tempfile

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent


def cards(picture):
    """The panel's cards, which stand side by side on one surface."""
    alpha = picture.getchannel("A")
    column = [alpha.crop((x, 0, x + 1, picture.height)).getbbox() is not None for x in range(picture.width)]
    edges = [x for x in range(1, len(column)) if column[x] != column[x - 1]]
    edges = [0, *edges, picture.width] if column[0] else [*edges, picture.width]
    return [(a, b) for a, b in zip(edges[::2], edges[1::2])]


def save(picture, name):
    target = HERE / "img" / f"{name}.webp"
    picture.save(target, quality=90, method=6, exact=False)
    print(target.name, picture.size, f"{target.stat().st_size // 1000} kB")


with tempfile.TemporaryDirectory() as tmp:
    env = {**os.environ, "VERON_ART_DIR": tmp}
    if len(sys.argv) > 1:
        env["VERON_GAMES"] = str(pathlib.Path(sys.argv[1]).resolve())
    subprocess.run(["cargo", "test", "--release", "website_art", "--", "--ignored"],
                   cwd=HERE.parent, env=env, check=True)
    shots = {}
    for file in sorted(pathlib.Path(tmp).glob("*.rgba")):
        name, w, h = re.fullmatch(r"(.+)-(\d+)x(\d+)", file.stem).groups()
        # The engine's pixels are premultiplied, and a picture's are not.
        shots[name] = Image.frombytes("RGBa", (int(w), int(h)), file.read_bytes()).convert("RGBA")

# The rooms and the seats take turns on the first card: here they are beside each
# other. Of the lobby everything is there but the last card, which is one's own.
rooms, seats, lobby = (shots.pop(name) for name in ("rooms", "seats", "lobby"))
first, second, last = cards(rooms)
theater = Image.new("RGBA", (second[0] + first[1], rooms.height))
theater.paste(rooms.crop((0, 0, first[1], rooms.height)))
theater.paste(seats.crop((0, 0, first[1], rooms.height)), (second[0], 0))
shots["theater"] = theater
shots["lobby"] = lobby.crop((0, 0, second[1], lobby.height))
for name, picture in shots.items():
    # Without pictures of games there is nothing to see on that one.
    if name != "games" or len(sys.argv) > 1:
        save(picture, name)
