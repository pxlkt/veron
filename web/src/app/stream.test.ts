//! What a browser does that cannot decode as fast as pictures come.
import { afterEach, expect, test } from "bun:test";
import { Stream } from "./stream.ts";
import type { FromGuest } from "./wire.ts";

let now = 0;
/** What the decoder at work still has to do. */
let todo: { at: number; run: () => void }[] = [];
const real = { now: performance.now, VideoDecoder: globalThis.VideoDecoder };
const quiet = console.warn;
afterEach(() => {
  performance.now = real.now;
  console.warn = quiet;
  globalThis.VideoDecoder = real.VideoDecoder;
});
/** How long each picture takes to decode, when the page is held up for how
 *  long, and when a decoder is of no use, all in milliseconds. */
type How = { takes: number; stuck?: [number, number]; broken?: boolean };
/** Pictures 60 times a second for 20 seconds. Gives how late each was that was
 *  shown, in milliseconds, what the host was told, and the last stamp. */
function watch({ takes, stuck = [0, 0], broken }: How) {
  [now, todo] = [0, []];
  performance.now = () => now;
  if (broken) console.warn = () => {};
  let free = 0;
  globalThis.VideoDecoder = class {
    state = "unconfigured";
    constructor(private to: VideoDecoderInit) {}
    configure() {
      this.state = "configured";
      if (broken)
        todo.push({
          at: now + 1,
          run: () => {
            this.state = "closed";
            this.to.error(new DOMException("no"));
          },
        });
    }
    decode({ timestamp }: { timestamp: number }) {
      free = Math.max(free, now) + takes;
      const frame = { timestamp, close() {} } as VideoFrame;
      todo.push({ at: free, run: () => this.state === "configured" && this.to.output(frame) });
    }
    close() {
      this.state = "closed";
    }
  } as unknown as typeof VideoDecoder;
  globalThis.EncodedVideoChunk = class {
    timestamp: number;
    constructor({ timestamp }: EncodedVideoChunkInit) {
      this.timestamp = timestamp;
    }
  } as unknown as typeof EncodedVideoChunk;
  let [asked, whole, lost, seen] = [true, -Infinity, 0, 0];
  const say = (what: FromGuest) => {
    if (typeof what === "object" && "seen" in what) seen = what.seen;
    if (what !== "lost") return;
    asked = true;
    lost++;
  };
  const gain = { gain: { value: 1 }, connect() {} };
  const context = { createGain: () => gain, destination: null } as unknown as AudioContext;
  const stream = new Stream(context, new Promise(() => {}), say);
  const config = () => stream.take({ config: new Uint8Array(8), size: [1920, 1080] });
  config();
  const late: number[] = [];
  let [last, stamp] = [-1, 0];
  for (let i = 0; now < 20_000; now++) {
    if (now === stuck[0]) now += stuck[1];
    // On its way for 20 ms, and at most one a second is whole. What came is
    // told before what was decoded.
    while ((i * 1000) / 60 + 20 <= now) {
      stamp = Math.round((i++ * 1e6) / 60);
      const stands = asked && now - whole >= 1000;
      if (stands) [asked, whole] = [false, now];
      stream.take({ picture: new Uint8Array(1), whole: stands, stamp });
    }
    const done = todo.filter((v) => v.at <= now);
    todo = todo.filter((v) => v.at > now);
    for (const { run } of done) run();
    if (now % 16) continue;
    const shown = stream.picture()?.timestamp ?? last;
    if (shown !== last) late.push(now - shown / 1000);
    last = shown;
  }
  // The host's window has another size now, and no more comes.
  config();
  now += 1000;
  stream.advance();
  return { late, lost, seen, stamp };
}
test("all are shown, and soon", () => {
  const { late, lost } = watch({ takes: 8 });
  expect(late.length).toBeGreaterThan(1150);
  expect(Math.max(...late.slice(60))).toBeLessThan(60);
  expect(lost).toBe(0);
});
test("who decodes too slowly catches up", () => {
  for (const takes of [20, 33, 60]) {
    const { late, lost } = watch({ takes });
    // The first second is for the decoder to begin. Later on it has 150 ms of
    // pictures at most, and those are shown until a whole one comes.
    const most = 20 + 150 + (150 / 16) * takes + 32;
    expect(Math.max(...late.slice(late.length / 2))).toBeLessThan(most);
    expect(Math.min(...late.slice(-40))).toBeLessThan(20 + 50 + takes + 32);
    expect(lost).toBeGreaterThan(5);
  }
});
test("a page that was held up does not blame the decoder", () => {
  const { late, lost } = watch({ takes: 4, stuck: [5000, 400] });
  expect(lost).toBe(0);
  expect(late.length).toBeGreaterThan(1130);
});
test("the host hears what came, whatever became of it", () => {
  // It sends no more until it has.
  for (const how of [{ takes: 8 }, { takes: 60 }, { takes: 8, broken: true }]) {
    const { seen, stamp } = watch(how);
    expect(seen).toBe(stamp);
  }
});
test("a decoder that never works does not ask forever", () => {
  expect(watch({ takes: 8, broken: true }).lost).toBe(5);
});
