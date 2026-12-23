# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11.3", "numpy"]
# ///
"""Makes what the browser gets of rooms/: every picture at half its size, as
AVIF, in web/assets. Run it with `bun run rooms` in web/ once scripts/rooms.sh
or scripts/materials.py have changed anything. The result is checked in."""

import hashlib
import io
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ROOMS = ROOT / "rooms"
OUT = ROOT / "web" / "assets"
# Pixels across. What is smaller stays as it is.
LIGHT, WAY, MATERIAL, RIPPLES = 1024, 512, 512, 1024

# The encoder leaves red and blue a little darker than they were and green brighter. It
# is told of that so many times, and what is best is kept.
TRIES = 4


def halved(pixels: np.ndarray) -> np.ndarray:
    """As Square::halved in src/environment/interior.rs."""
    h, w, c = pixels.shape
    return pixels.reshape(h // 2, 2, w // 2, 2, c).mean(axis=(1, 3))


def shrink(source: Path, out: Path, most: int, quality: int) -> int:
    pixels = np.asarray(Image.open(source).convert("RGB")).astype(float)
    while pixels.shape[0] > most:
        pixels = halved(pixels)
    out.parent.mkdir(parents=True, exist_ok=True)
    more, least = np.zeros(3), np.inf
    for _ in range(TRIES):
        file = io.BytesIO()
        Image.fromarray(np.clip(np.floor(pixels + 0.5 + more), 0, 255).astype(np.uint8)).save(
            file, "AVIF", quality=quality, subsampling="4:4:4", range="full", speed=4, max_threads=3
        )
        off = (np.asarray(Image.open(file).convert("RGB")) - pixels).mean(axis=(0, 1))
        if abs(off).sum() < least:
            least = abs(off).sum()
            out.write_bytes(file.getvalue())
        more -= off
    return out.stat().st_size


def main() -> None:
    record = OUT / "rooms" / "sources.json"
    before = json.loads(record.read_text()) if record.exists() else {}
    now, work = {}, []
    for source in sorted([*ROOMS.glob("*.jpg"), *ROOMS.glob("*/*.jpg")]):
        key = source.relative_to(ROOMS).as_posix()
        now[key] = hashlib.sha256(source.read_bytes()).hexdigest()
        folder, name = source.parent.relative_to(ROOMS).name, source.stem
        most, quality = {
            "materials": (MATERIAL, 80),
            "light": (LIGHT, 82),
            "way": (WAY, 91),
            "around": (WAY, 92),
            "print": (MATERIAL, 90),
            "ripples": (RIPPLES, 95),
        }[folder if folder == "materials" else name.split("-")[0]]
        out = OUT / ("materials" if folder == "materials" else f"rooms/{folder}") / f"{name}.avif"
        if before.get(key) == now[key] and out.exists():
            continue
        work.append((out, source, most, quality))
    with ThreadPoolExecutor(4) as several:
        sizes = several.map(lambda v: shrink(v[1], v[0], *v[2:]), work)
        for (out, *_), size in zip(work, sizes):
            print(f"{out.relative_to(OUT)} {size // 1024} KB")
    record.write_text(json.dumps(now, indent=2) + "\n")


if __name__ == "__main__":
    main()
