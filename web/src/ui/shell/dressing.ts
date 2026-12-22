//! src/ui/shell/dressing.rs: who we are in a lobby: a card in theater's panel
//! with our avatar as it is now, and the Dressing Room behind its button. An
//! outfit has a list of its own there, with all that belongs to it.
import type { Mirror, Placement } from "../../contract.ts";
import { Closet } from "../../avatar/closet.ts";
import { Dressing } from "../../avatar/dressed.ts";
import { type Sort, change, count, outfits } from "../../avatar/folder.ts";
import type { Avatar } from "../../avatar/mod.ts";
import { Album, HERE, shown } from "../../avatar/photo.ts";
import { Tween } from "../anim.ts";
import { type Matrix, type Pair, Pose, clamp, wrap } from "../geom.ts";
import { Glide } from "../input.ts";
import type { Desktop, Spec } from "../mod.ts";
import { Canvas, type Color, DIM, GLASS, HI, ON, type Rect, UNIT, WHITE, place } from "./canvas.ts";
import * as lobby from "./lobby.ts";
import type { Panel } from "./mod.ts";
import * as theater from "./theater.ts";

/** The picture of us has this shape, and this many pixels. */
const PORTRAIT: Pair = [3, 4];
const MIRROR: Pair = [720, 960];
/** It stands this far before its panel, in meters. */
const FRONT = 0.004;
/** The card, which is as tall as theater's panel, and what is on it. */
export const CARD: Pair = [168, lobby.HEIGHT];
const ON_CARD: Rect = [8, 32, 152, (152 * PORTRAIT[1]) / PORTRAIT[0]];
const BUTTON: Rect = [14, CARD[1] - 50, 140, 36];
/** The Dressing Room: us on the left, and the list on the right, which scrolls
 *  through `VIEW`. */
const SIZE: Pair = [774, 436];
const PLACE: Rect = [14, 52, 276, (276 * PORTRAIT[1]) / PORTRAIT[0]];
const VIEW: Rect = [306, 14, 442, SIZE[1] - 28];
const TITLE = 28;
const ACROSS = 4;
const GAP = 10;
const TILE = (VIEW[2] - (ACROSS - 1) * GAP) / ACROSS;
const NAME = 22;
/** Colors are smaller, and have no names. */
const SWATCHES = 8;
const SWATCH = (VIEW[2] - (SWATCHES - 1) * GAP) / SWATCHES;
const BETWEEN = 10;
const TROUBLE = 18;
const RADIUS = 14;
/** How many clothes of an outfit are on, in its corner. */
const COUNT = 24;
/** What there is to do with a whole outfit, beside its first title. */
const WHOLE: Pair = [78, 24];
/** How far along it is scrolled, on the right. */
const THUMB: Pair = [4, 48];
/** The stick turns us this fast, in radians a second. */
const TURNS = 2.6;
const REST = 0.2;
const TILT = 10;

export type Act =
  /** Each by its place among all of its kind. */
  | { Avatar: number }
  | { Item: number }
  | { Expression: number }
  /** Bring another avatar. */
  | "Add"
  /** Go into this outfit, and out of it. */
  | { Outfit: number }
  | "Back"
  /** All clothes of the outfit that is open. */
  | "Wear"
  | "Strip";
interface Tile {
  act: Act;
  name: string;
  on: boolean;
  /** How many clothes of an outfit are on. */
  count: number;
  picture: string | null;
  swatch?: Color;
}
/** A category of the list. */
interface Shelf {
  name: string;
  tiles: Tile[];
}
/** How many go side by side, how large they are, and how far apart their rows
 *  are. */
const gridOf = ({ tiles }: Shelf): [number, number, number] =>
  tiles.some((t) => t.swatch) ? [SWATCHES, SWATCH, SWATCH + GAP] : [ACROSS, TILE, TILE + NAME];
