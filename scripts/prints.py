#!/usr/bin/env -S uv run --no-project
# /// script
# requires-python = ">=3.11"
# dependencies = ["numpy", "pillow", "scipy"]
# ///
"""What is printed on things in the Wave Pool, and what only it is made of: its
blocks, tiles and deck, the logs and stones of its two lodges, the diner's menu, the labels of all that its gift
shop sells, and signs.

Makes rooms/wave-pool/print-N.jpg, with a relief beside each as those of
rooms/materials have, and rooms/wave-pool/prints.json, which says where on them
each print is. worlds/wave-pool.json asks for them as "@name". Run it after a
change; its pictures are checked in, so nothing else needs it:

    scripts/prints.py [cache directory]

The letters are of fonts from Google Fonts, under the OFL and Apache licenses.
"""
import json
import pathlib
import sys
import tempfile
import urllib.request

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy import ndimage

OUT = pathlib.Path(__file__).resolve().parent.parent / "rooms/wave-pool"
SIZE = 1024
# Drawn so many times as large.
FINE = 3
FONTS = {
    "anton": "ofl/anton/Anton-Regular",
    "bangers": "ofl/bangers/Bangers-Regular",
    "bowlby": "ofl/bowlbyone/BowlbyOne-Regular",
    "titan": "ofl/titanone/TitanOne-Regular",
    "lobster": "ofl/lobster/Lobster-Regular",
    "pacifico": "ofl/pacifico/Pacifico-Regular",
    "righteous": "ofl/righteous/Righteous-Regular",
    "shrikhand": "ofl/shrikhand/Shrikhand-Regular",
    "archivo": "ofl/archivonarrow/ArchivoNarrow%5Bwght%5D",
    "poppins": "ofl/poppins/Poppins-SemiBold",
    "black": "ofl/poppins/Poppins-Black",
    "plain": "ofl/poppins/Poppins-Regular",
    "blackops": "ofl/blackopsone/BlackOpsOne-Regular",
    "racing": "ofl/racingsansone/RacingSansOne-Regular",
    "inter": "ofl/intertight/InterTight%5Bwght%5D",
    "playfair": "ofl/playfairdisplay/PlayfairDisplay%5Bwght%5D",
    "marker": "apache/permanentmarker/PermanentMarker-Regular",
    "chewy": "apache/chewy/Chewy-Regular",
    "yellowtail": "apache/yellowtail/Yellowtail-Regular",
}
HEAVY = {"archivo": 700, "inter": 800, "playfair": 800}
rng = np.random.default_rng(11)
cache = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp())


def font(name, size):
    kept = cache / f"{name}.ttf"
    if not kept.exists():
        url = f"https://raw.githubusercontent.com/google/fonts/main/{FONTS[name]}.ttf"
        ask = urllib.request.Request(url, headers={"User-Agent": "font-fetch/1.0"})
        with urllib.request.urlopen(ask, timeout=60) as answer:
            kept.write_bytes(answer.read())
    made = ImageFont.truetype(kept, max(4, int(size)))
    if name in HEAVY:
        made.set_variation_by_axes([HEAVY[name]])
    return made


class Sheet:
    """One print, whose places are shares of its width and height."""

    def __init__(self, w, h, back):
        self.size = (int(w), int(h))
        self.image = Image.new("RGB", self.size, back)
        self.draw = ImageDraw.Draw(self.image)

    def px(self, *at):
        return [v * self.size[i % 2] for i, v in enumerate(at)]

    def box(self, x0, y0, x1, y1, fill, round=0.0, line=None, wide=0):
        r = round * min(self.size)
        self.draw.rounded_rectangle(
            self.px(x0, y0, x1, y1), r, fill, line, int(wide * min(self.size))
        )

    def dot(self, x, y, r, fill, line=None, wide=0, squash=1.0):
        """`r` is a share of the shorter side."""
        (x, y), r = self.px(x, y), r * min(self.size)
        ends = [x - r, y - r * squash, x + r, y + r * squash]
        self.draw.ellipse(ends, fill, line, int(wide * min(self.size)))

    def shape(self, points, fill):
        self.draw.polygon([tuple(self.px(*p)) for p in points], fill)

    def star(self, x, y, r, fill, points=12, inner=0.72, turn=0.0):
        (x, y), r = self.px(x, y), r * min(self.size)
        out = []
        for k in range(points * 2):
            a = np.pi * k / points + turn
            s = r if k % 2 == 0 else r * inner
            out.append((x + s * np.sin(a), y - s * np.cos(a)))
        self.draw.polygon(out, fill)

    def fade(self, top, low, y0=0.0, y1=1.0, sideways=False):
        """From one color to another."""
        a = np.asarray(self.image).astype(np.float32)
        w, h = self.size
        n = w if sideways else h
        k = np.clip((np.arange(n) / n - y0) / (y1 - y0), 0, 1)[:, None]
        line = np.array(rgb(top)) * (1 - k) + np.array(rgb(low)) * k
        a[:] = line[None] if sideways else line[:, None]
        self.image.paste(Image.fromarray(a.astype(np.uint8)))

    def rays(self, x, y, fill, many=14):
        """A burst of them from there."""
        (x, y), far = self.px(x, y), sum(self.size)
        for k in range(many):
            a, b = (np.pi * 2 * (k + s) / many for s in (0, 0.5))
            ends = [(x + far * np.cos(t), y + far * np.sin(t)) for t in (a, b)]
            self.draw.polygon([(x, y), *ends], fill)

    def text(self, words, name, box, fill, line=None, wide=0.0, turn=0.0, shade=None):
        """As large as fits in a box, about its middle."""
        x0, y0, x1, y1 = self.px(*box)
        w, h = x1 - x0, y1 - y0
        trial = font(name, 200)
        rows = words.split("\n")
        spots = [trial.getbbox(r) for r in rows]
        tall = max(b[3] for b in spots) - min(b[1] for b in spots)
        across = max(b[2] - b[0] for b in spots)
        size = 200 * min(w / across, h / (tall * (1 + 1.12 * (len(rows) - 1))))
        f = font(name, size)
        stroke = int(size * wide)
        pad = int(size)
        layer = Image.new("RGBA", (int(w) + 2 * pad, int(h) + 2 * pad), (0, 0, 0, 0))
        pen = ImageDraw.Draw(layer)
        step = tall * size / 200 * 1.12
        for i, row in enumerate(rows):
            y = layer.height / 2 + (i - (len(rows) - 1) / 2) * step
            top = min(b[1] for b in spots) * size / 200
            at = (layer.width / 2, y - tall * size / 400 - top)
            if shade:
                off = size * 0.055 + stroke
                pen.text((at[0] + off, at[1] + off), row, shade, f, "ma", stroke_width=stroke, stroke_fill=shade)
            pen.text(at, row, fill, f, "ma", stroke_width=stroke, stroke_fill=line)
        if turn:
            layer = layer.rotate(turn, Image.BICUBIC)
        self.image.paste(layer, (int((x0 + x1) / 2 - layer.width / 2), int((y0 + y1) / 2 - layer.height / 2)), layer)

    def bars(self, box, dark="#111", light="#fff"):
        """What a till reads."""
        x0, y0, x1, y1 = box
        self.box(x0, y0, x1, y1, light)
        x, end = x0 + 0.08 * (x1 - x0), x1 - 0.08 * (x1 - x0)
        while x < end:
            w = (x1 - x0) * rng.choice([0.012, 0.024, 0.036])
            self.box(x, y0 + 0.1 * (y1 - y0), min(end, x + w), y1 - 0.12 * (y1 - y0), dark)
            x += w + (x1 - x0) * rng.choice([0.012, 0.024])


def rgb(c):
    c = c.lstrip("#")
    c = c if len(c) == 6 else "".join(2 * k for k in c)
    return tuple(int(c[i : i + 2], 16) for i in (0, 2, 4))


# ---- What the shop sells ----

PRINTS = {}
# Pixels a meter.
DENSE = 900


def printed(name, w, h, back, rough=0.45, creased=False, dense=DENSE):
    """A print that is so many centimeters wide and high."""

    def keep(draw):
        PRINTS[name] = dict(draw=draw, size=(w / 100, h / 100), back=back, rough=rough, creased=creased, dense=dense)
        return draw

    return keep


