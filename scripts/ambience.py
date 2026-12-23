#!/usr/bin/env -S uv run -q
# /// script
# dependencies = ["numpy", "scipy"]
# ///
"""Makes assets/ambience/*.ogg: what a room is heard to do by itself.

scripts/ambience.py <folder for the recordings>

All the recordings are from freesound.org and in the public domain (CC0). They
are fetched once. Each file goes round without a seam: its last second is its
first again, so a player may turn anywhere within that (src/ambience.rs
and web/src/app/ambience.ts do). It is as loud as it should be heard.

A wave of worlds/wave-pool.json gets to the shore every 4 seconds, and the highest
every 48. That is how long all of these are, and they begin with the highest, so
what is heard is what is seen.

splash.ogg is what a pool is heard to do when someone splashes in it: eight of
them, each TAKE seconds with its echo, from a hand's to a whole body's. steps.ogg is
five steps, a second each, on every kind of floor there is (`Tread` in
src/environment/world/walk.rs) and in shallow water.
"""
import subprocess
import sys
import urllib.request
from pathlib import Path

import numpy as np
from scipy.signal import butter, fftconvolve, resample_poly, sosfiltfilt

RATE = 48000
LONG, OVER = 48, 1
EVERY = 4
RECORDINGS = {
    "hall": ("832/832010_17814297", "Empty swimming pool. Ambient. Water, by ReflektWave"),
    "tank": ("817/817173_2524442", "Water Laps in Tank, by craigsmith"),
    "fridge": ("877/877268_1501590", "Refrigerator Hum, by adamdavidsmith"),
    "kitchen": ("338/338115_1480854", "Residential kitchen roomtone, by SpliceSound"),
    "vent": ("652/652477_537412", "Room tone air conditioning equipment 4, by mbezzola"),
    "slaps": ("637/637974_612689", "water splashes big hand slaps spray and wave, by kyles"),
    "drops": ("390/390391_6673115", "Small_Splashes, by N-RAZM"),
    "dive": ("434/434978_1661766", "Water Splash, by felix.blume"),
    "lake": ("614/614299_6501596", "Gentle waves on a lake, by TheFlyFishingFilmmaker"),
    "pines": ("715/715696_97550", "130914 Wind in pine trees, by TRP"),
    "stove": ("525/525253_11431915", "Wood Fire, Inside Stove, by D.jones"),
    "wood": ("635/635054_5756735", "Barefoot Walking Footsteps on Wood, by sillygrizzlies"),
    "boards": ("399/399309_3002735", "Footsteps - Wood Deck, Sneakers, by PMarcy"),
    "carpet": ("761/761118_14361002", "Footsteps on carpet, by izzylikesnoise"),
    "tile": ("338/338106_1480854", "Footsteps, barefoot on wet tile, by SpliceSound"),
    "wade": ("627/627004_13855267", "Walking through water, by rosenberg3"),
}
TAKE = 3
to = Path(__file__).parent.parent / "assets/ambience"
seed = np.random.default_rng(48)


def recording(folder, name):
    path = folder / f"{name}.ogg"
    if not path.exists():
        at = f"https://cdn.freesound.org/previews/{RECORDINGS[name][0]}-hq.ogg"
        ask = urllib.request.Request(at, headers={"User-Agent": "Mozilla/5.0"})
        path.write_bytes(urllib.request.urlopen(ask, timeout=60).read())
    pcm = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", path, "-f", "f32le", "-ac", "2", "-ar", str(RATE), "-"],
        check=True, stdout=subprocess.PIPE).stdout
    return np.frombuffer(pcm, "<f4").reshape(-1, 2).astype(float)


def band(x, low=None, high=None, order=2):
    # What goes round has no ends for a filter to be off at.
    over = RATE if len(x) == LONG * RATE else 0
    if over:
        x = np.concatenate([x[-over:], x, x[:over]])
    if low:
        x = sosfiltfilt(butter(order, low, "highpass", fs=RATE, output="sos"), x, axis=0)
    if high:
        x = sosfiltfilt(butter(order, high, "lowpass", fs=RATE, output="sos"), x, axis=0)
    return x[over:len(x) - over]


def db(v):
    return 10 ** (v / 20)


def level(x, to):
    """As loud as this, from -1 to 1 being 0 dB."""
    return x * db(to) / np.sqrt((x ** 2).mean())


def loop(x, mix=3.):
    """LONG seconds that go round, of a recording of something that goes on."""
    n, m = LONG * RATE, int(mix * RATE)
    # One that is shorter is laid over its own beginning until it is enough.
    fade = np.sin(np.linspace(0, np.pi / 2, m))[:, None]
    out = x
    while len(out) < n + m:
        out = np.concatenate([out[:-m], out[-m:] * fade[::-1] + x[:m] * fade, x[m:]])
    head = out[:m] * fade + out[n:n + m] * fade[::-1]
    return np.concatenate([head, out[m:n]])


