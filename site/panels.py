#!/usr/bin/env python3
"""Writes the panels in img/ as Veron draws them, transparent around the glass.

    ./panels.py [a `games` event of services/steam.py, as JSON]

Needs Pillow, and what building Veron and its Vulkan tests needs.
"""
import os
import pathlib
import re
import subprocess
import sys
import tempfile

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent

with tempfile.TemporaryDirectory() as tmp:
    env = {**os.environ, "VERON_ART_DIR": tmp}
    if len(sys.argv) > 1:
        env["VERON_GAMES"] = str(pathlib.Path(sys.argv[1]).resolve())
    subprocess.run(["cargo", "test", "--release", "website_art", "--", "--ignored"],
                   cwd=HERE.parent, env=env, check=True)
    for file in sorted(pathlib.Path(tmp).glob("*.rgba")):
        name, w, h = re.fullmatch(r"(.+)-(\d+)x(\d+)", file.stem).groups()
        # The engine's pixels are premultiplied, and a PNG's are not.
        picture = Image.frombytes("RGBa", (int(w), int(h)), file.read_bytes()).convert("RGBA")
        if name in ("theater", "lobby"):
            # The two stand on one surface, of which the last part is the
            # lobby: folded away in the one picture, and alone in the other.
            alpha = picture.getchannel("A")
            box = alpha.getbbox()
            gap = max(x for x in range(box[2]) if not alpha.crop((x, 0, x + 1, box[3])).getbbox())
            picture = picture.crop((gap, 0, *picture.size) if name == "lobby"
                                   else (0, 0, gap, picture.height))
            picture = picture.crop(picture.getbbox())
        target = HERE / "img" / f"{name}.png"
        picture.save(target, optimize=True)
        print(target.name, picture.size, f"{target.stat().st_size // 1000} kB")
