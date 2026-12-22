#!/usr/bin/env -S uv run --no-project
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "pillow", "scipy"]
# ///
"""What the rooms are made of, as src/room.frag looks it up.

Makes rooms/materials: for each material a picture of its color and one of its
relief. Colors are divided by their mean, so that the room's own palette
decides what a cloth is dyed, and kept as sqrt(value / 8). The relief has the
slope of the surface along u and v in red and green, and how rough it is in
blue.

Photographs come from Poly Haven (CC0). The rest is drawn here. Run it after a
change; its pictures are checked in, so nothing else needs it:

    scripts/materials.py [cache directory]
"""
import io
import json
import pathlib
import sys
import tempfile
import urllib.request

import numpy as np
from PIL import Image
from scipy import ndimage

OUT = pathlib.Path(__file__).resolve().parent.parent / "rooms/materials"
# In the order of Layer in src/environment/world/finish.rs: how large the
# picture is kept, and Poly Haven's name for it.
PHOTOS = {
    "velvet": ("velour_velvet", 512),
    "leather": ("leather_red_02", 512),
    "walnut": ("smoked_walnut_veneer", 1024),
    "parquet": ("herringbone_parquet", 1024),
    "deck": ("japanese_cedar_planks", 1024),
    "plaster": ("painted_plaster_wall", 512),
    "linen": ("rough_linen", 512),
    "teddy": ("curly_teddy_natural", 512),
    "wool": ("poly_wool_herringbone", 512),
    "concrete": ("brushed_concrete", 1024),
}
rng = np.random.default_rng(7)


def fetch(cache, name):
    """The color, relief and roughness of a photograph, as floats."""

    def get(url):
        ask = urllib.request.Request(url, headers={"User-Agent": "texture-fetch/1.0"})
        with urllib.request.urlopen(ask, timeout=60) as answer:
            return answer.read()

    maps = []
    files = None
    for kind, names in [
        ("col", ["diffuse", "diff", "col_1", "coll1"]),
        ("nor", ["nor_gl"]),
        ("rough", ["rough"]),
    ]:
        kept = cache / f"{name}_{kind}.jpg"
        if not kept.exists():
            files = files or json.loads(get(f"https://api.polyhaven.com/files/{name}"))
            found = {k.lower(): v for k, v in files.items()}
            url = next(found[n] for n in names if n in found)["1k"]["jpg"]["url"]
            kept.write_bytes(get(url))
        mode = "L" if kind == "rough" else "RGB"
        maps.append(np.asarray(Image.open(kept).convert(mode), np.float32) / 255)
    color, relief, rough = maps
    slope = relief[..., :2] * 2 - 1
    # Green points up the picture there, and v runs down it here.
    slope[..., 1] *= -1
    return color**2.2, slope, rough


def resized(a, size):
    planes = a[..., None] if a.ndim == 2 else a
    box = [
        np.asarray(Image.fromarray(planes[..., i]).resize((size, size), Image.LANCZOS))
        for i in range(planes.shape[2])
    ]
    out = np.stack(box, -1)
    return out[..., 0] if a.ndim == 2 else out