def round_and_round(parts):
    """Puts each of `(when, samples)` in LONG seconds, past the end at the start."""
    n = LONG * RATE
    out = np.zeros((n, 2))
    for when, x in parts:
        i = (int(when * RATE) + np.arange(len(x))) % n
        np.add.at(out, i, x)
    return out


def ring(x, times, wet):
    """In a hall that takes so long to be still, for low, middle and high tones."""
    t = np.arange(int(max(times) * RATE)) / RATE
    noise = seed.normal(size=(len(t), 2))
    low, mid = band(noise, high=450), band(noise, high=3200)
    bands = [low * 3, mid - low, (noise - mid) * .6]
    answer = sum(b * np.exp(-6.91 * t / s)[:, None] for b, s in zip(bands, times))
    answer *= np.minimum(t / .03, 1)[:, None] ** 2
    answer /= np.sqrt((answer ** 2).sum() / 2)
    n = LONG * RATE
    out = np.stack([fftconvolve(x[:, c], answer[:, c]) for c in (0, 1)], 1)
    if len(x) < n:
        out = out[:len(x)]
        return x + wet * out
    around = np.zeros((n, 2))
    for i in range(0, len(out), n):
        around[:len(out[i:i + n])] += out[i:i + n]
    return x + wet * around


def washes(tank):
    """Each wave as it breaks and runs up the slope."""
    # Where one laps in the recording, in seconds, and nowhere else is it loud.
    laps = [(6., 5.2), (12.8, 5.2), (19.4, 5.2), (26.2, 5.2)]
    parts = []
    for k in range(LONG // EVERY):
        when = k * EVERY
        high = .55 + .45 * np.cos(2 * np.pi * when / LONG)
        # From several places along the shore at once, none quite like another.
        for side, late in ((-.7, .1), (.05, 0.), (.75, .22)):
            at, long = laps[seed.integers(len(laps))]
            at += seed.uniform(-.2, .2)
            x = tank[int(at * RATE):int((at + long) * RATE), 0]
            slower = int(seed.integers(100, 124))
            x = resample_poly(x, slower, 100)
            t = np.arange(len(x)) / RATE
            # It swells as it comes and hisses out over the tiles.
            crest = seed.uniform(1.2, 1.8)
            gone = seed.uniform(.85, 1.35)
            shape = np.where(t < crest, np.sin(np.clip(t / crest, 0, 1) * np.pi / 2) ** 3,
                             np.exp(-np.maximum(t - crest, 0) / gone))
            shape *= np.clip((t[-1] - t) / .5, 0, 1)
            x = x * shape
            # The higher, the brighter.
            x = band(x, low=130, high=(1600 + 3000 * high) * seed.uniform(.8, 1.3))
            pan = (side + 1) * np.pi / 4
            both = np.stack([x * np.cos(pan), x * np.sin(pan)], 1)
            # No wave ever breaks quite on time.
            sooner = crest - seed.uniform(-.12, .12) - late
            parts.append((when - sooner, both * high ** 1.05 * seed.uniform(.8, 1.15)))
    return round_and_round(parts)


def keep(name, x):
    x = x - x.mean(0)
    x = np.concatenate([x, x[:OVER * RATE]])
    peak = abs(x).max()
    assert peak < .7, f"{name}: {peak}"
    to.mkdir(exist_ok=True)
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ac", "2", "-ar", str(RATE), "-i", "-",
         "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact",
         "-c:a", "libopus", "-b:a", "48k", "-application", "audio", to / f"{name}.ogg"],
        input=x.astype("<f4").tobytes(), check=True)
    loud = 20 * np.log10(np.sqrt((x ** 2).mean()))
    print(f"{name}: {loud:.1f} dB, peak {20 * np.log10(peak):.1f}, "
          f"{(to / f'{name}.ogg').stat().st_size // 1024} KB")


