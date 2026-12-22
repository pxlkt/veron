# /// script
# requires-python = ">=3.11"
# dependencies = ["pillow>=11.3", "numpy"]
# ///
"""Makes what the browser gets of rooms/: every picture at half its size, as
AVIF, in web/assets. Run it with `bun run rooms` in web/ once scripts/rooms.sh
or scripts/materials.py have changed anything. The result is checked in."""

import hashlib
import json
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ROOMS = ROOT / "rooms"
OUT = ROOT / "web" / "assets"
# Pixels across. What is smaller stays as it is.
LIGHT, WAY, MATERIAL = 1024, 512, 512


def halved(pixels: np.ndarray) -> np.ndarray:
    """As Square::halved in src/environment/interior.rs."""
    h, w, c = pixels.shape
    parts = pixels.reshape(h // 2, 2, w // 2, 2, c).astype(np.uint32)
    return ((parts.sum(axis=(1, 3)) + 2) // 4).astype(np.uint8)


def shrink(source: Path, out: Path, most: int, quality: int) -> int:
    pixels = np.asarray(Image.open(source).convert("RGB"))
    while pixels.shape[0] > most:
        pixels = halved(pixels)
    out.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(pixels).save(
        out, quality=quality, subsampling="4:4:4", range="full", speed=4, max_threads=3
    )
    return out.stat().st_size


def main() -> None:
    record = OUT / "rooms" / "sources.json"
    before = json.loads(record.read_text()) if record.exists() else {}
    now = {}
    for source in sorted(ROOMS.glob("*/*.jpg")):
        key = source.relative_to(ROOMS).as_posix()
        now[key] = hashlib.sha256(source.read_bytes()).hexdigest()
        folder, name = source.parent.name, source.stem
        most, quality = {
            "materials": (MATERIAL, 80),
            "light": (LIGHT, 82),
            "way": (WAY, 87),
            "around": (WAY, 75),
        }[folder if folder == "materials" else name.split("-")[0]]
        out = OUT / ("materials" if folder == "materials" else f"rooms/{folder}") / f"{name}.avif"
        if before.get(key) == now[key] and out.exists():
            continue
        print(f"{out.relative_to(OUT)} {shrink(source, out, most, quality) // 1024} KB")
    record.write_text(json.dumps(now, indent=2) + "\n")


if __name__ == "__main__":
    main()
