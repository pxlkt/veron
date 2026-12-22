//! The meshes of rooms as src/environment/world/bake.rs packs them.
import { ask } from "./materials.ts";

/** Unpacked, unless whoever served it has seen to that. */
export async function meshFile(url: string, magic: number): Promise<ArrayBuffer> {
  const file = await (await ask(url)).arrayBuffer();
  if (new DataView(file).getUint32(0) === magic) return file;
  return new Response(new Blob([file]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
}

type Numbers =
  | Float32Array<ArrayBuffer>
  | Int16Array<ArrayBuffer>
  | Uint16Array<ArrayBuffer>
  | Uint32Array<ArrayBuffer>
  | Int8Array<ArrayBuffer>
  | Uint8Array<ArrayBuffer>;

/** Reads what `each` there writes, one stream after another from `at` on: one
 *  number of every vertex after the other, as how far it is from the one
 *  before, and of all of them the lowest bytes first. */
export function weaver(file: ArrayBuffer, at: number) {
  const bytes = new Uint8Array(file);
  return <T extends Numbers>(out: T, wide: number, unit = 1): T => {
    const each = unit > 1 ? 4 : out.BYTES_PER_ELEMENT;
    const count = out.length / wide;
    for (let part = 0; part < wide; part++, at += count * each) {
      let last = 0;
      for (let i = 0; i < count; i++) {
        let step = 0;
        for (let b = 0; b < each; b++) step |= bytes[at + b * count + i]! << (8 * b);
        last = (last + ((step >>> 1) ^ -(step & 1))) | 0;
        out[i * wide + part] = last / unit;
      }
    }
    return out;
  };
}