def splashes(folder):
    slaps, drops, dive = (recording(folder, name) for name in ("slaps", "drops", "dive"))
    # Where each begins and how long it is, how fast it is played, and how loud.
    takes = [
        (slaps, .42, 1.1, 1., -31), (slaps, 3.52, 1.2, 1., -31),
        (slaps, 5.62, 1.2, 1., -31), (slaps, 7.95, 1.3, 1., -31),
        (drops, 8.52, 1.2, .9, -28), (drops, 14.95, 1.2, .9, -28),
        (dive, 0., 2.4, 1., -25), (dive, 0., 2.4, .86, -25),
    ]
    out = []
    for x, at, long, fast, loud in takes:
        x = x[int(at * RATE):int((at + long) * RATE)]
        x = resample_poly(x, int(100 / fast), 100)[:TAKE * RATE]
        # Not a moment later than it is seen.
        first = np.argmax(abs(x).max(1) > .1 * abs(x).max())
        x = x[max(first - RATE // 200, 0):]
        x = x * np.clip(np.arange(len(x)) / (RATE // 250), 0, 1)[:, None]
        x = x * np.clip((len(x) - np.arange(len(x))) / (.4 * RATE), 0, 1)[:, None]
        x = band(x, low=70, high=11000)
        whole = np.zeros((TAKE * RATE, 2))
        # Opus spreads what is sudden a little, which the one before has room for.
        late = RATE // 200
        x = x[:len(whole) - late]
        whole[late:late + len(x)] = x
        whole = ring(whole, (3., 2.7, 1.5), .45)
        whole *= np.clip((TAKE - np.arange(len(whole)) / RATE) / .8, 0, 1)[:, None] ** 2
        whole *= db(loud) / np.sqrt((whole[:RATE] ** 2).mean())
        # Its first moment is far louder than the rest.
        out.append(np.tanh(whole / .5) * .5)
    keep("splash", np.concatenate(out))


def steps(folder):
    # Where each begins, how long one is, how loud, and what of a hall is in it.
    floors = {
        "wood": ((2.11, 3.19, 4.06, 5.76, 7.3), .4, -39, 0),
        "boards": ((1.64, 4.07, 7.73, 11.66, 18.99), .45, -38, 0),
        "carpet": ((1.34, 5.33, 5.8, 6.87, 8.04), .4, -42, 0),
        "tile": ((1.69, 2.56, 3.94, 4.39, 8.17), .4, -40, .35),
        "wade": ((.65, 2.36, 3.97, 4.97, 5.95), .8, -36, .3),
    }
    out = []
    for name, (times, long, loud, wet) in floors.items():
        x = band(recording(folder, name), low=90, high=9000)
        for at in times:
            one = x[int((at - .06) * RATE):int((at - .06 + long) * RATE)]
            one = one * np.clip(np.arange(len(one)) / (.02 * RATE), 0, 1)[:, None]
            one = one * np.clip((len(one) - np.arange(len(one))) / (.15 * RATE), 0, 1)[:, None]
            whole = np.zeros((RATE, 2))
            late = RATE // 200
            whole[late:late + len(one)] = one
            if wet:
                whole = ring(whole, (2.6, 2.2, 1.2), wet)
            whole *= np.clip((1 - np.arange(RATE) / RATE) / .4, 0, 1)[:, None] ** 2
            whole *= db(loud) / np.sqrt((whole[:RATE // 2] ** 2).mean())
            out.append(np.tanh(whole / .4) * .4)
    keep("steps", np.concatenate(out))


def lakeside(folder):
    """Stillwater: small waves, wind in the pines, and the fires. The cabin has a stove."""
    # Later there is an engine far off.
    laps = level(band(loop(recording(folder, "lake")[4 * RATE:62 * RATE]), low=140, high=7000), -46)
    laps = np.tanh(laps / .07) * .07
    wind = level(band(loop(recording(folder, "pines")[62 * RATE:122 * RATE]), low=90, high=5000), -52)
    fire = band(loop(recording(folder, "stove")[14 * RATE:75 * RATE]), low=200, high=9000)
    fire = np.tanh(level(fire, -46) / .15) * .15
    keep("lake", laps + wind + fire * db(-13))
    keep("cabin", fire + level(band(laps + wind, high=600), -57))


def main():
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    tank, hall, fridge, kitchen, vent = (
        recording(folder, name) for name in ("tank", "hall", "fridge", "kitchen", "vent"))
    # The pumps and the air, and water that is never quite still.
    still = level(band(loop(hall), low=45, high=9000), -44)
    waves = ring(level(washes(tank), -44.5), (3., 2.7, 1.5), .75)
    pool = still + waves
    keep("pool", pool)
    # Through the door, only what is low of it gets in.
    beyond = level(band(pool, low=80, high=800), -55.5)
    cold = level(band(loop(fridge), low=60, high=5000), -48)
    keep("diner", cold + level(band(loop(kitchen), low=60), -52) + beyond)
    keep("shop", level(band(loop(vent), low=70, high=1600), -50)
         + level(band(np.roll(cold, 9 * RATE, 0), low=90), -54) + .6 * beyond)
    splashes(folder)
    steps(folder)
    lakeside(folder)


main()
