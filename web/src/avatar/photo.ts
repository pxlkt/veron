//! src/avatar/photo.rs: how a picture of an avatar is framed, and the small
//! ones the Dressing Room has of everything there is to choose, each taken
//! here once.
import type { Person, View } from "../contract.ts";
import type { Picture } from "../ui/icons.ts";
import { type Matrix, PI, type Pair, type Point, Pose, aimed, clamp } from "../ui/geom.ts";
import { Dressed } from "./dressed.ts";
import { type Figure, type Now, RELAXED } from "./figure.ts";
import { change, outfit, outfits, seen, settle, toggle } from "./folder.ts";
import type { Avatar } from "./mod.ts";

/** The tangent of half of what the camera sees from top to bottom, room round
 *  what is shown, and the least a picture shows, in meters. */
const LENS = 0.16;
const ROOM = 1.06;
const LEAST = 0.09;
/** As much as a circle leaves of the corners of a head, and some room. */
const AIR = 1.5;
export const HERE: Matrix = [
  [1, 0, 0, 0],
  [0, 1, 0, 0],
  [0, 0, 1, 0],
];
/** What a picture shows of someone who stands there to be looked at: the
 *  middle of it, and how far it reaches to the sides and up and down. */
export class Frame {
  constructor(
    readonly middle: Point,
    readonly half: Pair,
  ) {}
  private static round(low: Point, high: Point): Frame {
    const half = (i: 0 | 1) => Math.max(((high[i] - low[i]) / 2) * ROOM, LEAST);
    return new Frame(low.map((v, i) => (v + high[i]!) / 2) as Point, [half(0), half(1)]);
  }
  /** All of them, whichever way they turn. */
  static whole(f: Figure): Frame {
    const [low, high] = f.bounds(0, f.rig.models.length);
    const wide = Math.max(Math.abs(low[0]), Math.abs(high[0]));
    // They turn round where they stand.
    return Frame.round([-wide, low[1], 0], [wide, high[1], 0]);
  }
  /** Their face. */
  static face(f: Figure): Frame {
    const [, high] = f.bounds(0, 1);
    const at = Pose(f.eyes()).origin();
    // As much below the eyes as there is over them, but no ears.
    const half = clamp((high[1] - at[1]) * 0.75, LEAST, 0.4);
    return new Frame([at[0], at[1] - half * 0.1, at[2]], [half, half]);
  }
  /** Their head down to the shoulders, to go in a circle. */
  static portrait(f: Figure): Frame {
    const [low, high] = f.head();
    const at = Pose(f.eyes()).origin();
    const up = clamp(high[1] - at[1], LEAST, 0.6);
    // Hair may go on for long below it, and behind.
    const down = clamp(at[1] - low[1], LEAST, up);
    const back = clamp((low[2] + high[2]) / 2 - at[2], 0, up);
    const half = ((up + down) / 2) * AIR;
    // They turn round the middle of their head, which is behind the eyes. There
    // is some more below, where their shoulders are.
    return new Frame([at[0], at[1] + (up - down) / 2 - half * 0.22, at[2] + back], [half, half]);
  }
  /** One of the models they have on, with their face if it is near. */
  static item(f: Figure, model: number): Frame {
    const [low, high] = f.bounds(model, model + 1);
    const { middle, half } = Frame.face(f);
    if (high[1] > middle[1] - half[1])
      for (const i of [0, 1] as const) {
        low[i] = Math.min(low[i], middle[i] - half[i]);
        high[i] = Math.max(high[i], middle[i] + half[i]);
      }
    return Frame.round(low, high);
  }
  /** From where a picture this wide for its height shows it, of someone turned
   *  this far round. */
  view(wide: number, turned: number): View {
    const high = Math.max(this.half[1], this.half[0] / wide);
    const [y, x] = [LENS, LENS * wide];
    const front = aimed(this.middle, PI + turned, 0);
    return { pose: Pose(front).translateLocal(0, 0, high / LENS), fov: [-x, x, y, -y] };
  }
}
/** Someone who stands there to be looked at. */
export const shown = (expression: string | null): Now => ({
  head: HERE,
  hands: [null, null],
  curls: [RELAXED, RELAXED],
  holds: false,
  stance: "Shown",
  ring: false,
  mouth: [0, 0, 0],
  expression,
});
/** What there is a small picture of: an avatar, who that is to others with these
 *  things on, or one of its items, outfits or expressions by its place. */
export type Shot =
  | "Avatar"
  | { Portrait: string[] }
  | { Item: number }
  | { Outfit: number }
  | { Expression: number };
export const SIZE = 280;
/** Long enough for hair to hang, and before they blink. So many steps of it
 *  are done in one frame. */
