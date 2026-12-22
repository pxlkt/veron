//! src/avatar/mod.rs: what people look like. An avatar is a folder with
//! avatar.json in it, a body and what it wears; docs/AVATARS.md is for whoever
//! makes one. `closet` has the ones there are, `rig` is one as it is dressed,
//! and `figure` moves it.
import tworpian from "../../../assets/avatars/tworpian/avatar.json";
import { FILE, type Folder, LARGEST, isFile, needs, read, seen } from "./folder.ts";
import type { Model } from "./model.ts";

/** The files of an avatar, by name, each with the SHA-256 of what is in it. */
export type Parts = Record<string, string>;
/** How someone looks. Without an avatar they are a Tworpian, and without
 *  anything a grey one. */
export interface Look {
  parts: Parts;
  worn: string[];
  /** The expression they have chosen, by its id. */
  expression: string | null;
}
export const PLAIN: Look = { parts: {}, worn: [], expression: null };
/** More files than this no avatar has. */
const FILES = 256;
export type Bytes = Uint8Array<ArrayBuffer>;
/** Gets the file with this sum from wherever it is. */
export type Fetch = (sum: string) => Promise<Bytes>;
export const sameParts = (a: Parts, b: Parts): boolean => {
  const names = Object.keys(a);
  return names.length === Object.keys(b).length && names.every((n) => a[n] === b[n]);
};
export async function sum(bytes: Bytes): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return [...digest].map((b) => b.toString(16).padStart(2, "0")).join("");
}
/** Pictures larger than this are made smaller. */
const PICTURE = 2048;

/** Models are read aside, so that nothing stands still meanwhile. */
class Reader {
  private worker = new Worker(new URL("./reader.ts", import.meta.url), { type: "module" });
  private waiting = new Map<number, (answer: Answer) => void>();
  private count = 0;
  constructor() {
    this.worker.onmessage = ({ data }: MessageEvent<Answer>) => {
      this.waiting.get(data.id)?.(data);
      this.waiting.delete(data.id);
    };
  }
  async read(bytes: Bytes): Promise<Model> {
    const id = this.count++;
    const answer = await new Promise<Answer>((done) => {
      this.waiting.set(id, done);
      this.worker.postMessage({ id, bytes });
    });
    if (!answer.model) throw new Error(answer.trouble);
    return answer.model;
  }
}
export interface Answer {
  id: number;
  model?: Model;
  trouble?: string;
}
let reader: Reader | null = null;

/** Keeps what was got once, but not what went wrong. */
function once<T>(known: Map<string, Promise<T>>, name: string, get: () => Promise<T>): Promise<T> {
  let got = known.get(name);
  if (!got) {
    got = get();
    known.set(name, got);
    got.catch(() => known.delete(name));
  }
  return got;
}
const load = (bytes: Bytes): Promise<Model> => (reader ??= new Reader()).read(bytes);
const known = new Map<string, Promise<Model>>();
/** What is in people's hands while they use the taskbar. */
export const controllers = (): Promise<Model> =>
  once(known, "", async () => {
    const file = await fetch(new URL("../../../assets/controllers.glb", import.meta.url));
    if (!file.ok) throw new Error("the controllers did not load");
    return load(new Uint8Array(await file.arrayBuffer()));
  });
/** One avatar, with those of its files that have been needed so far. */
export class Avatar {
  private got = new Map<string, Promise<Bytes>>();
  private read = new Map<string, Promise<Model>>();
  private seen = new Map<string, Promise<ImageBitmap>>();
  /** The same for the same files, wherever they are. */
  readonly id: string;
  private constructor(
    /** What it is called here. Nothing is the Tworpian. */
    readonly key: string,
    readonly folder: Folder,
    readonly parts: Parts,
    private fetch: (name: string) => Promise<Bytes>,
    /** Its files are the lobby's, and need not be brought there. */
    readonly theirs = false,
  ) {
    const all = Object.entries(parts).map((part) => part.join(" "));
    this.id = all.sort().join();
  }
  /** What everyone is who has chosen nothing, in any of its colors. It is never
   *  sent. */
  static readonly tworpian = new Avatar("", read(JSON.stringify(tworpian)), {}, async (name) => {
    const model = name.replace(/\.glb$/, "");
    const file = await fetch(new URL(`../../../assets/avatars/tworpian/${model}.glb`, import.meta.url));
    if (!file.ok) throw new Error(`the Tworpian's ${model} did not load`);
    return new Uint8Array(await file.arrayBuffer());
  });
  /** From the files of a folder. */
  static async open(files: File[]): Promise<Avatar> {
    // The files of folders in it have the same names, maybe.
    const deep = (f: File) => f.webkitRelativePath.split("/").length;
    const own = new Map(files.filter((f) => deep(f) <= 2).map((f) => [f.name, f]));
    const get = async (name: string): Promise<Bytes> => {
      const file = own.get(name);
      if (!file) throw new Error(`${name} is not there`);
      if (file.size > LARGEST) throw new Error(`${name} is over ${LARGEST >> 20} MB`);
      return new Uint8Array(await file.arrayBuffer());
    };
    const folder = read(new TextDecoder().decode(await get(FILE)));
    const names = needs(folder, folder.wardrobe.map((i) => i.id));
    if (names.length > FILES) throw new Error(`it has more than ${FILES} files`);
    const parts: Parts = {};
    for (const name of names) parts[name] = await sum(await get(name));
    return new Avatar(parts[FILE]!, folder, parts, get);
  }
  /** Someone else's, whose files come as they are needed. */
  static async of(parts: Parts, fetch: Fetch, key = ""): Promise<Avatar> {
    const get = async (name: string) => {
      const sum = parts[name];
      if (!isFile(name) || !sum) throw new Error(`${name} is not there`);
      return fetch(sum);
    };
    const folder = read(new TextDecoder().decode(await get(FILE)));
    return new Avatar(key, folder, parts, get, true);
  }
  get(name: string): Promise<Bytes> {
    return once(this.got, name, () => this.fetch(name));
  }
  /** The body's model and those that are worn. */
  async models(worn: string[]): Promise<Map<string, Model>> {
    const items = seen(this.folder, worn);
    const names = [this.folder.model, ...items.flatMap((i) => i.model ?? [])];
    const all = names.map(async (name): Promise<[string, Model]> => {
      const model = once(this.read, name, async () =>
        load(await this.get(name)),
      );
      return [name, await model];
    });
    return new Map(await Promise.all(all));
  }
  /** One of its pictures. */
  picture(name: string): Promise<ImageBitmap> {
    return once(this.seen, name, async () => {
      const file = new Blob([await this.get(name)]);
      const plain: ImageBitmapOptions = { premultiplyAlpha: "none", colorSpaceConversion: "none" };
      const image = await createImageBitmap(file, plain);
      const most = Math.max(image.width, image.height);
      if (most <= PICTURE) return image;
      const to = (v: number) => Math.max(Math.floor((v * PICTURE) / most), 1);
      const size = { resizeWidth: to(image.width), resizeHeight: to(image.height) };
      image.close();
      return createImageBitmap(file, { ...plain, ...size });
    });
  }
}
