//! Plays the states Rust drew in the client, and compares all of it: numbers
//! here, and letters and pictures in a browser.
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Pair } from "../../src/ui/geom.ts";
import { type Gallery, use } from "../../src/ui/icons.ts";
import * as talk from "../../src/ui/shell/talk.ts";
import { type Case, play } from "./ui/play.ts";
import { type Difference, differences } from "./ui/compare.ts";
import { pictures } from "./ui/pictures.ts";

const ROOT = resolve(import.meta.dir, "../../..");
const GENERATED = join(ROOT, "web/generated/ui");
const read = (file: string) => JSON.parse(readFileSync(join(GENERATED, file), "utf8"));

/** Which files draw or decide this. */
function files(of: string): string {
  const [surface, rest = ""] = of.split(" ", 2);
  const name = rest.includes(".Page[1]")
    ? "shell/talk"
    : /^(theater|fullscreen|mini\.|window|world|glowing|amount|watching)/.test(surface!)
      ? "shell/theater"
      : surface!.startsWith("now.")
        ? "shell/now"
        : (["taskbar", "share", "activity"].find((v) => v === surface)?.replace(/^/, "shell/") ??
          { previews: "shell/share", touch: "mod", frame: "layout" }[surface!] ??
          "shell/mod");
  const [rust, here] =
    name === "layout" ? ["src/layout.rs", "layout"] : [`src/ui/${name}.rs`, name];
  return `${rust}, web/src/ui/${here}.ts`;
}
const print = (v: unknown) => JSON.stringify(v, (_, v) => (typeof v === "number" ? +v.toFixed(5) : v));

export async function parity(): Promise<boolean> {
  const index = read("index.json");
  const gallery: Gallery = {
    icon: () => null,
    art(path) {
      if (!index.art.includes(path)) return null;
      const png = readFileSync(join(ROOT, path));
      return { image: null as never, size: [png.readUInt32BE(16), png.readUInt32BE(20)] };
    },
    preview: () => null,
    loaded: 0,
  };
  use(gallery);
  // Only a browser can measure text, so Rust's measures stand in for it.
  const key = ({ text, spans, width, size, leading, mono, align, weight }: talk.Words) =>
    print([text, spans.map((s) => Object.entries(s).sort()), width.toFixed(2), size, leading, mono, align, weight]);
  const measured = new Map<string, Pair>();
  for (const [words, size] of read("measured.json") as [talk.Words, Pair][])
    measured.set(key(words), size);
  talk.measureWith((words) => {
    const size = measured.get(key(words));
    if (!size) unmeasured.push(words);
    return size ?? [0, 0];
  });
  const unmeasured: talk.Words[] = [];

  let [looks, items, count] = [0, 0, 0];
  const MOST = 12;
  /** How many are told of one place. */
  const FEW = 3;
  const seen = new Set<string>();
  const places = new Map<string, number>();
  for (const name of index.cases as string[]) {
    const one = read(`cases/${name}.json`) as Case;
    for (const look of play(one, index.twelve)) {
      looks += 1;
      for (const surface of look.rust.surfaces) items += surface.items.length;
      for (const d of differences(look.rust, look.here)) {
        count += 1;
        // The same one in many states is told of once.
        const one = `${d.at} ${typeof d.rust === "number" ? "" : print(d.rust)}`;
        const place = d.at.replace(/\[\d+\]/, "").replace(/ ["{].*/, "");
        const told = places.get(place) ?? 0;
        if (seen.has(one) || seen.size >= MOST || told >= FEW) continue;
        seen.add(one);
        places.set(place, told + 1);
        tell(`${name}, ${look.when}`, d);
      }
    }
  }
  for (const words of unmeasured.slice(0, 3))
    console.log(`Text Rust did not measure: ${print(words)}`);
  console.log(`${looks} states, ${items} items, ${count} differences`);
  return (await pictures()) && count === 0;
}
function tell(where: string, { at, rust, here }: Difference): void {
  console.log(`${where}\n  ${at}`);
  if (rust !== undefined) console.log(`    Rust  ${print(rust)}`);
  if (here !== undefined) console.log(`    here  ${print(here)}`);
  console.log(`    ${files(at)}`);
}
