//! src/avatar/folder.rs: avatar.json, which says what everything in an
//! avatar's folder is. docs/AVATARS.md explains it. It is checked as far as
//! what follows relies on it; the desktop's Veron says more of what is wrong.
import type { Point } from "../ui/geom.ts";

export const FORMAT = 1;
export const FILE = "avatar.json";
export const LARGEST = 24 << 20;

export interface Folder {
  format: number;
  name: string;
  model: string;
  eyes: Point;
  skeleton: Skeleton;
  looks: Record<string, Look>;
  face: Face;
  springs: Spring[];
  shape: Capsule[];
  wardrobe: Item[];
}
export interface Skeleton {
  hips?: string;
  spine: string[];
  chest?: string;
  neck?: string;
  head: string;
  eyes: string[];
  left: Limbs;
  right: Limbs;
  tail: string[];
}
export interface Limbs {
  shoulder?: string;
  upper_arm?: string;
  lower_arm?: string;
  hand?: string;
  fingers: Record<(typeof FINGERS)[number], string[]>;
  upper_leg?: string;
  lower_leg?: string;
  foot?: string;
}
export const FINGERS = ["thumb", "index", "middle", "ring", "little"] as const;
export const STYLES = ["plain", "toon", "glow", "fuzzy", "shiny"] as const;
export interface Look {
  picture?: string;
  color: Point;
  look: (typeof STYLES)[number];
  solid: number;
  holes: boolean;
  thin: boolean;
}
export interface Change {
  morphs: Record<string, number>;
  turns: Record<string, Point>;
}
export interface Expression extends Change {
  id: string;
  name: string;
  covers: ("mouth" | "blink")[];
}
export interface Face {
  mouth: { open: Change; wide: Change; round: Change };
  blink: { left: Change; right: Change };
  expressions: Expression[];
}
export interface Spring {
  name: string;
  bones: string[];
  end: number;
  stiffness: number;
  drag: number;
  gravity: number;
  radius: number | [number, number];
  limit: number;
  /** Bones that it turns with, and how much, as a skirt does with the legs. */
  follows: Record<string, number>;
}
export interface Capsule {
  bone: string;
  from: Point;
  to: Point;
  radius: number;
}
export type Sort = "color" | "hair" | "clothes" | "accessory" | "toggle";
export interface Item {
  id: string;
  name: string;
  kind: Sort;
  /** What a color looks like in the list, which has no picture of it. */
  swatch?: Point;
  /** The outfit it belongs to, by its name. */
  outfit?: string;
  on: boolean;
  slot?: string;
  model?: string;
  looks: Record<string, Look>;
  morphs: Record<string, number>;
  springs: Spring[];
  shape: Capsule[];
  /** By the body's materials, pictures that are black where it hides them. */
  hides: Record<string, string>;
  /** Items that are not seen while it is on. */
  covers: string[];
  /** How far fingers are curled round something, whatever theirs do. */
  grip: { left?: number[]; right?: number[] };
}
type Raw = Record<string, unknown>;
const raw = (v: unknown): Raw => (v && typeof v === "object" ? (v as Raw) : {});
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const each = <T>(v: unknown, of: (v: unknown) => T): Record<string, T> =>
  Object.fromEntries(Object.entries(raw(v)).map(([k, v]) => [k, of(v)]));
/** A file right inside the folder: nothing else is an avatar's to name. */
export const isFile = (name: unknown): name is string =>
  typeof name === "string" && /^(?!\.)[A-Za-z0-9._ -]{1,64}$/.test(name);