def wrapped(name, w, h, back, draw, rough=0.35, dense=DENSE):
    """A label that goes round something, with the same on either side of it."""

    @printed(name, w, h, back, rough, dense=dense)
    def both(s):
        half = Sheet(s.size[0] / 2, s.size[1], back)
        draw(half)
        for i in range(2):
            s.image.paste(half.image, (i * s.size[0] // 2, 0))


def bar(name, back, brand, words, ink, face="titan", w=15, h=7.4, pick="#6b3a1c"):
    @printed(name, w, h, back, 0.4, True)
    def draw(s):
        s.box(0, 0, 0.035, 1, "#d8d8d8")
        s.box(0.965, 0, 1, 1, "#d8d8d8")
        # Squares of it, broken off.
        for i in range(2):
            for j in range(2):
                x, y = 0.74 + 0.10 * i, 0.30 + 0.24 * j
                s.box(x, y, x + 0.09, y + 0.21, pick, 0.03)
                s.box(x + 0.015, y + 0.035, x + 0.075, y + 0.165, "#8a5230", 0.02)
        s.text(brand, face, (0.06, 0.14, 0.71, 0.66), ink, "#1b1030", 0.05)
        s.text(words, "poppins", (0.10, 0.72, 0.68, 0.87), ink)


bar("festibells-milk", "#2f8fe0", "Festibells", "MILK CHOCOLATE", "#fff")
bar("festibells-crunch", "#e5432f", "Festibells", "CRUNCH, PROBABLY", "#fff")
bar("festibells-dark", "#2b2140", "Festibells", "ORIGINAL", "#ffd23e")


@printed("festibells-case", 34, 9, "#2f8fe0", 0.5)
def _(s):
    s.rays(0.5, 0.5, "#46a5f2", 22)
    s.text("Festibells", "titan", (0.04, 0.10, 0.62, 0.90), "#fff", "#1b1030", 0.05)
    s.star(0.81, 0.5, 0.46, "#ffd23e")
    s.text("WIN A\nYACHT*", "black", (0.72, 0.26, 0.90, 0.74), "#d0201a", turn=8)


@printed("airbuds", 10.5, 10.5, "#f4f4f4", 0.3)
def _(s):
    s.text("Air Buds", "inter", (0.27, 0.08, 0.73, 0.17), "#1c1c1e")
    for side in (-1, 1):
        x = 0.5 + side * 0.13
        s.box(x - 0.035, 0.44, x + 0.035, 0.76, "#e3e4e7", 0.035, "#c9cbd0", 0.006)
        s.dot(x - side * 0.012, 0.42, 0.095, "#ececef", "#c9cbd0", 0.006)
        s.dot(x + side * 0.052, 0.405, 0.036, "#56585e")
        s.dot(x - side * 0.05, 0.44, 0.014, "#3b3c40")
        s.box(x - 0.035, 0.735, x + 0.035, 0.76, "#b9bbc1")
    s.text("(2nd generation, 1st attempt)", "plain", (0.22, 0.85, 0.78, 0.90), "#77787c")


@printed("airbuds-pro", 10.5, 10.5, "#1c1c1f", 0.3)
def _(s):
    s.text("Air Buds Pro-ish", "inter", (0.15, 0.08, 0.85, 0.17), "#f2f2f2")
    s.box(0.25, 0.36, 0.75, 0.74, "#e9e9ec", 0.16)
    s.box(0.25, 0.485, 0.75, 0.495, "#a9abb0")
    s.dot(0.5, 0.56, 0.016, "#5ad06b")
    s.text("noise: cancelled. mostly.", "plain", (0.20, 0.84, 0.80, 0.90), "#a0a0a4")


def crisps(name, back, low, brand, words, ink, line, face, pick, w=20, h=27, chip="#f0b33a"):
    @printed(name, w, h, back, 0.42, True)
    def draw(s):
        s.fade(back, low, 0.35, 1)
        s.box(0, 0, 1, 0.035, "#d9d9d9")
        s.box(0, 0.965, 1, 1, "#d9d9d9")
        s.rays(0.5, 0.72, pick, 16)
        for x, y, r, t in [(0.30, 0.76, 0.17, 0.3), (0.68, 0.79, 0.19, -0.2), (0.48, 0.70, 0.17, 0.9)]:
            if chip == "tri":
                s.star(x, y, r * 1.3, "#d97b1c", 3, 0.5, t)
                s.star(x, y, r * 1.12, "#f3a53a", 3, 0.5, t)
            else:
                s.dot(x, y, r, "#c98a22", squash=0.74)
                s.dot(x, y - 0.006, r * 0.92, chip, squash=0.74)
        s.text(brand, face, (0.06, 0.13, 0.94, 0.40), ink, line, 0.06, 7, "#00000090")
        s.text(words, "black", (0.12, 0.45, 0.88, 0.525), ink)
        s.text("NET WT. SOME", "plain", (0.33, 0.915, 0.67, 0.943), ink)


crisps("droritos", "#d9251c", "#7c0f0c", "Droritos", "NACHO USUAL CHEESE", "#fff", "#141414", "blackops", "#e8432f", chip="tri")
crisps("droritos-cool", "#1d57b8", "#0c2350", "Droritos", "COOL RANCHER", "#fff", "#141414", "blackops", "#2f72dc", chip="tri")
crisps("lais", "#f7c61f", "#e59b12", "Lai's", "CLASSICAL", "#fff", "#c81e1e", "yellowtail", "#ffd84e", chip="#f7dc7c")
crisps("cheatos", "#f0801d", "#c4500e", "Cheatos", "CRUNCHY-ESQUE", "#ffe23b", "#c21c1c", "chewy", "#ff9a35", chip="#ff8a1e")


def tube(name, back, words):
    def draw(s):
        s.dot(0.5, 0.33, 0.30, "#f3dfc0")
        s.box(0.24, 0.31, 0.76, 0.40, back, 0.05)
        s.text("Prongles", "chewy", (0.06, 0.20, 0.94, 0.46), "#ffe14a", "#a3140f", 0.07)
        s.dot(0.41, 0.145, 0.03, "#222")
        s.dot(0.59, 0.145, 0.03, "#222")
        s.shape([(0.34, 0.185), (0.5, 0.165), (0.66, 0.185), (0.5, 0.205)], "#5a2f16")
        for i in range(4):
            s.dot(0.36 + 0.09 * i, 0.70 - 0.022 * i, 0.15, "#d99a2a", squash=0.6)
            s.dot(0.36 + 0.09 * i, 0.692 - 0.022 * i, 0.14, "#f6cd6a", squash=0.6)
        s.text(words, "black", (0.08, 0.84, 0.92, 0.90), "#fff")

    wrapped(name, 23, 22, back, draw)


tube("prongles", "#cf1f22", "ORIGINAL-ISH")
tube("prongles-onion", "#2c8a3c", "SOUR DREAM & ONION")


def can(name, back, brand, ink, face, words="", line=None, extra=None, turn=0, h=11.4, small="#fff"):
    def draw(s):
        if extra:
            extra(s)
        s.text(brand, face, (0.07, 0.24, 0.93, 0.66), ink, line, 0.05 if line else 0, turn)
        if words:
            s.text(words, "black", (0.16, 0.845, 0.84, 0.925), small)

    wrapped(name, 20.7, h, back, draw, 0.28)


def swoosh(color):
    def draw(s):
        s.shape([(0, 0.70), (0.3, 0.62), (0.65, 0.76), (1, 0.66), (1, 0.75), (0.65, 0.86), (0.3, 0.72), (0, 0.80)], color)

    return draw


def splash(color):
    return lambda s: s.star(0.5, 0.46, 0.55, color, 9, 0.6, 0.2)


can("cora-cola", "#d3141b", "Cora-Cola", "#fff", "lobster", "", None, swoosh("#fff"), 6)
can("cora-cola-zero", "#17171a", "Cora-Cola", "#e2262b", "lobster", "ZERO REASON", None, swoosh("#e2262b"), 6)
can("dr-pepple", "#6d1220", "Dr. Pepple", "#fff", "shrikhand", "NOT A DOCTOR", None, lambda s: s.dot(0.5, 0.45, 0.42, "#8f1c2c", "#e9d2b0", 0.02, 0.7))
can("mountain-dude", "#157a33", "Mountain\nDude", "#fff", "racing", "", "#0b3318", splash("#c9e52b"), 8)
can("sprote", "#0a9a4a", "Sprote", "#fff", "racing", "LEMON & LIMB", "#0a5fae", splash("#f4e329"), 6)
can("fantastic", "#f58a12", "Fanda", "#fff", "bowlby", "ORANGE (COLOR)", "#1f3fa8", splash("#ffb03d"), -6)
can("red-bowl", "#c9ced6", "Red Bowl", "#d3141b", "racing", "GIVES YOU SOUP", None, lambda s: (s.shape([(0, 0), (0.5, 0), (0.5, 0.5), (0, 0.5)], "#1c3f94"), s.shape([(0.5, 0.5), (1, 0.5), (1, 1), (0.5, 1)], "#1c3f94"), s.box(0.04, 0.27, 0.96, 0.63, "#e8ebf0", 0.05)), 0, 13.5)
can("monstar", "#101312", "MONSTAR", "#e9f5e4", "blackops", "TIRED ANYWAY", None, lambda s: [s.shape([(x, 0.02), (x + 0.09, 0.02), (x + 0.05, 0.22)], "#79e01f") for x in (0.24, 0.45, 0.66)], 0, 13.5)


def prome(name, back, low, words):
    def draw(s):
        s.fade(back, low)
        s.text("PROME", "black", (0.10, 0.12, 0.90, 0.44), "#fff")
        s.text("HYDRATION\nDRANK", "poppins", (0.22, 0.52, 0.78, 0.72), "#fff")
        s.text(words, "plain", (0.18, 0.80, 0.82, 0.88), "#fff")

    wrapped(name, 22, 13, back, draw)


prome("prome-blue", "#1566d6", "#5bc0f5", "BLUE FLAVOR")
prome("prome-pink", "#e23a78", "#ffb36b", "PINK FLAVOR")


def sweets(name, back, brand, words, ink, line, face, dots, w=13, h=18):
    @printed(name, w, h, back, 0.42, True)
    def draw(s):
        s.box(0, 0, 1, 0.04, "#dcdcdc")
        s.box(0, 0.96, 1, 1, "#dcdcdc")
        for k in range(26):
            x, y = 0.08 + 0.84 * rng.random(), 0.58 + 0.32 * rng.random()
            c = dots[k % len(dots)]
            s.dot(x, y, 0.075, "#00000055")
            s.dot(x, y - 0.008, 0.07, c)
            s.dot(x - 0.02, y - 0.022, 0.018, "#ffffff")
        s.text(brand, face, (0.06, 0.12, 0.94, 0.40), ink, line, 0.06, 5)
        s.text(words, "black", (0.10, 0.44, 0.90, 0.51), ink)


RAINBOW = ["#d3222a", "#f08a1c", "#f5d327", "#3aa63f", "#7a3aa8"]
sweets("skuttles", "#c4161c", "Skuttles", "TASTE THE ANGLE", "#fff", "#5b0a0d", "titan", RAINBOW)
sweets("nns", "#5a3018", "N&N's", "MELT IN YOUR HANDS", "#fff", "#2a140a", "bowlby", ["#2f6fd0", "#e08a1c", "#3aa63f", "#d3222a", "#f5d327"])
sweets("sour-kits", "#f3d21f", "Sour Botch Kids", "SOUR, THEN SORRY", "#1c8a3a", "#fff", "chewy", ["#e04a3a", "#3fae49", "#f59b2a", "#3f7fe0"])
bar("snackers", "#5a3217", "SNACKERS", "HUNGRY? WHY", "#fff", "racing", 12.5, 5, "#3b1d0d")
bar("kit-kit", "#d3181d", "KitKit", "BREAK IT YOURSELF", "#fff", "racing", 12.5, 5, "#5a2d14")
bar("twux", "#c98a2b", "Twux", "LEFT ONE ONLY", "#fff", "bowlby", 12.5, 5)


@printed("ohrio", 22, 10, "#1b4fae", 0.4, True)
def _(s):
    s.text("OHRIO", "bowlby", (0.05, 0.16, 0.60, 0.62), "#fff", "#0c2558", 0.06)
    s.text("COOKIE'S FAVORITE COOKIE", "poppins", (0.06, 0.72, 0.59, 0.82), "#fff")
    for x, y in [(0.76, 0.42), (0.87, 0.64)]:
        s.dot(x, y, 0.25, "#241812")
        s.dot(x, y, 0.20, None, "#40302a", 0.02)
        s.dot(x, y, 0.09, "#33241d")


# Of no brand at all, in one yellow.
def generic(name, w, h, words, more, rough=0.5, creased=False):
    @printed(name, w, h, "#f6d20a", rough, creased)
    def draw(s):
        s.text(words, "inter", (0.08, 0.10, 0.92, 0.42), "#141414")
        s.text(more, "poppins", (0.10, 0.80, 0.90, 0.88), "#141414")


generic("plain-chips", 20, 27, "potato\nchips", "they are fine", 0.45, True)
generic("plain-cereal", 19, 27, "cereal", "box and bag included")
generic("plain-cookies", 19, 12, "cookies", "number of cookies: yes")
generic("plain-tissues", 22, 11, "tissues", "for face")
generic("plain-snack", 16, 21, "snack", "contains food", 0.45, True)
generic("plain-game", 24, 17, "board\ngame", "2 to 4 people. dice.")
generic("plain-gift", 17, 17, "gift", "they will like it")
wrapped("plain-water", 20, 9, "#f6d20a", lambda s: (s.text("water", "inter", (0.14, 0.20, 0.86, 0.58), "#141414"), s.text("wet", "poppins", (0.36, 0.70, 0.64, 0.86), "#141414")))
wrapped("plain-soup", 23, 10, "#f6d20a", lambda s: (s.text("beans", "inter", (0.14, 0.20, 0.86, 0.58), "#141414"), s.text("from a pool shop", "poppins", (0.16, 0.72, 0.84, 0.84), "#141414")))
wrapped("plain-sunscreen", 18, 13, "#f6d20a", lambda s: (s.text("sun\nscreen", "inter", (0.12, 0.12, 0.88, 0.60), "#141414"), s.text("for indoors", "poppins", (0.16, 0.74, 0.84, 0.84), "#141414")))


def lotion(name, back, brand, words, ink, face, extra):
    def draw(s):
        extra(s)
        s.text(brand, face, (0.06, 0.16, 0.94, 0.52), ink, "#fff", 0.05)
        s.text(words, "black", (0.12, 0.72, 0.88, 0.86), ink)

    wrapped(name, 18, 13, back, draw)


lotion("banana-bort", "#f7cf2b", "Banana\nBort", "SPF 50ish", "#1d3f8c", "chewy", lambda s: s.dot(0.5, 0.36, 0.42, "#fbe27c"))
lotion("coppertune", "#c96a24", "Coppertune", "PLAYS A SONG", "#5c1f0a", "lobster", lambda s: s.dot(0.5, 0.36, 0.42, "#f6b95e"))


@printed("speedy-o", 19, 8.5, "#0c1f4a", 0.4)
def _(s):
    s.text("speedy-o", "racing", (0.06, 0.08, 0.60, 0.40), "#fff")
    s.text("GOGGLES. FAST ONES.", "poppins", (0.06, 0.80, 0.55, 0.91), "#9fc6ff")
    for x in (0.66, 0.86):
        s.dot(x, 0.56, 0.19, "#1b1b1e", "#e23a2e", 0.03, 0.75)
        s.dot(x, 0.56, 0.12, "#46b4e6", squash=0.7)


@printed("durasell", 9, 13, "#1a1a1a", 0.35)
def _(s):
    s.box(0, 0, 1, 0.36, "#c77b3a")
    s.text("DURASELL", "anton", (0.08, 0.08, 0.92, 0.28), "#141414")
    for i in range(4):
        x = 0.13 + 0.20 * i
        s.box(x, 0.46, x + 0.14, 0.86, "#1f1f22", 0.02, "#555", 0.01)
        s.box(x, 0.46, x + 0.14, 0.58, "#c77b3a", 0.02)
        s.box(x + 0.045, 0.43, x + 0.095, 0.465, "#cfcfcf")
    s.text("4 PACK (3 WORK)", "poppins", (0.14, 0.90, 0.86, 0.95), "#ddd")


@printed("cable", 9, 17, "#f5f5f6", 0.35)
def _(s):
    s.text("aPhone Cable", "inter", (0.10, 0.05, 0.90, 0.12), "#1c1c1e")
    for k in range(5):
        s.dot(0.5, 0.48, 0.38 - 0.045 * k, None, "#d3d5da", 0.028)
    s.box(0.42, 0.74, 0.58, 0.84, "#e4e5e8", 0.03, "#bbb", 0.008)
    s.text("LIGHTENING TO USB-CD", "poppins", (0.10, 0.90, 0.90, 0.94), "#66676b")


@printed("speaker", 19, 11, "#e2521b", 0.4)
def _(s):
    s.text("JBLT", "black", (0.05, 0.12, 0.42, 0.44), "#fff")
    s.text("SPEAKER.\nLETTUCE. TOMATO.", "poppins", (0.05, 0.58, 0.42, 0.84), "#fff")
    s.box(0.48, 0.20, 0.95, 0.80, "#26272b", 0.28)
    for x in (0.55, 0.88):
        s.dot(x, 0.5, 0.21, "#3a3b40", "#75777d", 0.03)
        s.dot(x, 0.5, 0.08, "#55575d")


@printed("gobro", 11, 14, "#e9eaec", 0.35)
def _(s):
    s.box(0, 0, 1, 0.24, "#1786d8")
    s.text("GoBro", "black", (0.12, 0.05, 0.88, 0.19), "#fff")
    s.box(0.18, 0.36, 0.82, 0.76, "#2c2d31", 0.06)
    s.dot(0.64, 0.53, 0.14, "#111", "#6d6f75", 0.025)
    s.dot(0.62, 0.52, 0.05, "#3b6ea8")
    s.box(0.25, 0.44, 0.42, 0.55, "#4b5a4d")
    s.text("FILMS THINGS, BRO", "poppins", (0.12, 0.85, 0.88, 0.90), "#333")


@printed("hero-2", 26, 19, "#f3c914", 0.4)
def _(s):
    s.box(0.03, 0.05, 0.30, 0.31, "#d3181d")
    s.text("LEGGO", "bowlby", (0.045, 0.10, 0.285, 0.26), "#fff", "#141414", 0.07)
    s.text("WAVE POOL\n4,212 PIECES\n(ALL BLUE)", "black", (0.04, 0.42, 0.40, 0.80), "#141414")
    for i in range(5):
        for j in range(3 + i % 2):
            x, y = 0.47 + 0.10 * i, 0.80 - 0.15 * j
            c = ["#1f6fd0", "#2f86e8", "#1a5cb0"][(i + j) % 3]
            s.box(x, y, x + 0.095, y + 0.13, c)
            for k in (0.025, 0.07):
                s.box(x + k - 0.012, y - 0.022, x + k + 0.012, y, c)


@printed("nurf", 36, 20, "#f58a12", 0.42)
def _(s):
    s.rays(0.62, 0.55, "#ffa638", 20)
    s.text("NURF", "bowlby", (0.04, 0.08, 0.44, 0.40), "#fff", "#1d3f8c", 0.08, 5)
    s.text("SOFT DARTS.\nHARD FEELINGS.", "black", (0.05, 0.66, 0.38, 0.88), "#1d3f8c")
    s.box(0.44, 0.42, 0.90, 0.58, "#1f5fc4", 0.03)
    s.box(0.88, 0.45, 0.97, 0.54, "#f2f2f2", 0.02)
    s.shape([(0.52, 0.58), (0.61, 0.58), (0.57, 0.84), (0.48, 0.84)], "#1f5fc4")
    s.box(0.66, 0.58, 0.74, 0.70, "#d3181d", 0.02)
    s.box(0.54, 0.35, 0.78, 0.42, "#f2f2f2", 0.02)


def plop(name, back, who, top, face):
    @printed(name, 11.5, 16, back, 0.35)
    def draw(s):
        s.box(0, 0, 1, 0.15, "#1b1b1f")
        s.text("FUNKY PLOP!", "titan", (0.07, 0.03, 0.93, 0.12), "#fff")
        s.box(0.10, 0.20, 0.90, 0.84, "#f4f4f4", 0.03)
        s.box(0.36, 0.56, 0.64, 0.80, top, 0.05)
        s.box(0.22, 0.26, 0.78, 0.60, face, 0.12)
        for x in (0.36, 0.64):
            s.dot(x, 0.45, 0.06, "#111")
        s.text(who, "black", (0.10, 0.88, 0.90, 0.95), "#fff")


plop("plop-guard", "#c9201f", "LIFEGUARD 114", "#d3181d", "#e8b48c")
plop("plop-duck", "#2a7fd0", "DUCK (RARE)", "#f2c21c", "#ffd83e")


@printed("cube", 9, 9, "#17171a", 0.35)
def _(s):
    colors = ["#d3222a", "#f08a1c", "#f5d327", "#3aa63f", "#2f6fd0", "#f4f4f4"]
    for i in range(3):
        for j in range(3):
            x, y = 0.05 + 0.31 * i, 0.05 + 0.31 * j
            s.box(x, y, x + 0.28, y + 0.28, colors[(i * 5 + j * 2 + i * j) % 6], 0.04)
    s.box(0.36, 0.36, 0.64, 0.64, "#f4f4f4", 0.04)
    s.text("Rubric's", "racing", (0.37, 0.44, 0.63, 0.56), "#111")


@printed("una", 9, 14, "#d3181d", 0.4)
def _(s):
    s.dot(0.5, 0.42, 0.44, "#141414", squash=0.72)
    s.text("UNA", "bowlby", (0.12, 0.28, 0.88, 0.56), "#f7cf1d", "#fff", 0.05, 14)
    s.text("ONE CARD.\nTHAT IS ALL.", "black", (0.12, 0.76, 0.88, 0.90), "#fff")


@printed("pokeymen", 7, 11.5, "#23408f", 0.25, True)
def _(s):
    s.box(0, 0, 1, 0.05, "#cfd3da")
    s.box(0, 0.95, 1, 1, "#cfd3da")
    s.rays(0.5, 0.62, "#3a62c9", 18)
    s.text("Pokeymen", "chewy", (0.05, 0.10, 0.95, 0.32), "#ffd21e", "#1b2f7a", 0.09)
    s.dot(0.5, 0.62, 0.27, "#f2f2f2", "#141414", 0.03)
    s.draw.pieslice(s.px(0.5 - 0.27, 0.62 - 0.27 * 7 / 11.5, 0.5 + 0.27, 0.62 + 0.27 * 7 / 11.5), 180, 360, "#e0761c", "#141414")
    s.dot(0.5, 0.62, 0.07, "#f2f2f2", "#141414", 0.03)
    s.text("10 CARDS, ALL ENERGY", "black", (0.08, 0.86, 0.92, 0.91), "#fff")


@printed("hot-wheelz", 11, 16.5, "#1f5fc4", 0.35)
def _(s):
    s.shape([(0, 0.12), (1, 0.02), (1, 0.34), (0, 0.38)], "#f0561c")
    s.text("Hot Wheelz", "racing", (0.06, 0.12, 0.94, 0.30), "#ffe23b", "#a81410", 0.07, 5)
    s.box(0.10, 0.48, 0.90, 0.78, "#cfe4f7", 0.05)
    s.box(0.20, 0.60, 0.80, 0.69, "#d3181d", 0.03)
    s.shape([(0.34, 0.60), (0.42, 0.53), (0.60, 0.53), (0.69, 0.60)], "#a81410")
    for x in (0.32, 0.68):
        s.dot(x, 0.69, 0.065, "#141414", "#c9c9c9", 0.02)
    s.text("ONE OF THE WHEELS TURNS", "poppins", (0.08, 0.86, 0.92, 0.90), "#fff")


@printed("play-dont", 20, 7, "#f5c81c", 0.4)
def _(s):
    s.text("Play-Dohn't", "chewy", (0.05, 0.12, 0.66, 0.88), "#fff", "#1f5fc4", 0.09)
    for i, c in enumerate(["#d3222a", "#3aa63f", "#2f6fd0"]):
        x = 0.70 + 0.095 * i
        s.box(x, 0.36, x + 0.08, 0.84, c, 0.06)
        s.box(x - 0.004, 0.24, x + 0.084, 0.38, "#fff", 0.04)


@printed("crogs", 31, 12, "#4aa845", 0.5)
def _(s):
    s.text("crogs", "titan", (0.05, 0.16, 0.50, 0.74), "#fff")
    s.text("SHOES WITH HOLES. ON PURPOSE.", "poppins", (0.05, 0.80, 0.52, 0.90), "#fff")
    s.box(0.58, 0.40, 0.95, 0.74, "#e8f5e6", 0.22)
    for i in range(4):
        for j in range(2):
            s.dot(0.65 + 0.045 * i, 0.50 + 0.13 * j, 0.035, "#4aa845")


# ---- Things to remember it by ----


def wave(s, y, color, high=0.05, turns=2.0, phase=0.0, low=1.0):
    xs = np.linspace(0, 1, 60)
    top = [(x, y - high * np.sin(2 * np.pi * (turns * x + phase))) for x in xs]
    s.shape(top + [(1, low), (0, low)], color)


def card(name, words, face, sky, waves, ink, extra=None):
    @printed(name, 15, 10.5, sky, 0.35)
    def draw(s):
        if extra:
            extra(s)
        for i, c in enumerate(waves):
            wave(s, 0.60 + 0.13 * i, c, 0.045, 2.0 + 0.5 * i, 0.31 * i)
        s.box(0, 0, 1, 1, None, 0, "#f6f3ea", 0.035)
        s.text(words, face, (0.08, 0.10, 0.92, 0.50), ink, "#fff", 0.04)


BLUES = ["#5cc4e6", "#2f9fd0", "#1b78ac"]
card("card-greetings", "Greetings from\nThe Wave Pool", "yellowtail", "#f8b95e", BLUES, "#c22a1e", lambda s: s.dot(0.5, 0.58, 0.34, "#f6e27a"))
card("card-wish", "Wish You\nWere Wet", "lobster", "#f58fae", BLUES, "#7a1f5a", lambda s: s.rays(0.5, 0.6, "#ffb0c6", 20))
card("card-screen", "I Watched TV\nin a Pool", "bangers", "#26305f", BLUES, "#ffd23e", lambda s: s.box(0.2, 0.42, 0.8, 0.70, "#e98a4a"))
card("card-sun", "Indoors,\nOn Purpose", "shrikhand", "#bfe6d8", BLUES, "#1d6a72", lambda s: s.star(0.84, 0.24, 0.17, "#f7cf2b", 12, 0.6))


@printed("shirt", 30, 34, "#f1f0ea", 0.9)
def _(s):
    s.text("I GOT\nCARRIED", "bowlby", (0.08, 0.03, 0.92, 0.40), "#17637e")
    wave(s, 0.56, "#49b6d8", 0.045, 2, 0, 0.66)
    wave(s, 0.61, "#17637e", 0.045, 2, 0.4, 0.70)
    s.text("BY THE WAVE POOL", "black", (0.06, 0.76, 0.94, 0.86), "#17637e")
    s.text("(it does that to everyone)", "poppins", (0.16, 0.90, 0.84, 0.95), "#17637e")


@printed("shirt-dark", 30, 34, "#14384a", 0.9)
def _(s):
    s.text("NO", "anton", (0.24, 0.04, 0.76, 0.40), "#f4c430")
    s.text("RUNNING", "anton", (0.10, 0.45, 0.90, 0.68), "#f4c430")
    s.text("I ALREADY RAN", "black", (0.12, 0.78, 0.88, 0.86), "#f1f0ea")


wrapped("mug-love", 26, 9, "#f4f2ec", lambda s: (s.text("I", "playfair", (0.12, 0.25, 0.26, 0.75), "#1a1a1a"), s.dot(0.40, 0.42, 0.13, "#d3181d"), s.dot(0.52, 0.42, 0.13, "#d3181d"), s.shape([(0.315, 0.48), (0.605, 0.48), (0.46, 0.76)], "#d3181d"), s.text("POOL", "playfair", (0.62, 0.32, 0.92, 0.68), "#1a1a1a")), 0.25)
wrapped("mug-boss", 26, 9, "#17637e", lambda s: s.text("WORLD'S\nOKAYEST\nSWIMMER", "bowlby", (0.16, 0.12, 0.84, 0.88), "#fff"), 0.25)


@printed("towel", 34, 20, "#f1ece0", 1.0)
def _(s):
    for i, c in enumerate(["#e4572e", "#f4c430", "#17a2b8", "#17637e"]):
        s.box(0.06 + 0.235 * i, 0, 0.06 + 0.235 * i + 0.15, 1, c)


@printed("towel-pink", 34, 20, "#f58fae", 1.0)
def _(s):
    for i in range(6):
        s.box(0.03 + 0.165 * i, 0, 0.03 + 0.165 * i + 0.07, 1, "#fbe3ea")


@printed("names", 44, 56, "#e9e4d6", 0.5)
def _(s):
    s.text("PERSONALIZED KEYCHAINS", "black", (0.06, 0.025, 0.94, 0.07), "#c22a1e")
    names = "JAMES|JAMS|BRIAN|BRAIN|EMILY|EMILEE|EMMALEIGH|DAVE|DAVE 2|STEVE|SREVE|NOT KYLE|KAREN|SHARON|CARL|MOM|OTHER MOM|DAD?|GARY|LINDA|TODD|YOU|BEEF|YOUR NAME"
    colors = ["#d3222a", "#2f6fd0", "#3aa63f", "#f08a1c", "#7a3aa8", "#17637e"]
    for k, n in enumerate(names.split("|")):
        x, y = 0.05 + 0.232 * (k % 4), 0.10 + 0.148 * (k // 4)
        s.dot(x + 0.10, y + 0.012, 0.022, None, "#8a8a8a", 0.007)
        s.box(x, y + 0.03, x + 0.205, y + 0.095, colors[(k * 5 + k // 4) % 6], 0.02)
        s.text(n, "titan", (x + 0.012, y + 0.043, x + 0.193, y + 0.082), "#fff")


def magazine(name, back, title, ink, face, lines, extra):
    @printed(name, 20, 26, back, 0.3)
    def draw(s):
        extra(s)
        s.text(title, face, (0.05, 0.04, 0.95, 0.20), ink)
        for i, words in enumerate(lines):
            s.text(words, "black", (0.07, 0.66 + 0.10 * i, 0.93, 0.725 + 0.10 * i), ink)
        s.bars((0.74, 0.90, 0.95, 0.97))


magazine("tiem", "#d3181d", "TIEM", "#fff", "playfair", ["WATER: STILL WET?", "PERSON OF THE HOUR"], lambda s: (s.box(0.05, 0.225, 0.95, 0.62, "#f1e3cf"), wave(s, 0.46, "#2f9fd0", 0.03, 2, 0, 0.62)))
magazine("peoples", "#f6a7c1", "Peoples", "#1b2f7a", "black", ["WHO WORE THE TUBE BEST", "CELEBS: THEY FLOAT TOO"], lambda s: (s.dot(0.5, 0.44, 0.26, None, "#2f8fe0", 0.11)))
magazine("geographer", "#f4c414", "NATIONAL GEOGRAPHER", "#141414", "playfair", ["INSIDE THE DEEP END", "IT IS 1.9 METERS"], lambda s: (s.box(0.06, 0.24, 0.94, 0.62, "#0f5d8a"), wave(s, 0.40, "#1b86b8", 0.025, 2.5, 0.2, 0.62)))


# ---- Signs ----


def wood(name):
    """The light and dark of a wood in rooms/materials, about 1 on average, with its
    grain across."""
    kept = np.asarray(Image.open(OUT.parent / f"materials/{name}.jpg").convert("RGB"), np.float32) / 255
    gray = (kept**2 * 8).mean(2)
    return gray / gray.mean()


def carved(s, words, x0, x1):
    """A plank with letters cut into it and painted."""
    w, h = s.size
    grain = wood("walnut")[: SIZE // 3]
    grain = np.asarray(Image.fromarray(grain.astype(np.float32)).resize((w, h), Image.BICUBIC))
    s.image.paste(Image.fromarray(np.clip((0.45 + 0.55 * grain)[..., None] * np.array([104, 62, 33]), 0, 255).astype(np.uint8)))
    s.box(0.007, 0.09, 0.993, 0.91, None, 0.12, "#2c170a", 0.05)
    s.box(0.0085, 0.11, 0.9915, 0.93, None, 0.12, "#c9995c", 0.018)
    s.text(words, "playfair", (x0 - 0.0016, 0.18, x1 - 0.0016, 0.78), "#241207")
    s.text(words, "playfair", (x0, 0.20, x1, 0.80), "#f4e6c4")


printed("sign-diner", 430, 46, "#683e21", 0.6, dense=230)(lambda s: carved(s, "DINER", 0.36, 0.64))
printed("sign-shop", 430, 46, "#683e21", 0.6, dense=230)(lambda s: carved(s, "GIFT SHOP", 0.29, 0.71))


@printed("sign-wait", 40, 26, "#f3ead2", 0.5)
def _(s):
    s.box(0.03, 0.045, 0.97, 0.955, None, 0.06, "#4a2a14", 0.025)
    s.text("PLEASE SEAT\nYOURSELF", "playfair", (0.10, 0.2, 0.90, 0.8), "#4a2a14")


@printed("sign-dry", 44, 24, "#fff", 0.5)
def _(s):
    s.box(0, 0, 1, 0.30, "#d3181d")
    s.text("NOTICE", "black", (0.3, 0.06, 0.7, 0.24), "#fff")
    s.text("PLEASE DRY OFF\nBEFORE ENTERING", "black", (0.07, 0.40, 0.93, 0.88), "#1a1a1a")


@printed("sign-sale", 30, 30, "#f7e51f", 0.6)
def _(s):
    s.text("2 FOR\n$5", "marker", (0.10, 0.12, 0.90, 0.88), "#d3181d", turn=4)


@printed("sign-deal", 30, 20, "#ff7a3c", 0.6)
def _(s):
    s.text("SALE", "marker", (0.10, 0.12, 0.90, 0.88), "#1a1a1a", turn=-3)


@printed("sign-new", 24, 24, "#7bea4a", 0.6)
def _(s):
    s.text("NEW!", "marker", (0.10, 0.2, 0.90, 0.8), "#1a1a1a", turn=6)


@printed("tags", 90, 3.6, "#ececea", 0.5, dense=900)
def _(s):
    for i in range(9):
        x = 0.012 + 0.111 * i
        s.box(x, 0.10, x + 0.075, 0.90, "#fff" if i % 4 else "#f7e51f")
        price = ["2.49", "3.99", "0.99", "14.99", "5.00", "7.25", "1.79", "4.49", "19.99"][i]
        s.text("$" + price, "black", (x + 0.004, 0.2, x + 0.045, 0.8), "#1a1a1a")
        s.bars((x + 0.048, 0.2, x + 0.072, 0.8))


@printed("clock", 34, 34, "#f6f2e6", 0.35)
def _(s):
    s.dot(0.5, 0.5, 0.485, None, "#1d6f73", 0.03)
    for k in range(60):
        a = np.pi * 2 * k / 60
        r = 0.39 if k % 5 else 0.36
        ends = [0.5 + r * np.sin(a), 0.5 - r * np.cos(a), 0.5 + 0.43 * np.sin(a), 0.5 - 0.43 * np.cos(a)]
        s.draw.line(s.px(*ends), "#1a1a1a", int(s.size[0] * (0.006 if k % 5 else 0.014)))
    for n, a in ((12, 0), (3, 90), (6, 180), (9, 270)):
        t = np.radians(a)
        x, y = 0.5 + 0.29 * np.sin(t), 0.5 - 0.29 * np.cos(t)
        s.text(str(n), "righteous", (x - 0.06, y - 0.05, x + 0.06, y + 0.05), "#1a1a1a")
    for a, r, w in ((-55, 0.21, 0.022), (60, 0.33, 0.014)):
        t = np.radians(a)
        s.draw.line(s.px(0.5, 0.5, 0.5 + r * np.sin(t), 0.5 - r * np.cos(t)), "#1a1a1a", int(s.size[0] * w))
    s.dot(0.5, 0.5, 0.025, "#e4572e")


@printed("table-menu", 20, 28, "#8c1f1f", 0.3)
def _(s):
    s.box(0.05, 0.035, 0.95, 0.965, None, 0.03, "#f3ead2", 0.012)
    s.text("MENU", "righteous", (0.16, 0.36, 0.84, 0.56), "#f3ead2")


wrapped("ketchup", 18, 8, "#c81e1a", lambda s: s.text("Hines", "shrikhand", (0.14, 0.24, 0.86, 0.76), "#fff"))
wrapped("mustard", 18, 8, "#f2c21c", lambda s: s.text("Frenches", "shrikhand", (0.10, 0.26, 0.90, 0.74), "#b0201a"))


@printed("till", 28, 18, "#0d1712", 0.25)
def _(s):
    s.text("TOTAL", "archivo", (0.06, 0.12, 0.34, 0.34), "#55e08a")
    s.text("$4.00", "archivo", (0.30, 0.42, 0.94, 0.88), "#55e08a")


@printed("specials", 46, 62, "#20302a", 0.95)
def _(s):
    chalk = "#e9e6da"
    s.box(0.02, 0.015, 0.98, 0.985, None, 0.01, "#7a5230", 0.035)
    s.text("Today's Pie", "yellowtail", (0.12, 0.08, 0.88, 0.24), "#f7d774", turn=3)
    for i, (words, c) in enumerate([("APPLE", chalk), ("CHERRY", "#f3a0a0"), ("LEMON", "#f7e58a"), ("PECAN", chalk), ("PEACH", "#f7c79a")]):
        s.text(words, "marker", (0.16, 0.29 + 0.108 * i, 0.70, 0.365 + 0.108 * i), c, turn=[1, -1, 2, 0, -2][i])
    s.text("soup of the day: tomato", "marker", (0.10, 0.86, 0.90, 0.92), chalk)


# ---- Round the pool ----

CLEAR = 560


@printed("rules", 60, 80, "#f4f5f2", 0.5, dense=CLEAR)
def _(s):
    s.box(0.02, 0.015, 0.98, 0.985, None, 0.03, "#1d5f86", 0.012)
    s.box(0.045, 0.034, 0.955, 0.17, "#1d5f86", 0.02)
    s.text("POOL RULES", "black", (0.12, 0.062, 0.88, 0.142), "#fff")
    rows = ["NO RUNNING", "NO DIVING", "NO GLASS CONTAINERS", "NO FOOD OR DRINK IN THE WATER", "SHOWER BEFORE ENTERING", "CHILDREN MUST BE WITH AN ADULT", "ONE PERSON PER TUBE", "OBEY THE LIFEGUARD"]
    for i, row in enumerate(rows):
        y = 0.215 + 0.082 * i
        s.dot(0.085, y + 0.026, 0.016, "#c62828")
        size = min(0.94, 0.13 + 0.0265 * len(row))
        s.text(row, "poppins", (0.13, y, size, y + 0.052), "#1a2a33")
    s.text("SWIM AT YOUR OWN RISK", "poppins", (0.18, 0.905, 0.82, 0.945), "#c62828")


for feet in (2, 4, 6):

    @printed(f"depth-{feet}", 30, 15, "#eef0ee", 0.2, dense=CLEAR)
    def _(s, feet=feet):
        s.text(f"{feet} FT", "archivo", (0.14, 0.2, 0.86, 0.8), "#101820")
        s.box(0.496, 0, 0.504, 1, "#a9b0ae")


@printed("no-diving", 45, 15, "#eef0ee", 0.2, dense=CLEAR)
def _(s):
    s.text("NO DIVING", "archivo", (0.08, 0.24, 0.92, 0.76), "#b3261e")
    for x in (1 / 3, 2 / 3):
        s.box(x - 0.003, 0, x + 0.003, 1, "#a9b0ae")


@printed("wet-floor", 28, 52, "#f2c81a", 0.4, dense=CLEAR)
def _(s):
    s.text("CAUTION", "black", (0.12, 0.10, 0.88, 0.22), "#141414")
    s.shape([(0.5, 0.29), (0.80, 0.62), (0.20, 0.62)], "#141414")
    s.box(0.475, 0.41, 0.525, 0.53, "#f2c81a")
    s.dot(0.5, 0.575, 0.03, "#f2c81a")
    s.text("WET\nFLOOR", "black", (0.16, 0.70, 0.84, 0.92), "#141414")


@printed("guard", 70, 16, "#c62828", 0.45, dense=CLEAR)
def _(s):
    s.text("LIFEGUARD", "black", (0.08, 0.24, 0.92, 0.76), "#fff")


@printed("exit", 36, 18, "#0f6b3a", 0.4, dense=CLEAR)
def _(s):
    s.text("EXIT", "black", (0.18, 0.2, 0.82, 0.8), "#fff")


# ---- The diner's menu, of letters pressed into a board one by one ----

MENU = [
    [
        ("BREAKFAST ALL DAY", ""),
        ("TWO EGGS ANY STYLE", "6.50"), ("SHORT STACK", "5.95"), ("BLUEBERRY PANCAKES", "7.95"),
        ("BISCUITS & GRAVY", "7.25"), ("CORNED BEEF HASH", "9.50"), ("DENVER OMELET", "9.95"),
        ("HUEVOS RANCHEROS", "9.75"), ("CHICKEN & WAFFLES", "12.50"), ("STEAK & EGGS", "15.95"),
        ("FRENCH TOAST", "7.50"), ("BREAKFAST BURRITO", "9.25"), ("LOX & BAGEL", "11.50"),
        ("OATMEAL", "4.50"), ("SIDE OF SAUSAGE", "3.75"),
    ],
    [
        ("BURGERS & SANDWICHES", ""),
        ("HAMBURGER", "8.95"), ("CHEESEBURGER", "9.50"), ("PATTY MELT", "10.25"),
        ("VEGGIE BURGER", "9.95"), ("B.L.T.", "8.25"), ("TURKEY CLUB", "10.95"),
        ("REUBEN", "11.50"), ("PHILLY CHEESESTEAK", "11.95"), ("GYRO", "9.75"),
        ("TUNA MELT", "9.50"), ("FRENCH DIP", "11.75"), ("GRILLED CHEESE", "6.95"),
        ("CHILI DOG", "6.50"), ("FRIED FISH SANDWICH", "10.50"),
    ],
    [
        ("SUPPER PLATES", ""),
        ("MEATLOAF", "12.95"), ("FRIED CHICKEN", "13.50"), ("SPAGHETTI & MEATBALLS", "12.25"),
        ("FISH & CHIPS", "13.75"), ("CHICKEN SOUVLAKI", "13.95"), ("ENCHILADAS", "12.50"),
        ("POT ROAST", "14.50"), ("LIVER & ONIONS", "11.25"), ("SHRIMP BASKET", "14.25"),
        ("MAC & CHEESE", "9.95"), ("STIR FRY", "11.95"), ("PEROGIES", "10.75"),
        ("GREEK SALAD", "9.25"), ("COBB SALAD", "10.95"),
    ],
    [
        ("SIDES DRINKS & PIE", ""),
        ("FRIES", "3.50"), ("ONION RINGS", "4.25"), ("COLESLAW", "2.50"),
        ("CUP OF CHILI", "4.75"), ("MATZO BALL SOUP", "5.50"), ("COFFEE (BOTTOMLESS)", "2.25"),
        ("MILKSHAKE", "5.75"), ("ROOT BEER FLOAT", "5.25"), ("LEMONADE", "3.00"),
        ("ICED TEA", "2.75"), ("HOT COCOA", "3.25"), ("PIE", "4.95"),
        ("PIE A LA MODE", "6.45"), ("ICE CREAM SUNDAE", "5.95"),
    ],
]


def menu(rows):
    """Color, height and roughness of one panel, a meter wide and 1.1 high."""
    w, h = 2 * SIZE, int(2.2 * SIZE)
    face = Image.new("L", (w, h), 0)
    ink = Image.new("RGB", (w, h), "#e9e7df")
    lines = len(rows) + 0.75
    step = h * 0.95 / lines
    y = h * 0.03

    def letter(c, x, y, size, color):
        """One of them, not quite straight. Some boxes of letters run out."""
        turn = rng.normal(0, 1.1)
        if c == "E" and rng.random() < 0.03:
            c = "3"
        if c == "S" and rng.random() < 0.05:
            c = "5"
        if c == "L" and rng.random() < 0.06:
            c, turn = "7", turn + 180
        if c == "O" and rng.random() < 0.10:
            c = "0"
        f = font("archivo", size)
        wide = f.getlength(c)
        pad = int(size)
        one = Image.new("L", (int(wide) + 2 * pad, 3 * pad), 0)
        ImageDraw.Draw(one).text((pad, 1.5 * pad), c, 255, f, "lm")
        one = one.rotate(turn, Image.BICUBIC)
        at = (int(x - pad), int(y - 1.5 * pad + rng.normal(0, size * 0.018)))
        face.paste(255, at, one)
        ink.paste(color, at, one)
        return wide + size * 0.055

    def spell(words, x, y, size, color):
        for c in words:
            if c == " ":
                x += size * 0.27
                continue
            other = "#d9352b" if color != "#d9352b" and rng.random() < 0.012 else color
            x += letter(c, x, y, size, other)
        return x

    def long(words, size):
        f = font("archivo", size)
        return sum(size * 0.27 if c == " " else f.getlength(c) + size * 0.055 for c in words)

    for i, (words, price) in enumerate(rows):
        tall = step * (1.75 if i == 0 else 1)
        middle = y + tall * 0.5
        if i == 0:
            size = min(step * 1.28, step * 1.28 * w * 0.92 / long(words, step * 1.28))
            spell(words, (w - long(words, size)) / 2, middle, size, "#d9352b")
        else:
            size = step * 0.88
            spell(words, w * 0.045 + abs(rng.normal(0, w * 0.004)), middle, size, "#e9e7df")
            spell(price, w * 0.955 - long(price, size), middle, size, "#e9e7df")
        y += tall
    mask = np.asarray(face, np.float32)[..., None] / 255
    pitch = h / 116
    across = (np.arange(h) % pitch) / pitch
    groove = np.where(across < 0.30, 1.0, 0.0)[:, None] * np.ones((1, w))
    felt = np.full((h, w, 3), 24.0) + np.array([0, 1, 3]) - groove[..., None] * 15
    felt += rng.normal(0, 1.5, (h, w, 1))
    # Each letter shades what is under it.
    shade = ndimage.shift(ndimage.gaussian_filter(mask[..., 0], 3), (5, 2))[..., None]
    color = felt * (1 - 0.7 * shade) * (1 - mask) + np.asarray(ink, np.float32) * mask
    height = (1 - groove) * 2.2 * (1 - mask[..., 0]) + mask[..., 0] * 6
    rough = 0.95 - 0.5 * mask[..., 0]
    return color, height, rough


# ---- Tiles ----


def logs():
    """The wall of a lodge: peeled logs, 8 up, each cut from somewhere else, with
    what is stuffed between them."""
    n = 8
    high = SIZE // n
    grain = wood("walnut")
    v, u = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    row = (v * n).astype(int)
    wander = ndimage.gaussian_filter1d(rng.standard_normal((n, SIZE)), 90, axis=1, mode="wrap")
    wander = wander / wander.std() * 0.016
    y = (v * n) % 1 - 0.5 + wander[row, np.arange(SIZE)[None, :]]
    half = 0.425 + 0.35 * wander[(row + 3) % n, np.arange(SIZE)[None, :]]
    r = np.clip(np.abs(y) / half, 0, 1)
    bulge = np.sqrt(1 - r**2)
    gap = np.clip((np.abs(y) - half) / 0.02, 0, 1)
    # Its grain is closer together toward its edges, as it goes round.
    color = np.zeros((SIZE, SIZE, 3))
    streak = np.zeros((SIZE, SIZE))
    for k in range(n):
        here = row == k
        turn = np.arcsin(np.clip(y / half, -1, 1)) / np.pi
        at = np.array([(rng.random() * SIZE + turn * high * 1.5) % SIZE, (u * SIZE * 1.0 + rng.random() * SIZE) % SIZE])
        streak += np.where(here, ndimage.map_coordinates(grain, at, order=1, mode="wrap"), 0)
        tone = np.array([188, 131, 78]) * (1 + rng.normal(0, 0.055)) + rng.normal(0, 3, 3)
        color[here] = tone
    fine = ndimage.gaussian_filter(rng.standard_normal((SIZE, SIZE)), (0.9, 24), mode="wrap")
    fine /= fine.std()
    light = 0.62 + 0.40 * np.clip(streak, 0.2, 1.7) + 0.028 * fine + 0.03 * cloudy(30, 60)
    height = bulge * 34 + 0.45 * fine + 1.0 * (streak - 1)
    rough = 0.52 + 0.06 * (1 - np.clip(streak, 0, 1.4)) + 0.03 * fine
    # Where branches were, and cracks from drying.
    for _ in range(22):
        k, x0 = rng.integers(n), rng.integers(SIZE)
        y0 = (k + 0.5 + rng.uniform(-0.24, 0.24)) * high
        dx = (u * SIZE - x0 + SIZE / 2) % SIZE - SIZE / 2
        dy = v * SIZE - y0
        size = rng.uniform(3, 10)
        d = np.hypot(dx / (size * 1.35), dy / size) + 0.05 * cloudy(7)
        light *= 1 - (0.34 + 0.10 * np.cos(d * 13)) * np.exp(-(d**4)) - 0.14 * np.exp(-(((d - 1.25) / 0.4) ** 2))
        height += 2.0 * np.exp(-(d**2))
    for _ in range(11):
        k, x0, long = rng.integers(n), rng.integers(SIZE), rng.uniform(60, 190)
        dx = (u * SIZE - x0 + SIZE / 2) % SIZE - SIZE / 2
        dy = v * SIZE - (k + 0.5 + rng.uniform(-0.2, 0.2)) * high - 2.4 * np.sin(dx / 23 + k) - 0.012 * dx
        cut = np.exp(-((dy / 1.5) ** 2)) * np.clip(1 - (np.abs(dx) / long) ** 3, 0, 1)
        light *= 1 - 0.72 * cut
        height -= 3.5 * cut
    color = color * light[..., None] * (0.50 + 0.50 * np.clip(bulge * 1.5, 0, 1))[..., None]
    lime = (188 + 7 * cloudy(9, 25) + 5 * cloudy(1.2))[..., None] * np.array([1, 0.92, 0.77])
    lime = lime * np.clip(0.62 + 0.05 * (np.abs(y) - half) * SIZE / n, 0.5, 1)[..., None]
    color = color * (1 - gap[..., None]) + lime * gap[..., None]
    height = height * (1 - gap) + gap * (2 + 0.8 * cloudy(2, 5))
    return color, height, np.clip(rough * (1 - gap) + 0.95 * gap, 0.2, 1)


def stones():
    """River stones as they were found, laid in mortar."""
    v, u = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    n = 7
    j, i = np.mgrid[0:n, 0:n]
    places = np.stack([(i + 0.5 * (j % 2) + rng.uniform(-0.28, 0.28, (n, n))) / n, (j + rng.uniform(-0.26, 0.26, (n, n))) / n], -1).reshape(-1, 2) % 1
    # Small ones went where there was room.
    places = np.concatenate([places, rng.random((16, 2))])
    size = np.concatenate([rng.uniform(0, 0.014, n * n), np.full(16, -0.030)])
    wide = rng.uniform(0.82, 1.0, len(places))
    bent = [0.0055 * cloudy(26, 50), 0.0055 * cloudy(26, 50)]
    off = []
    for (x, y), more, w in zip(places, size, wide):
        dx = (u + bent[0] - x + 0.5) % 1 - 0.5
        dy = (v + bent[1] - y + 0.5) % 1 - 0.5
        off.append(np.hypot(dx * w, dy * 1.22) - more)
    off = np.array(off)
    order = np.argsort(off, 0)[:2]
    which = order[0]
    near, next_ = np.take_along_axis(off, order, 0)
    edge = (next_ - near) / 2 - 0.0075
    face = np.clip(edge / 0.034, 0, 1)
    dome = np.sqrt(1 - (1 - face) ** 2)
    tones = np.array([[141, 132, 120], [120, 116, 111], [165, 150, 129], [148, 122, 98], [103, 101, 101], [176, 166, 151], [131, 112, 95]], float)
    tone = tones[rng.integers(0, len(tones), len(places))] * rng.uniform(0.86, 1.12, (len(places), 1))
    grit, blot = cloudy(1.1, 2.4), cloudy(14, 34)
    # Some have layers in them.
    lean = rng.uniform(0, np.pi, len(places))[which]
    layers = np.sin((u * np.cos(lean) + v * np.sin(lean)) * 300 + 1.6 * blot) * (rng.random(len(places)) < 0.4)[which]
    color = tone[which] * (1 + 0.045 * grit + 0.07 * blot + 0.05 * layers)[..., None] * (0.72 + 0.28 * dome)[..., None]
    mortar = np.clip(1 - edge / 0.004, 0, 1)
    lime = (117 + 5 * cloudy(1, 2) + 5 * blot)[..., None] * np.array([1, 0.95, 0.87])
    color = color * (1 - mortar[..., None]) + lime * mortar[..., None]
    height = dome * 26 + 0.8 * grit + 2.0 * blot * dome + 0.7 * layers
    height = height * (1 - mortar) + mortar * (1.2 * cloudy(1.5, 4))
    return color, height, 0.66 + 0.05 * blot + 0.25 * mortar


def plaid():
    """Checks of red and black, woven: each thread shows on every other row."""
    n = 6
    v, u = np.mgrid[0:SIZE, 0:SIZE]
    a, b = ((k * n * 2 // SIZE) % 2 for k in (u, v))
    over = ((u + v) // 4) % 2
    red, black = np.array([150, 24, 22.0]), np.array([23, 19, 19.0])
    pick = np.where(over, a, b)[..., None]
    color = red * pick + black * (1 - pick)
    fuzz = cloudy(1.0, 2.2)
    twill = np.sin((u + v) * np.pi / 4)
    return color * (1 + 0.025 * fuzz + 0.05 * twill)[..., None], 0.5 * twill + 0.12 * fuzz, np.full((SIZE, SIZE), 0.96)


def cloudy(*sizes):
    """Noise that goes on past the edges, of blots so large, about 1 to either side."""
    all_ = [ndimage.gaussian_filter(rng.standard_normal((SIZE, SIZE)), s, mode="wrap") * s for s in sizes]
    out = np.sum(all_, 0)
    return out / out.std()


def block():
    """A wall of concrete blocks, 4 across and 8 up, under many coats of white
    paint: pores that it did not fill, a run or two, and a chip."""
    rows, cols = 8, 4
    v, u = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    row = np.floor(v * rows).astype(int)
    x = (u * cols + 0.5 * (row % 2)) % cols
    a, b = (x % 1) * 2, (v * rows) % 1
    edge = np.minimum.reduce([a, 2 - a, b, 1 - b]) + 0.006 * cloudy(5)
    each = rng.normal(0, 1, (rows, cols))[row, np.floor(x).astype(int)]
    joint = np.clip(1 - edge / 0.055, 0, 1)
    grit = cloudy(1.3, 2.6)
    pores = np.clip(cloudy(2.4, 4) - 1.9, 0, 1) * (joint < 0.2)
    soft = cloudy(30, 60)
    height = -7 * joint**1.4 + 0.55 * grit - 7 * pores + 1.1 * each * 0.4
    # Paint that ran before it dried.
    for _ in range(9):
        x0, y0, long = rng.integers(0, SIZE), rng.integers(0, SIZE), rng.integers(40, 150)
        for k in range(long):
            r = 3.2 if k < long - 6 else 4.6
            yy, xx = (y0 + k) % SIZE, (x0 + np.arange(-7, 8)) % SIZE
            height[yy, xx] += 1.6 * np.exp(-((np.arange(-7, 8) / r) ** 2))
    gray = 214 + 2.6 * each + 3.0 * soft + 1.4 * grit - 30 * joint**2 - 34 * pores
    color = gray[..., None] * np.array([1, 0.995, 0.972])
    chips = np.clip((cloudy(6, 10) - 3.25) * 6, 0, 1)
    color = color * (1 - chips[..., None]) + np.array([158, 154, 146]) * chips[..., None]
    return color, height - 3 * chips, 0.40 + 0.05 * soft + 0.4 * joint * 0.6 + 0.4 * chips


def mosaic():
    """The bottom of a pool: small tiles, 32 across, laid by hand from boxes that
    did not quite match, with grout that has seen some years of chlorine."""
    n = 32
    v, u = np.mgrid[0:SIZE, 0:SIZE] / SIZE * n
    j, i = np.floor(v).astype(int), np.floor(u).astype(int)
    # None sits quite where it should.
    a = u % 1 + rng.normal(0, 0.016, (n, n))[j, i]
    b = v % 1 + rng.normal(0, 0.016, (n, n))[j, i]
    edge = np.minimum.reduce([a, 1 - a, b, 1 - b])
    grout = edge < 0.065
    face = np.clip((edge - 0.065) / 0.10, 0, 1)
    pick = rng.random((n, n))
    tones = np.array([[196, 224, 226], [180, 214, 219], [208, 230, 229], [160, 203, 212], [218, 230, 224]], float)
    tone = tones[np.searchsorted([0.42, 0.72, 0.88, 0.96], pick)]
    tone += rng.normal(0, 3, (n, n, 1))
    # Some were put in later.
    for _ in range(7):
        tone[rng.integers(n), rng.integers(n)] = rng.choice([[226, 229, 222], [150, 190, 205], [200, 215, 196]])
    color = tone[j, i]
    dirt = cloudy(14, 45)
    line = (172 + 13 * dirt)[..., None] * np.array([0.93, 0.985, 0.92])
    color = np.where(grout[..., None], line, color + 1.8 * cloudy(8)[..., None])
    lean = rng.normal(0, 1, (2, n, n))
    height = np.sin(face * np.pi / 2) * 2.4 + 1.3 * (lean[0][j, i] * (a - 0.5) + lean[1][j, i] * (b - 0.5)) * (~grout)
    return color, height, np.where(grout, 0.85, 0.22)


def deck():
    """Concrete that was poured in squares and brushed, so that nobody slips, and
    has been walked on wet since."""
    v, u = np.mgrid[0:SIZE, 0:SIZE] / SIZE
    edge = np.minimum.reduce([u, 1 - u, v, 1 - v]) * SIZE
    brushed = rng.standard_normal((SIZE, SIZE))
    brushed = ndimage.gaussian_filter1d(ndimage.gaussian_filter(brushed, (0.9, 1.0), mode="wrap"), 26, axis=1, mode="wrap")
    brushed /= brushed.std()
    grit = cloudy(0.8, 1.8)
    pebble = np.clip(cloudy(2.2) - 1.5, 0, 1.4)
    blot = cloudy(24, 60, 110)
    joint = np.exp(-((edge / 4.2) ** 2))
    rim = np.exp(-(((edge - 11) / 6) ** 2))
    # Hair cracks, along where two kinds of noise agree.
    crack = np.exp(-((cloudy(60, 24) / 0.011) ** 2)) * (cloudy(90) > 0.95)
    gray = 178 + 5.5 * blot + 3.4 * brushed + 4.0 * grit - 26 * pebble + 6 * rim - 105 * joint - 60 * crack
    color = gray[..., None] * np.array([1, 0.955, 0.89]) + pebble[..., None] * np.array([10, 4, -6])
    height = 1.0 * brushed + 0.6 * grit + 1.7 * pebble - 9 * joint - 3 * crack
    return color, height, 0.62 + 0.05 * blot + 0.25 * joint


# ---- All of them, put down ----


def slopes(height, strength=1.0):
    x = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) / 2 * strength
    y = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) / 2 * strength
    long = np.sqrt(x * x + y * y + 1)
    return np.dstack([-x / long, -y / long])


def resized(a, size):
    planes = a[..., None] if a.ndim == 2 else a
    box = [np.asarray(Image.fromarray(planes[..., i].astype(np.float32)).resize(size, Image.LANCZOS)) for i in range(planes.shape[2])]
    out = np.stack(box, -1)
    return out[..., 0] if a.ndim == 2 else out


def keep(at, color, height, rough):
    """What is white gives back a little less than all light."""
    color = np.clip(color, 0, 255) * 0.93
    relief = np.dstack([slopes(height) * 0.5 + 0.5, np.broadcast_to(rough, height.shape)])
    for suffix, picture, quality in [("", color / 255, 88), ("-relief", relief, 80)]:
        made = Image.fromarray((np.clip(picture, 0, 1) * 255 + 0.5).astype(np.uint8))
        path = OUT / f"print-{at}{suffix}.jpg"
        made.save(path, quality=quality, subsampling=0, optimize=True)
        print(path.name, path.stat().st_size // 1024, "KB")


def packed():
    """Shelves of prints, the highest first, each a multiple of 4 pixels wide."""
    gap = 8
    order = []
    for name, p in PRINTS.items():
        w, h = (max(16, round(v * p["dense"] / 4) * 4) for v in p["size"])
        assert w + 2 * gap <= SIZE, name
        order.append((h, w, name))
    pages = []
    for h, w, name in sorted(order, reverse=True):
        for i, page in enumerate(pages):
            shelf = next((s for s in page if s[1] + w + gap <= SIZE and h <= s[2]), None)
            if not shelf:
                top = page[-1][0] + page[-1][2] + gap
                if top + h + gap > SIZE:
                    continue
                shelf = [top, gap, h]
                page.append(shelf)
            break
        else:
            i, shelf = len(pages), [gap, gap, h]
            pages.append([shelf])
        PRINTS[name]["at"] = [i, shelf[1], shelf[0], w, h]
        shelf[1] += w + gap
    return len(pages)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    where = {}
    layer = 0
    for name, made in [("logs", logs()), ("stones", stones()), ("block", block()), ("mosaic", mosaic()), ("deck", deck()), ("plaid", plaid())]:
        keep(layer, *made)
        where[name] = dict(layer=layer)
        layer += 1
    for i, rows in enumerate(MENU):
        color, height, rough = menu(rows)
        small = (SIZE, SIZE)
        # The slopes are of a board as wide as it is high.
        keep(layer, resized(color, small), resized(height, small) * 0.6, resized(rough, small))
        where[f"menu-{i + 1}"] = dict(layer=layer, size=[1.0, 1.1])
        layer += 1
    pages = packed()
    first = layer
    for page in range(pages):
        color = np.full((SIZE, SIZE, 3), 128.0)
        height = np.zeros((SIZE, SIZE))
        rough = np.full((SIZE, SIZE), 0.5)
        for name, p in PRINTS.items():
            i, x, y, w, h = p["at"]
            if i != page:
                continue
            s = Sheet(w * FINE, h * FINE, p["back"])
            p["draw"](s)
            one = np.asarray(s.image.resize((w, h), Image.LANCZOS), np.float32)
            # Its edges go on into the gap.
            pad = 4
            color[y - pad : y + h + pad, x - pad : x + w + pad] = np.pad(one, ((pad, pad), (pad, pad), (0, 0)), "edge")
            rough[y - pad : y + h + pad, x - pad : x + w + pad] = p["rough"]
            if p["creased"]:
                soft = ndimage.gaussian_filter(rng.standard_normal((h, w)), (7, 4))
                height[y : y + h, x : x + w] = soft / soft.std() * 1.5
            where[name] = dict(layer=first + page, cut=[x, y, w, h], size=[round(v, 4) for v in p["size"]])
        keep(first + page, color, height, rough)
    lines = ",\n".join(f"  {json.dumps(k)}: {json.dumps(v)}" for k, v in where.items())
    (OUT / "prints.json").write_text("{\n" + lines + "\n}\n")
    print(len(PRINTS), "prints on", pages, "pages")


if __name__ == "__main__":
    main()
