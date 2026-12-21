//! Runs in a browser for `bun run parity`: sets and draws what Rust did.
import type { Pair } from "../../../src/ui/geom.ts";
import { type Picture, use } from "../../../src/ui/icons.ts";
import * as pango from "../../../src/ui/pango.ts";
import { type Align, Canvas, type Item, type Weight } from "../../../src/ui/shell/canvas.ts";
import * as talk from "../../../src/ui/shell/talk.ts";

/** A line as Pango sets it. */
export interface SetLine {
  text: string;
  width: number;
  height: number;
  px: number;
  align: Align;
  weight: Weight;
  baseline: number;
  glyphs: number[];
}
export interface Drawn {
  name: string;
  key: string;
  size: Pair;
  file: string;
  canvas: Pair;
  items: Item[];
}
const get = async (file: string) => (await fetch(`/generated/ui/${file}`)).json();
async function picture(path: string): Promise<Picture> {
  const image = await createImageBitmap(await (await fetch(path)).blob());
  return { image, size: [image.width, image.height] };
}
/** Cairo's pixels: blue first, times their opacity. */
async function icon({ file, size }: { file: string; size: Pair }): Promise<Picture> {
  const raw = new Uint8ClampedArray(await (await fetch(`/generated/ui/${file}`)).arrayBuffer());
  for (let i = 0; i < raw.length; i += 4) {
    const a = raw[i + 3]! / 255 || 1;
    const [b, g, r] = [raw[i]!, raw[i + 1]!, raw[i + 2]!];
    [raw[i], raw[i + 1], raw[i + 2]] = [r / a, g / a, b / a];
  }
  return { image: await createImageBitmap(new ImageData(raw, ...size)), size };
}
async function start(): Promise<void> {
  await pango.load("/assets/gsf.woff2", "/assets/gsc.woff2", "/assets/gsc-italic.woff2");
  const index = await get("index.json");
  const all = async (of: Iterable<[string, Promise<Picture>]>) => {
    const out = new Map<string, Picture>();
    for (const [name, picture] of of) out.set(name, await picture);
    return out;
  };
  const names: string[] = [
    ...index.environments.filter((e: { picture: boolean }) => e.picture),
    ...Object.values(await (await fetch("/generated/worlds.json")).json()),
  ].map((v) => v.name);
  const icons = await all(
    Object.entries(index.icons).map(([app, v]) => [app, icon(v as { file: string; size: Pair })]),
  );
  const art = await all(index.art.map((path: string) => [path, picture(`/${path}`)]));
  const previews = await all(names.map((n) => [n, picture(`/generated/ui/previews/${n}.png`)]));
  use({
    icon: (app) => icons.get(app) ?? null,
    art: (path) => art.get(path) ?? null,
    preview: (name) => previews.get(name) ?? null,
    loaded: 0,
  });
}
const ready = start();
Object.assign(window, {
  /** Where the letters of each line are here. */
  async lines() {
    await ready;
    return ((await get("texts.json")) as SetLine[]).map((t) => {
      const line = pango.layLine(t.text, [t.width, t.height], t.px, t.align, t.weight);
      return {
        baseline: line.baseline,
        glyphs: line.glyphs.map(([text, x]) => [text, x]),
      };
    });
  },
  /** How much room text takes here. */
  async measures() {
    await ready;
    return ((await get("measured.json")) as [talk.Words, Pair][]).map(([words]) =>
      talk.measure(words),
    );
  },
  /** Draw a picture, and hand its pixels in. */
  async drawing(i: number) {
    await ready;
    const { size, canvas, items } = ((await get("pictures.json")) as Drawn[])[i]!;
    const drawn = new Canvas(...canvas);
    drawn.items = items.map((item) => {
      if (!("Page" in item)) return item;
      const [r, { pieces, pictures, height }, down] = item.Page;
      return { Page: [r, new talk.Page(pieces, pictures, height), down] };
    });
    const c = new OffscreenCanvas(...size).getContext("2d", { willReadFrequently: true })!;
    drawn.raster(c);
    await fetch(`/drawn/${i}`, { method: "POST", body: c.getImageData(0, 0, ...size).data });
  },
});