const heightOf = (shelf: Shelf) => {
  const [across, , row] = gridOf(shelf);
  return TITLE + Math.ceil(shelf.tiles.length / across) * row + BETWEEN;
};
const KINDS: [string, Sort][] = [
  ["Colors", "color"],
  ["Hair", "hair"],
  ["Clothes", "clothes"],
  ["Accessories", "accessory"],
  ["Toggles", "toggle"],
];
export class State {
  closet = new Closet();
  album = new Album();
  /** We ourselves, as we are shown. */
  private own = new Dressing();
  turned = 0;
  /** Another avatar can be brought: a headset has no files to choose from. */
  adds = true;
  /** The outfit that is open, by its name, and how far down the list it was. */
  outfit: string | null = null;
  left = 0;
  scroll = Tween.at();
  private glide = new Glide();
  private last = 0;
  /** The outfit that is open, by its place among them. */
  inside(): number | null {
    const at = this.outfit === null ? -1 : outfits(this.closet.avatar.folder).indexOf(this.outfit);
    return at < 0 ? null : at;
  }
  shelves(): Shelf[] {
    const { closet, album } = this;
    const { avatar: chosen } = closet;
    const { folder } = chosen;
    const worn = closet.worn();
    const names = outfits(folder);
    const at = this.inside();
    const inside = at === null ? null : names[at]!;
    const all: Shelf[] = [];
    if (inside === null) {
      const tiles = closet.avatars.map((a, i): Tile => ({
        act: { Avatar: i },
        name: a.folder.name,
        on: a === chosen,
        count: 0,
        picture: album.of(a, "Avatar"),
      }));
      if (this.adds) tiles.push({ act: "Add", name: "Add", on: false, count: 0, picture: null });
      all.push({ name: "Avatars", tiles });
    }
    for (const [name, kind] of KINDS) {
      if (inside === null && kind === "clothes")
        all.push({
          name: "Outfits",
          tiles: names.map((name, i) => {
            const on = count(folder, worn, name);
            const picture = album.of(chosen, { Outfit: i });
            return { act: { Outfit: i }, name, on: on > 0, count: on, picture };
          }),
        });
      const tiles: Tile[] = [];
      // What belongs to an outfit is only found in it.
      for (const [i, item] of folder.wardrobe.entries()) {
        if (item.kind !== kind || (item.outfit ?? null) !== inside) continue;
        const picture = album.of(chosen, { Item: i });
        const swatch: Color | undefined = item.swatch && [...item.swatch, 1];
        const on = worn.includes(item.id);
        tiles.push({ act: { Item: i }, name: item.name, on, count: 0, picture, swatch });
      }
      all.push({ name, tiles });
    }
    if (inside === null)
      all.push({
        name: "Expressions",
        tiles: folder.face.expressions.map((e, i) => ({
          act: { Expression: i },
          name: e.name,
          on: closet.expression === e.id,
          count: 0,
          picture: album.of(chosen, { Expression: i }),
        })),
      });
    return all.filter((shelf) => shelf.tiles.length);
  }
  /** What there is to do with the whole outfit that is open. */
  all(): [string, Act][] {
    const at = this.inside();
    if (at === null) return [];
    const { folder } = this.closet.avatar;
    const worn = this.closet.worn();
    const outfit = outfits(folder)[at]!;
    const out: [string, Act][] = [];
    if (`${change(folder, worn, outfit)}` !== `${worn}`) out.push(["Wear all", "Wear"]);
    if (count(folder, worn, outfit)) out.push(["Take off", "Strip"]);
    return out;
  }
  most(): number {
    const all = this.shelves().reduce((sum, shelf) => sum + heightOf(shelf), 0);
    const troubles = this.inside() === null ? this.closet.troubles.length * TROUBLE : 0;
    return Math.max(all + troubles - BETWEEN - VIEW[3], 0);
  }
  /** The Dressing Room opens. */
  enter(): void {
    this.closet.news = null;
    this.outfit = null;
    this.scroll.snap(0);
  }
  /** Down the list by this many pixels of it. */
  down(now: number, by: number): void {
    this.scroll.snap(clamp(this.scroll.value(now) + by, 0, this.most()));
  }
  turn(by: number): void {
    this.turned = wrap(this.turned + by);
  }
  /** The stick: up and down scrolls, left and right turns us round. */
  stick(now: number, [x, y]: Pair): void {
    const dt = clamp(now - this.last, 0, 0.1);
    this.last = now;
    const up = Math.abs(y) > Math.abs(x) ? y : 0;
    const by = this.glide.step(up, dt);
    if (by !== null) this.down(now, by);
    if (up === 0 && Math.abs(x) > REST) this.turn(x * TURNS * dt);
  }
  /** `seen` says how much is there of the room and of the card. */
  update(shows: [boolean, boolean], since: number): void {
    const [room, card] = shows;
    const { closet, album, own } = this;
    album.step();
    if (!room && !card) {
      this.turned = 0;
      return;
    }
    const { avatar } = closet;
    if (room) album.stock(closet.avatars, avatar);
    own.wear(avatar, closet.worn(), 0);
    own.step(shown(closet.expression), since);
  }
  /** We ourselves, and from where we are seen. */
  subject(): Omit<Mirror, "places"> | null {
    const { own, turned } = this;
    if (!own.whole) return null;
    const view = own.whole.view(PORTRAIT[0] / PORTRAIT[1], turned);
    return { view, person: { worn: own.seen, pose: HERE }, size: MIRROR };
  }
}
export function click(d: Desktop, act: Act): void {
  const s = d.shell.dressing;
  if (act === "Add") {
    d.shell.send({ avatar: "add" });
    return;
  }
  if (act === "Back") {
    s.outfit = null;
    s.scroll.snap(s.left);
  } else if (act === "Wear" || act === "Strip") {
    const at = s.inside();
    if (at !== null) s.closet.change(at, act === "Wear");
  } else if ("Avatar" in act) {
    s.closet.choose(act.Avatar);
    s.turned = 0;
  } else if ("Outfit" in act) {
    s.outfit = outfits(s.closet.avatar.folder)[act.Outfit] ?? null;
    s.left = s.scroll.value(d.now);
    s.scroll.snap(0);
  } else if ("Item" in act) s.closet.toggle(act.Item);
  else s.closet.express(act.Expression);
  // There may be less to scroll through now.
  s.down(d.now, 0);
}
export function update(d: Desktop, since: number): void {
  // Without a graphics card, as in tests, nobody is seen.
  if (!d.shell.sees) return;
  const shows = (p: Panel) => d.shell.progress(d.now, p) > 0;
  d.shell.dressing.update([shows("Dressing"), shows("Theater")], since);
}
/** Where on a panel, which is this large, that part of it is. */
function on(pose: Matrix, size: Pair, [x, y, w, h]: Rect): Placement {
  const at = Pose(place(pose, size, [x + w / 2, y + h / 2])).translateLocal(0, 0, FRONT);
  return { pose: at, size: [w * UNIT, h * UNIT], curve: 0 };
}
/** We ourselves, wherever a panel shows us now. */
export function mirror(d: Desktop): Mirror | null {
  const s = d.shell;
  const places: Mirror["places"] = [];
  const a = clamp(s.progress(d.now, "Dressing"), 0, 1);
  if (a > 0)
    places.push({ place: on(s.above(d, "Dressing", SIZE[1], TILT), SIZE, PLACE), alpha: a });
  const b = clamp(s.progress(d.now, "Theater"), 0, 1);
  if (b > 0) {
    const { pose, size, left } = theater.own(d);
    const [x, y, w, h] = ON_CARD;
    places.push({ place: on(pose, size, [left + x, y, w, h]), alpha: b });
  }
  const subject = places.length ? s.dressing.subject() : null;
  return subject && { ...subject, places };
}
/** The card in theater's panel, `x` from the left. */
export function card(c: Canvas, s: State, x: number): void {
  const [w, h] = CARD;
  c.fill([x, 0, w, h], 22, GLASS);
  const { news, avatar } = s.closet;
  c.line([x + 14, 11, w - 28, 16], news ?? avatar.folder.name, 11.5, news ? "Bright" : "Dim");
  const [left, y, wide, high] = BUTTON;
  c.button([x + left, y, wide, high], { Text: "Dressing Room" }, { Open: "Dressing" });
}
/** A little larger on all sides. */
const grown = ([x, y, w, h]: Rect, by: number): Rect => [x - by, y - by, w + 2 * by, h + 2 * by];
/** What of `r` is in view, if any is. */
function seen([x, y, w, h]: Rect): Rect | null {
  const [top, bottom] = [Math.max(y, VIEW[1]), Math.min(y + h, VIEW[1] + VIEW[3])];
  return bottom > top ? [x, top, w, bottom - top] : null;
}
export function draw(d: Desktop, a: number): Spec {
  const s = d.shell.dressing;
  const [w, h] = SIZE;
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], 22, GLASS);
  const back: Rect = [12, 12, 30, 30];
  c.glyph("Left", back, 24, "Bright");
  const inside = s.inside() === null ? null : s.outfit;
  c.hit(back, 10, inside === null ? { Open: "Theater" } : { Dress: "Back" });
  c.line([48, 12, 200, 30], inside ?? "Dressing Room", 16, "Bright");
  const scrolled = s.scroll.value(d.now);
  // The ring round what is on is a little wider than its tile.
  const [x, y, wide, high] = VIEW;
  c.clip([x - 4, y, wide + 8, high]);
  let top = y - scrolled;
  for (const [k, shelf] of s.shelves().entries()) {
    c.line([x, top, wide, TITLE - 6], shelf.name, 13, "Bright");
    if (k === 0) {
      const [w, h] = WHOLE;
      for (const [i, [label, act]] of s.all().reverse().entries()) {
        const r: Rect = [x + wide - w - i * (w + 8), top - 1, w, h];
        const shown = seen(r);
        if (!shown) continue;
        c.fill(r, 8, HI);
        c.text(r, label, 11.5);
        c.hit(shown, 8, { Dress: act });
      }
    }
    const [across, size, row] = gridOf(shelf);
    for (const [i, { act, name, on, count, picture, swatch }] of shelf.tiles.entries()) {
      const r: Rect = [
        x + (i % across) * (size + GAP),
        top + TITLE + Math.floor(i / across) * row,
        size,
        size,
      ];
      const shown = seen([r[0], r[1], size, size + (swatch ? 0 : NAME)]);
      if (!shown) continue;
      if (swatch) {
        c.fill(r, RADIUS, swatch);
        if (on) c.outline(grown(r, 3), RADIUS + 3, 2, WHITE);
        c.hit(shown, RADIUS, { Dress: act });
        continue;
      }
      c.fill(r, RADIUS, on ? ON : HI);
      if (picture) c.art(r, RADIUS, picture, 1);
      if (act === "Add") c.glyph("Plus", r, 32, "Bright");
      if (on) c.outline(r, RADIUS, 2, WHITE);
      if (count > 0) {
        const [x, y] = [r[0], r[1]].map((v) => v + TILE - COUNT - 6) as Pair;
        c.fill([x, y, COUNT, COUNT], COUNT / 2, WHITE);
        c.label([x, y, COUNT, COUNT], `${count}`, 13, "Dark");
      }
      c.label([r[0], r[1] + TILE, TILE, NAME - 4], name, 11, on ? "Bright" : "Dim");
      c.hit(shown, RADIUS, { Dress: act });
    }
    top += heightOf(shelf);
    if (k > 0 || inside !== null) continue;
    for (const why of s.closet.troubles) {
      c.line([x, top - BETWEEN, wide, TROUBLE], why, 11, "Dim");
      top += TROUBLE;
    }
  }
  c.clip(null);
  const most = s.most();
  if (most > 0) {
    const [tw, th] = THUMB;
    const at = VIEW[1] + (VIEW[3] - th) * clamp(scrolled / most, 0, 1);
    c.fill([w - 14 - tw / 2, at, tw, th], tw / 2, DIM);
  }
  return c.finish("dressing", d.shell.above(d, "Dressing", h, TILT), a);
}
/** Wear one that has just come. Returns the keys of those it replaces. */
export function add(d: Desktop, avatar: Avatar): string[] {
  d.shell.dressing.turned = 0;
  return d.shell.dressing.closet.add(avatar);
}
