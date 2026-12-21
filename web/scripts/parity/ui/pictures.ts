//! Letters and pictures, compared in a browser. The pictures are left in
//! web/parity/ui, Rust's on the left.
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Pair } from "../../../src/ui/geom.ts";
import type * as talk from "../../../src/ui/shell/talk.ts";
import { browse } from "./browser.ts";
import type { Drawn, SetLine } from "./page.ts";
import { type Pixels, beside } from "./png.ts";

const ROOT = resolve(import.meta.dir, "../../../..");
const GENERATED = join(ROOT, "web/generated/ui");
const OUT = join(ROOT, "web/parity/ui");
/** Letters keep to a pixel of the surface, of which there are 1.68 in one here.
 *  Where one would be right between two, Rust may take the other. */
const PLACE = 0.6;
/** How far a paragraph's width and height may be apart. */
const ROOM: Pair = [2, 1];
/** The font has none of these. What does depends on the machine, so they are
 *  told of and do not count. */
const OTHERS = /[\u25a0-\u27bf\u3000-\u9fff]|\p{Emoji_Presentation}/u;
/** Cairo hints letters, which has them up to a pixel taller, and a browser
 *  does not. So a pixel is off if it is not between those about its place in
 *  the other picture, give or take this much, and this many may be. */
const [PLAIN, MOST] = [0.15, 0.012];

const read = (file: string) => JSON.parse(readFileSync(join(GENERATED, file), "utf8"));

