#!/usr/bin/env python3
"""Writes the now bar's pills in img/ as Veron draws them, transparent around the glass.

Needs Pillow, and what building Veron and its Vulkan tests needs.
"""
import os
import pathlib
import re
import subprocess
import tempfile

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent

with tempfile.TemporaryDirectory() as tmp:
    subprocess.run(["cargo", "test", "--release", "website_art", "--", "--ignored"],
                   cwd=HERE.parent, env={**os.environ, "VERON_ART_DIR": tmp}, check=True)
    for file in sorted(pathlib.Path(tmp).glob("*.rgba")):
        name, w, h = re.fullmatch(r"(.+)-(\d+)x(\d+)", file.stem).groups()
        # The engine's pixels are premultiplied, and a picture's are not.
        picture = Image.frombytes("RGBa", (int(w), int(h)), file.read_bytes()).convert("RGBA")
        target = HERE / "img" / f"{name}.webp"
        picture.save(target, quality=90, method=6, exact=False)
        print(target.name, picture.size, f"{target.stat().st_size // 1000} kB")