const POSE = [1.4, 1 / 60] as const;
const STEPS = 12;
/** Hair is seen from behind and a little to the side: most of it is there. */
const BEHIND = 2.4;
/** In a portrait they look a little to the left, as others see it. */
const ASIDE = -0.35;
/** What takes a picture, as wide as it is high. */
export type Camera = (person: Person, view: View, size: number) => CanvasImageSource;

export class Album {
  private asked = new Set<string>();
  private there = new Map<string, CanvasImageSource>();
  private orders: [Avatar, Shot, string][] = [];
  private busy = false;
  private studio: { someone: Dressed; left: number; done: () => void; expression: string | null } | null =
    null;
  constructor(private camera: Camera | null = null) {}
  private name(avatar: Avatar, shot: Shot): string {
    return `avatar:${avatar.id}:${JSON.stringify(shot)}`;
  }
  /** What its picture is called, once there is one. */
  of(avatar: Avatar, shot: Shot): string | null {
    const name = this.name(avatar, shot);
    return this.there.has(name) ? name : null;
  }
  picture(name: string): Picture | null {
    const image = this.there.get(name);
    return image ? { image, size: [SIZE, SIZE] } : null;
  }
  /** Have all pictures of these avatars, and those of everything this one can
   *  have on. */
  stock(avatars: Avatar[], chosen: Avatar): void {
    const { wardrobe, face } = chosen.folder;
    const own: Shot[] = [
      ...outfits(chosen.folder).map((_, Outfit) => ({ Outfit })),
      // Colors have swatches.
      ...wardrobe.flatMap(({ kind }, Item) => (kind === "color" ? [] : [{ Item }])),
      ...face.expressions.map((_, Expression) => ({ Expression })),
    ];
    for (const avatar of avatars) this.want(avatar, "Avatar");
    for (const shot of own) this.want(chosen, shot);
  }
  /** Have this picture, soon. */
  want(avatar: Avatar, shot: Shot): void {
    const name = this.name(avatar, shot);
    if (!this.camera || this.asked.has(name)) return;
    this.asked.add(name);
    this.orders.push([avatar, shot, name]);
  }
  /** Go on taking them. */
  step(): void {
    if (!this.camera) return;
    const next = this.busy ? undefined : this.orders.shift();
    if (next) {
      this.busy = true;
      this.take(this.camera, ...next)
        .catch((e) => console.error(`a picture of ${next[0].folder.name}:`, e))
        .finally(() => (this.busy = false));
    }
    // A little in each frame, so that none is late.
    const { studio } = this;
    if (!studio) return;
    for (let i = 0; i < STEPS && studio.left > 0; i++, studio.left--)
      studio.someone.step(shown(studio.expression), POSE[1]);
    if (studio.left > 0) return;
    this.studio = null;
    studio.done();
  }
  private async take(camera: Camera, avatar: Avatar, shot: Shot, name: string): Promise<void> {
    const { folder } = avatar;
    const { wardrobe } = folder;
    let worn = outfit(folder);
    const item = typeof shot === "object" && "Item" in shot ? shot.Item : null;
    const face = typeof shot === "object" && "Expression" in shot ? shot.Expression : null;
    const portrait = typeof shot === "object" && "Portrait" in shot;
    if (portrait) worn = settle(folder, shot.Portrait);
    if (typeof shot === "object" && "Outfit" in shot)
      worn = change(folder, worn, outfits(folder)[shot.Outfit]!);
    if (item !== null) {
      const { id, kind, outfit } = wardrobe[item]!;
      // Clothes are seen alone, and what changes an outfit on that.
      worn = change(folder, worn, (kind === "toggle" && outfit) || null);
      worn = toggle(folder, worn.filter((w) => w !== id), id);
    }
    const expression = face === null ? null : folder.face.expressions[face]!.id;
    const someone = await Dressed.of(avatar, worn, 1);
    await new Promise<void>((done) => {
      this.studio = { someone, left: Math.floor(POSE[0] / POSE[1]), done, expression };
    });
    const f = someone.figure;
    let frame = Frame.whole(f);
    if (portrait) frame = Frame.portrait(f);
    else if (face !== null) frame = Frame.face(f);
    else if (item !== null && wardrobe[item]!.model != null) {
      // Its model comes right after the body's, and those of what is worn and
      // earlier in the wardrobe.
      const models = seen(folder, worn).filter((i) => i.model != null);
      const at = models.findIndex((i) => i.id === wardrobe[item]!.id);
      if (at < 0) throw new Error("something covers it");
      frame = Frame.item(f, at + 1);
    }
    const hair = item !== null && wardrobe[item]!.kind === "hair";
    const turned = portrait ? ASIDE : hair ? BEHIND : 0;
    const person = { worn: someone.frame(), pose: HERE };
    this.there.set(name, camera(person, frame.view(1, turned), SIZE));
  }
}