const look = (v: unknown): Look => ({
  color: [1, 1, 1],
  look: "plain",
  solid: 1,
  holes: false,
  thin: false,
  ...(raw(v) as Partial<Look>),
});
const moves = (v: unknown): Change => ({ morphs: {}, turns: {}, ...raw(v) });
const spring = (v: unknown): Spring => ({ name: "", gravity: 0, follows: {}, ...raw(v) }) as Spring;
const limbs = (v: unknown): Limbs => {
  const fingers = raw(raw(v).fingers);
  const all = FINGERS.map((name) => [name, list(fingers[name])]);
  return { ...raw(v), fingers: Object.fromEntries(all) };
};
/** avatar.json with everything it leaves out as it is then. */
export function read(text: string): Folder {
  const json = raw(JSON.parse(text));
  if (json.format !== FORMAT) throw new Error(`format is ${json.format}, not ${FORMAT}`);
  const [bones, face] = [raw(json.skeleton), raw(json.face)];
  const [mouth, blink] = [raw(face.mouth), raw(face.blink)];
  const folder = {
    ...json,
    name: String(json.name ?? ""),
    skeleton: {
      ...bones,
      spine: list(bones.spine),
      eyes: list(bones.eyes),
      tail: list(bones.tail),
      left: limbs(bones.left),
      right: limbs(bones.right),
    },
    looks: each(json.looks, look),
    face: {
      mouth: { open: moves(mouth.open), wide: moves(mouth.wide), round: moves(mouth.round) },
      blink: { left: moves(blink.left), right: moves(blink.right) },
      expressions: list(face.expressions).map((e) => ({ covers: [], ...moves(e) })),
    },
    springs: list(json.springs).map(spring),
    shape: list(json.shape),
    wardrobe: list(json.wardrobe).map((v) => {
      const item = raw(v);
      return {
        on: false,
        ...item,
        looks: each(item.looks, look),
        morphs: raw(item.morphs),
        springs: list(item.springs).map(spring),
        shape: list(item.shape),
        hides: raw(item.hides),
        covers: list(item.covers),
        grip: raw(item.grip),
      };
    }),
  } as unknown as Folder;
  const [, up] = folder.eyes;
  if (!folder.name.trim()) throw new Error("it has no name");
  if (!(up >= 0.05 && up < 4)) throw new Error(`eyes are ${up} m up`);
  for (const file of needs(folder, folder.wardrobe.map((i) => i.id)))
    if (!isFile(file)) throw new Error(`${file} is not a file in the folder`);
  return folder;
}
/** The files that someone who has this on needs. */
export function needs(folder: Folder, worn: string[]): string[] {
  const items = folder.wardrobe.filter((i) => worn.includes(i.id));
  const looks = [folder.looks, ...items.map((i) => i.looks)].flatMap((l) => Object.values(l));
  const pictures = [...looks.map((l) => l.picture), ...items.flatMap((i) => Object.values(i.hides))];
  const files = [FILE, folder.model, ...items.map((i) => i.model), ...pictures];
  return [...new Set(files.filter((f) => f != null))].sort();
}
/** The items of `worn` that are to be seen, as nothing covers them. */
export function seen({ wardrobe }: Folder, worn: string[]): Item[] {
  const items = wardrobe.filter((i) => worn.includes(i.id));
  return items.filter((i) => !items.some((o) => o.covers.includes(i.id)));
}
/** Its outfits, in the order they are first named. */
export const outfits = ({ wardrobe }: Folder): string[] => [
  ...new Set(wardrobe.flatMap((i) => i.outfit ?? [])),
];
/** Whether it is clothing of this outfit. */
const isOf = (i: Item, outfit: string) => i.kind === "clothes" && i.outfit === outfit;
/** How many clothes of this outfit are on. */
export const count = ({ wardrobe }: Folder, worn: string[], outfit: string): number =>
  wardrobe.filter((i) => isOf(i, outfit) && worn.includes(i.id)).length;
/** Take all clothes off, then put on those of this outfit, if any. The rest
 *  stays as it is. */
export function change(folder: Folder, worn: string[], outfit: string | null): string[] {
  const { wardrobe } = folder;
  const clothes = wardrobe.filter((i) => i.kind === "clothes");
  const rest = worn.filter((id) => !clothes.some((i) => i.id === id));
  const wanted = clothes.filter((i) => outfit !== null && isOf(i, outfit));
  return settle(folder, [...rest, ...wanted.map((i) => i.id)]);
}
/** Take the clothes of this outfit off. */
export const without = (folder: Folder, worn: string[], outfit: string): string[] =>
  settle(
    folder,
    worn.filter((id) => !folder.wardrobe.some((i) => i.id === id && isOf(i, outfit))),
  );
/** Items that share this take each other's place. */
const place = (i: Item) => (ALWAYS.includes(i.kind) ? i.kind : (i.slot ?? null));
/** Of each of these one is always on, if there are any. */
const ALWAYS: Sort[] = ["color", "hair"];
/** What of `worn` there is, with one of each place, and a color and hair. */
export function settle({ wardrobe }: Folder, worn: string[]): string[] {
  const taken = new Set<string>();
  const on = wardrobe.filter((i) => {
    const at = place(i);
    if (!worn.includes(i.id) || (at !== null && taken.has(at))) return false;
    if (at !== null) taken.add(at);
    return true;
  });
  for (const kind of ALWAYS) {
    const first = wardrobe.find((i) => i.kind === kind);
    if (!taken.has(kind) && first) on.push(first);
  }
  return on.map((i) => i.id);
}
/** What is on at first. */
export const outfit = (folder: Folder): string[] =>
  settle(folder, folder.wardrobe.filter((i) => i.on).map((i) => i.id));
/** Put this on, or take it off. */
export function toggle(folder: Folder, worn: string[], id: string): string[] {
  const of = (id: string) => folder.wardrobe.find((i) => i.id === id);
  const item = of(id);
  if (!item) return worn;
  const at = place(item);
  const out = worn.filter((w) => {
    const other = of(w);
    return w !== id && !(other && at !== null && place(other) === at);
  });
  if (!worn.includes(id)) out.push(id);
  return settle(folder, out);
}
