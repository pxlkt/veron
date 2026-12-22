#!/usr/bin/env python3
"""Writes ../img/windows.webp from scene.html. Needs Pillow and a Chromium:

    BROWSER=google-chrome-stable ./render.py
"""
import functools
import http.server
import os
import pathlib
import subprocess
import tempfile
import threading

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent
SIZE, SCALE = (2200, 800), 1.75


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def shot(port, tmp, name, mask):
    out = pathlib.Path(tmp, name + ".png")
    subprocess.run(
        [
            os.environ.get("BROWSER", "chromium"),
            "--headless=new",
            "--hide-scrollbars",
            "--enable-unsafe-swiftshader",
            f"--user-data-dir={tmp}/{name}",
            f"--window-size={SIZE[0]},{SIZE[1]}",
            f"--force-device-scale-factor={SCALE}",
            "--default-background-color=00000000",
            "--timeout=5000",
            f"--screenshot={out}",
            f"http://127.0.0.1:{port}/hero/scene.html{'#mask' if mask else ''}",
        ],
        check=True,
        timeout=45,
        stderr=subprocess.DEVNULL,
    )
    return Image.open(out).convert("RGBA")


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
    handler = functools.partial(Quiet, directory=HERE.parent)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    picture = shot(server.server_port, tmp, "picture", False)
    coverage = shot(server.server_port, tmp, "mask", True).getchannel("A")

picture.putalpha(coverage)
# Trimmed evenly at the sides, so the middle window stays in the middle.
left, top, right, bottom = coverage.getbbox()
side = min(left, picture.width - right)
picture = picture.crop((side, top, picture.width - side, bottom))
target = HERE.parent / "img" / "windows.webp"
picture.save(target, quality=90, method=6)
print(target, picture.size, f"{target.stat().st_size // 1000} kB")