def keep(name, color, slope, rough, hues=1.0):
    """Write a material down. `color` is light, of any mean, and `hues` how much
    of the difference between its hues stays."""
    if color.ndim == 2:
        color = np.repeat(color[..., None], 3, 2)
    color = color / color.mean((0, 1))
    gray = color.mean(2, keepdims=True)
    color = gray + (color - gray) * hues
    color = np.sqrt(np.clip(color / 8, 0, 1))
    relief = np.dstack([slope * 0.5 + 0.5, rough])
    for suffix, picture in [("", color), ("-relief", relief)]:
        picture = Image.fromarray((np.clip(picture, 0, 1) * 255 + 0.5).astype(np.uint8))
        path = OUT / f"{name}{suffix}.jpg"
        picture.save(path, quality=84, subsampling=0, optimize=True)
        print(path.name, picture.size, path.stat().st_size // 1024, "KB")


def slopes(height, strength):
    """The slope of a height map that repeats."""
    x = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * strength
    y = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * strength
    long = np.sqrt(x * x + y * y + 1)
    return np.dstack([-x / long, -y / long])


def noise(size, scale, stretch=(1, 1), octaves=1):
    """Smooth noise that repeats, between about -1 and 1."""
    out = np.zeros((size, size), np.float32)
    for k in range(octaves):
        white = rng.standard_normal((size, size)).astype(np.float32)
        sigma = [scale * s / 2**k for s in stretch]
        soft = ndimage.gaussian_filter(white, sigma, mode="wrap")
        out += soft / soft.std() / 2**k
    return out / 2.5


def boards(color, slope, rough):
    """Twice as many boards of a picture of vertical ones, in another order
    and from other places along them, so that the eye finds no repeat."""
    size = color.shape[0]
    dark = ndimage.gaussian_filter1d(color.mean((0, 2)), 1.5, mode="wrap")
    # The gaps are the darkest lines at about a board from each other.
    rows = [x for x in range(size) if dark[x] == dark[max(0, x - 28) : x + 29].min()]
    wide = [(a, b) for a, b in zip(rows, rows[1:]) if b - a > 30]
    pieces = []
    total = 0
    while total < size * 2:
        for k in rng.permutation(len(wide)):
            a, b = wide[k]
            shift, flip = int(rng.integers(size)), rng.random() < 0.5
            piece = []
            for m, plane in enumerate([color, slope, rough[..., None]]):
                p = np.concatenate([np.roll(plane[:, a:b], shift, 0)] * 2)
                if flip:
                    p = p[::-1].copy()
                    if m == 1:
                        p[..., 1] *= -1
                piece.append(p)
            pieces.append(piece)
            total += b - a
            if total >= size * 2:
                break
    joined = [np.concatenate([p[m] for p in pieces], 1) for m in range(3)]
    # The last few pixels are squeezed in, so that whole boards repeat.
    square = [resized(p, size) for p in joined]
    print("boards a tile:", len(pieces))
    return square[0], square[1], square[2] if square[2].ndim == 2 else square[2][..., 0]


def photographs(cache):
    for name, (source, size) in PHOTOS.items():
        color, slope, rough = fetch(cache, source)
        if name == "deck":
            # Oiled of late: less worn than those of the photograph.
            color, slope, rough = boards(color**0.6, slope, rough)
        if name == "linen":
            # A coarse weave, that shows from where one sits.
            color, slope = color**1.7, slope * 1.7
        color, slope, rough = (resized(a, size) for a in (color, slope, rough))
        if name in ("velvet", "leather", "linen", "teddy", "wool", "plaster", "concrete"):
            color = color.mean(2)
        # What is uneven over the whole tile would show as a grid of tiles.
        broad = ndimage.gaussian_filter(
            color, [size / 7] * 2 + [0] * (color.ndim - 2), mode="wrap"
        )
        color = color / (broad / broad.mean((0, 1))) ** 0.8
        keep(name, color, slope, rough, 0.15 if name == "deck" else 1.0)


def quilt(size=512):
    """One diamond of a quilt and the corners of its neighbors: padded, sewn
    down along the edges and buttoned where they cross."""
    v, u = np.mgrid[0:size, 0:size] / size
    a, b = (u + v) % 1, (u - v) % 1
    da, db = np.minimum(a, 1 - a), np.minimum(b, 1 - b)
    seam = np.minimum(da, db)
    # The crossings, half a tile apart.
    button = np.hypot(da, db)
    puff = 1 - np.exp(-seam * 9)
    puff *= 1 - 0.55 * np.exp(-((button / 0.09) ** 2))
    creases = noise(size, 5, (1, 1), 2) * 0.016 * np.exp(-seam * 14)
    height = puff * 0.115 + creases
    head = button < 0.035
    height = np.where(head, 0.03 + 0.4 * np.sqrt(np.maximum(0, 0.035**2 - button**2)), height)
    stitch = (seam < 0.006) & (((a - b) * 34 % 1) < 0.62)
    nap = 1 + 0.05 * noise(size, 1.2)
    color = nap * (1 - 0.5 * np.exp(-seam * 38))
    color = np.where(stitch, 1.25, color)
    keep("quilt", color, slopes(height, size / 2 * 0.62), 0.86 - 0.25 * head)


def carpet(size=1024):
    """Overlapping fans with a line of gold, woven in tufts."""
    base = np.array([0.030, 0.0085, 0.013])
    wine = np.array([0.105, 0.014, 0.021])
    gold = np.array([0.33, 0.165, 0.045])
    n = 4
    v, u = np.mgrid[0:size, 0:size] / size * n
    color = np.zeros((size, size, 3)) + base
    # Each row of fans lies over the one behind it.
    for row in range(-1, 2 * n + 3):
        shift = 0.5 * (row % 2)
        x = (u + shift) % 1 - 0.5
        y = v - row * 0.5
        r = np.hypot(x, y)
        inside = (r < 0.5) & (y < 0.02)
        angle = np.arctan2(x, -y)
        ring = r / 0.5
        rays = np.abs((angle / np.pi * 9) % 1 - 0.5)
        fan = np.zeros_like(color) + base
        fan[(ring > 0.36) & (ring < 0.80) & (rays > 0.17)] = wine
        for at, width in [(0.955, 0.022), (0.86, 0.010), (0.33, 0.012), (0.17, 0.05)]:
            fan[np.abs(ring - at) < width] = gold * (1 if width != 0.010 else 0.65)
        color = np.where(inside[..., None], fan, color)
    tufts = 170
    tv, tu = np.mgrid[0:size, 0:size] / size * tufts
    tuft = (np.cos(tu * 2 * np.pi) * 0.5 + 0.5) * (np.cos(tv * 2 * np.pi) * 0.5 + 0.5)
    pile = 0.62 + 0.55 * tuft + 0.10 * noise(size, 2)
    color = ndimage.gaussian_filter(color, (0.9, 0.9, 0), mode="wrap") * pile[..., None]
    print("The carpet is dyed", color.mean((0, 1)))
    height = tuft * 0.6 + noise(size, 3) * 0.3
    keep("carpet", color, slopes(height, 1.4), np.full((size, size), 0.95))


def marble(size=1024):
    """A white slab with gray clouds, a few long veins and gold in them."""
    warp = [noise(size, 90, octaves=5) for _ in range(2)]
    v, u = np.mgrid[0:size, 0:size] / size
    cloud = noise(size, 70, (0.7, 1.4), 5)
    color = 0.84 + 0.055 * cloud
    color = np.dstack([color, color * 0.992, color * 0.972])
    rough = np.full((size, size), 0.16)

    def vein(turns, wobble, width, strength):
        # Whole turns in either direction, so that it repeats.
        line = turns[0] * u + turns[1] * v + wobble * warp[0] + wobble * 0.5 * warp[1]
        line = line + rng.random()
        off = np.abs((line + 0.5) % 1 - 0.5)
        much = np.clip(0.35 + 0.75 * noise(size, 60, octaves=3), 0, 1)
        return strength * much * (np.exp(-off / width) * 0.55 + np.exp(-off / (width * 9)) * 0.45)

    gray = np.array([0.42, 0.43, 0.46])
    gold = np.array([0.50, 0.31, 0.13])
    for turns, wobble, width, strength, hue in [
        ((1, 2), 0.16, 0.006, 0.95, gray),
        ((2, -1), 0.24, 0.0035, 0.55, gray),
        ((3, 4), 0.42, 0.003, 0.38, gray),
        ((-1, 2), 0.20, 0.0028, 0.60, gold),
        ((5, 3), 0.7, 0.003, 0.25, gray),
    ]:
        k = vein(turns, wobble, width, strength)[..., None]
        color = color * (1 - k) + hue * k
        rough += 0.05 * k[..., 0]
    keep("marble", color, np.zeros((size, size, 2)), rough)


def metal(size=512):
    """Drawn along u."""
    lines = noise(size, 1, (0.55, 60)) + 0.5 * noise(size, 1, (1.6, 160))
    smudge = noise(size, 40, octaves=3)
    slope = np.dstack([np.zeros((size, size)), 0.045 * lines])
    keep("metal", 1 + 0.03 * lines + 0.03 * smudge, slope, 0.30 + 0.03 * lines + 0.05 * smudge)


def leaf(size=512):
    """Across in u, from the stem to the tip in v."""
    v, u = np.mgrid[0:size, 0:size] / size
    x = np.abs(u - 0.5)
    rib = np.exp(-x / 0.012)
    side = (v * 17 + x * 9) % 1
    vein = np.exp(-np.minimum(side, 1 - side) / 0.05) * np.clip(x * 12, 0, 1)
    fine = noise(size, 1.5, (3, 1))
    patch = noise(size, 34, octaves=3)
    hue = np.dstack([0.040 + 0.016 * patch, 0.105 + 0.022 * patch, 0.022 + 0.004 * patch])
    pale = np.array([0.16, 0.24, 0.075])
    k = (0.75 * rib + 0.17 * vein)[..., None]
    color = np.clip(hue * (1 + 0.06 * fine[..., None]), 0.004, 1) * (1 - k) + pale * k
    color *= 0.75 + 0.5 * v[..., None]
    height = -0.7 * rib - 0.3 * vein + 0.05 * fine + 0.25 * np.cos(side * 2 * np.pi)
    keep("leaf", color, slopes(height, 1.1), np.full((size, size), 0.42) + 0.05 * fine)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    cache = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp())
    photographs(cache)
    quilt()
    carpet()
    marble()
    metal()
    leaf()
