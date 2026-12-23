#!/usr/bin/env -S uv run --no-project
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "pillow", "scipy"]
# ///
"""How a pool's surface moves and what light does below it, for any water that
src/ripples.glsl draws.

Makes rooms/ripples.jpg: FRAMES pictures of a patch of water SIDE meters wide, in
rows of 8 from the top, after each other in time. The patch goes on seamlessly beyond its
edges, and the last picture goes on in the first. Red and green are the slope of
the surface along x and z, and blue is how much light reaches the floor DEEP below
it, as a multiple of what would without ripples. That is worked out by bending
rays of light at the surface, so the lines cross and fold as real ones do.

Run it after a change here. Its picture is checked in, and `bun run rooms` in web/ makes
the browser's smaller one.
"""
import multiprocessing
import pathlib

import numpy as np
from PIL import Image
from scipy import ndimage

OUT = pathlib.Path(__file__).resolve().parent.parent / "rooms/ripples.jpg"
# As in src/ripples.glsl.
SIDE, FRAMES, PERIOD = 2.4, 64, 4.0
STEEPEST, BRIGHTEST = 0.4, 6.0
SIZE, DEEP = 256, 0.9
# What is worked out is finer than what is kept, and each patch of it sends down
# so many rays to a side.
FINE, RAYS = 512, 1536
# Waves are this long, in meters, and give the surface this slope on average.
LONGEST, SHORTEST, SLOPE = 1.3, 0.17, 0.088
# How much lower shorter ones are, and how much slower all are than outside.
FALL, SLOWED = 2.9, 0.62
rng = np.random.default_rng(5)


def waves():
    """The shape of the water by its waves: how high and how fast each is."""
    n = np.fft.fftfreq(FINE, 1 / FINE)
    kx, kz = (np.array(a) * 2 * np.pi / SIDE for a in np.meshgrid(n, n))
    k = np.maximum(np.hypot(kx, kz), 1e-6)
    much = np.where((2 * np.pi / k < LONGEST) & (2 * np.pi / k > SHORTEST), k**-FALL, 0)
    # What the wind does on its own, and what comes back from the walls.
    much *= 0.55 + 0.45 * np.cos(np.arctan2(kz, kx) - 0.7) ** 2
    much = much * (rng.standard_normal(k.shape) + 1j * rng.standard_normal(k.shape))
    # As fast as gravity and its skin have them, a little slowed, and a whole number
    # of times round.
    turns = np.round(np.sqrt(9.81 * k + 7.3e-5 * k**3) * SLOWED * PERIOD / (2 * np.pi))
    slope = [np.fft.ifft2(1j * a * much).real for a in (kx, kz)]
    return much * SLOPE / np.sqrt(np.mean(np.square(slope))), turns, kx, kz


def picture(frame):
    much, turns, kx, kz = WAVES
    now = much * np.exp(-2j * np.pi * turns * frame / FRAMES)
    slope = [np.fft.ifft2(1j * a * now).real for a in (kx, kz)]
    # Snell's law, for light from straight above.
    lean = 1 - 1 / 1.33
    q = (np.arange(RAYS) + 0.5) / RAYS * FINE - 0.5
    z, x = np.meshgrid(q, q, indexing="ij")
    sx, sz = (ndimage.map_coordinates(s, (z, x), order=1, mode="grid-wrap") for s in slope)
    x, z = (a - s * lean * DEEP / SIDE * FINE for a, s in ((x, sx), (z, sz)))
    i, j = np.floor(x).astype(int), np.floor(z).astype(int)
    u, v = x - i, z - j
    light = np.zeros(FINE * FINE)
    for di, dj, w in ((0, 0, (1 - u) * (1 - v)), (1, 0, u * (1 - v)), (0, 1, (1 - u) * v), (1, 1, u * v)):
        light += np.bincount((((j + dj) % FINE) * FINE + (i + di) % FINE).ravel(), w.ravel(), FINE * FINE)
    light = light.reshape(FINE, FINE) * (FINE / RAYS) ** 2
    # The sun is not a point.
    light = ndimage.gaussian_filter(light, 1.5, mode="wrap")
    x, z, light = (a.reshape(SIZE, 2, SIZE, 2).mean((1, 3)) for a in (*slope, light))
    if frame == 0:
        print(f"slopes to {np.abs(x).max():.2f}, light to {light.max():.1f}, {light.std():.2f} on average")
    pixels = [x / STEEPEST / 2 + 0.5, z / STEEPEST / 2 + 0.5, np.sqrt(light / BRIGHTEST)]
    return (np.clip(np.dstack(pixels), 0, 1) * 255 + 0.5).astype(np.uint8)


WAVES = waves()


def main():
    with multiprocessing.get_context("fork").Pool(6) as pool:
        all_ = pool.map(picture, range(FRAMES))
    out = np.vstack([np.hstack(all_[i : i + 8]) for i in range(0, FRAMES, 8)])
    # Every picture has whole blocks of the file to itself.
    Image.fromarray(out).save(OUT, quality=90, subsampling=0, optimize=True)
    print(OUT.name, OUT.stat().st_size // 1024, "KB")


if __name__ == "__main__":
    main()
