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
export const STYLES = ["plain", "toon", "glow", "fuzzy"] as const;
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
}
export interface Capsule {
  bone: string;
  from: Point;
  to: Point;
  radius: number;
}
export type Sort = "hair" | "clothes" | "accessory" | "toggle";
export interface Item {
  id: string;
  name: string;
  kind: Sort;
  on: boolean;
  slot?: string;
  model?: string;
  looks: Record<string, Look>;
  morphs: Record<string, number>;
  springs: Spring[];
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
const change = (v: unknown): Change => ({ morphs: {}, turns: {}, ...raw(v) });
const spring = (v: unknown): Spring => ({ name: "", gravity: 0, ...raw(v) }) as Spring;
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
      mouth: { open: change(mouth.open), wide: change(mouth.wide), round: change(mouth.round) },
      blink: { left: change(blink.left), right: change(blink.right) },
      expressions: list(face.expressions).map((e) => ({ covers: [], ...change(e) })),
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
  const files = [FILE, folder.model, ...items.map((i) => i.model), ...looks.map((l) => l.picture)];
  return [...new Set(files.filter((f) => f != null))].sort();
}
/** Items that share this take each other's place. */
const place = (i: Item) => (i.kind === "hair" ? "hair" : (i.slot ?? null));
/** What of `worn` there is, with one of each place, and hair. */
export function settle({ wardrobe }: Folder, worn: string[]): string[] {
  const taken = new Set<string>();
  const on = wardrobe.filter((i) => {
    const at = place(i);
    if (!worn.includes(i.id) || (at !== null && taken.has(at))) return false;
    if (at !== null) taken.add(at);
    return true;
  });
  const hair = wardrobe.find((i) => i.kind === "hair");
  if (!taken.has("hair") && hair) on.push(hair);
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