export async function pictures(): Promise<boolean> {
  const built = await Bun.build({
    entrypoints: [join(import.meta.dir, "page.ts")],
    target: "browser",
  });
  const script = await built.outputs[0]!.text();
  const drawn = new Map<number, Uint8Array>();
  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(request) {
      const path = decodeURIComponent(new URL(request.url).pathname);
      const page = `<!doctype html><script type="module" src="/page.js"></script>`;
      if (path === "/") return new Response(page, { headers: { "content-type": "text/html" } });
      if (path === "/page.js")
        return new Response(script, { headers: { "content-type": "text/javascript" } });
      if (path.startsWith("/drawn/")) {
        drawn.set(Number(path.slice(7)), await request.bytes());
        return new Response();
      }
      if (path.startsWith("/generated/")) return new Response(Bun.file(join(ROOT, "web", path)));
      if (/^\/(assets|thumbnails)\//.test(path)) return new Response(Bun.file(join(ROOT, path)));
      return new Response(null, { status: 404 });
    },
  });
  const browser = await browse(server.url.href);
  try {
    const letters = lines(await browser.run("lines()"));
    const rooms = measures(await browser.run("measures()"));
    const all = read("pictures.json") as Drawn[];
    rmSync(OUT, { recursive: true, force: true });
    mkdirSync(OUT, { recursive: true });
    let [sum, worst, furthest, bad] = [0, 0, 0, 0];
    for (const [i, picture] of all.entries()) {
      await browser.run(`drawing(${i})`);
      const { size, name, key, file } = picture;
      const rust = { size, data: new Uint8Array(readFileSync(join(GENERATED, "pictures", file))) };
      const here = { size, data: premultiplied(drawn.get(i)!) };
      const { mean, off, difference } = compare(rust, here);
      sum += mean;
      worst = Math.max(worst, mean);
      writeFileSync(join(OUT, `${name} ${key}.png`), beside([rust, here, difference]));
      furthest = Math.max(furthest, off);
      if (off <= MOST) continue;
      const others = OTHERS.test(JSON.stringify(picture.items));
      if (!others) bad += 1;
      console.log(
        `${name} ${key}: ${percent(mean)} off on average, ${percent(off)} of it plainly` +
          (others ? OTHER : ""),
      );
    }
    console.log(
      `${all.length} pictures, ${percent(sum / all.length)} off on average and ` +
        `${percent(worst)} at most, ${percent(furthest)} of one's pixels plainly at most, ` +
        `${bad} too far`,
    );
    return letters && rooms && bad === 0;
  } finally {
    await browser.close();
    await server.stop(true);
  }
}
const OTHER = " (has letters of another font)";
const percent = (v: number) => `${(v * 100).toFixed(2)}%`;
function lines(here: { baseline: number; glyphs: [string, number][] }[]): boolean {
  let [count, far, most] = [0, 0, 0];
  for (const [i, rust] of (read("texts.json") as SetLine[]).entries()) {
    const line = here[i]!;
    const places = line.glyphs.map((g) => g[1]);
    count += rust.glyphs.length;
    const off = Math.max(
      Math.abs(rust.baseline - line.baseline),
      ...rust.glyphs.map((x, k) => Math.abs(x - (places[k] ?? Infinity))),
    );
    if (Number.isFinite(off)) most = Math.max(most, off);
    if (off <= PLACE && places.length === rust.glyphs.length) continue;
    const { text, px, width, align } = rust;
    const others = OTHERS.test(text);
    if (!others) far += 1;
    console.log(
      `"${text}" at ${px} px, ${align} in ${width}: ` +
        (Number.isFinite(off) ? `${off.toFixed(2)} px off` : "not as many letters") +
        (others ? OTHER : ""),
    );
    console.log(`    Rust  ${rust.baseline} | ${rust.glyphs.map((v) => v.toFixed(1)).join(" ")}`);
    console.log(`    here  ${line.baseline} | ${places.map((v) => v.toFixed(1)).join(" ")}`);
  }
  console.log(`${here.length} lines, ${count} letters, ${most.toFixed(3)} px off at most, ${far} lines too far`);
  return far === 0;
}
function measures(here: Pair[]): boolean {
  let far = 0;
  for (const [i, [words, size]] of (read("measured.json") as [talk.Words, Pair][]).entries()) {
    const [w, h] = here[i]!;
    if (Math.abs(w - size[0]) <= ROOM[0] && Math.abs(h - size[1]) <= ROOM[1]) continue;
    const others = OTHERS.test(words.text);
    if (!others) far += 1;
    console.log(
      `"${words.text}" in ${words.width}: ${size} in Rust, ${w},${h} here${others ? OTHER : ""}`,
    );
  }
  console.log(`${here.length} paragraphs, ${far} of another size`);
  return far === 0;
}
function premultiplied(data: Uint8Array): Uint8Array {
  return data.map((v, i) => (i % 4 === 3 ? v : Math.round((v * data[i | 3]!) / 255)));
}
function compare(rust: Pixels, here: Pixels) {
  const [a, b] = [rust.data, here.data];
  const [w, h] = rust.size;
  /** How far `v` is from what `data` has about this pixel. */
  const beyond = (data: Uint8Array, at: number, k: number, v: number) => {
    const [x, y] = [at % w, Math.floor(at / w)];
    let [low, high] = [255, 0];
    for (let j = Math.max(y - 1, 0); j <= Math.min(y + 1, h - 1); j++) {
      for (let i = Math.max(x - 1, 0); i <= Math.min(x + 1, w - 1); i++) {
        const near = data[(j * w + i) * 4 + k]!;
        [low, high] = [Math.min(low, near), Math.max(high, near)];
      }
    }
    return Math.max(low - v, v - high);
  };
  let [sum, off] = [0, 0];
  const data = new Uint8Array(a.length);
  for (let at = 0; at < w * h; at++) {
    let [most, far] = [0, 0];
    for (let k = 0; k < 4; k++) {
      const [r, t] = [a[at * 4 + k]!, b[at * 4 + k]!];
      sum += Math.abs(r - t);
      most = Math.max(most, Math.abs(r - t));
      if (r !== t) far = Math.max(far, beyond(b, at, k, r), beyond(a, at, k, t));
    }
    if (far > PLAIN * 255) off += 1;
    // Brighter than it is, to be seen.
    data.set([most, most, most, 255].map((v) => Math.min(v * 4, 255)), at * 4);
  }
  const difference = { size: rust.size, data };
  return { mean: sum / a.length / 255, off: off / (w * h), difference };
}
