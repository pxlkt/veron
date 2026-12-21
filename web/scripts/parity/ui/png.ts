//! Pictures as files.
import { deflateSync } from "node:zlib";
import type { Pair } from "../../../src/ui/geom.ts";

export interface Pixels {
  size: Pair;
  /** Red, green, blue and opacity, the colors times it. */
  data: Uint8Array;
}
/** On the gray of a room at night, next to each other. */
export function beside(all: Pixels[]): Buffer {
  const GAP = 16;
  const [ROOM, ROWS] = [[58, 54, 66], Math.max(...all.map((p) => p.size[1]))];
  const width = all.reduce((sum, p) => sum + p.size[0] + GAP, -GAP);
  const stride = 1 + width * 3;
  const raw = Buffer.alloc(stride * ROWS);
  for (let y = 0; y < ROWS; y++) {
    for (let x = 0; x < width; x++) raw.set(ROOM, y * stride + 1 + x * 3);
  }
  let left = 0;
  for (const { size, data } of all) {
    for (let i = 0; i < size[0] * size[1]; i++) {
      const at = Math.floor(i / size[0]) * stride + 1 + (left + (i % size[0])) * 3;
      const rest = 1 - data[i * 4 + 3]! / 255;
      for (let k = 0; k < 3; k++) raw[at + k] = Math.min(data[i * 4 + k]! + ROOM[k]! * rest, 255);
    }
    left += size[0] + GAP;
  }
  const chunk = (type: string, body: Buffer) => {
    const out = Buffer.alloc(body.length + 12);
    out.writeUInt32BE(body.length, 0);
    out.write(type, 4, "latin1");
    body.copy(out, 8);
    out.writeUInt32BE(Bun.hash.crc32(out.subarray(4, body.length + 8)), body.length + 8);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(ROWS, 4);
  head.set([8, 2, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", head),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
