//! What of a lobby runs where the browser plays its sound: the microphone on
//! its way out, and what comes in on its way to being heard. stream.ts and
//! voice.ts have the page's side of it.
import { Due } from "./due.ts";
import { Track } from "./track.ts";

/** What TypeScript does not know is there. */
declare const currentTime: number;
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}
declare function registerProcessor(name: string, processor: unknown): void;

/** Every packet of the microphone's is this many samples: 20 ms. */
const PACKET = 960;
/** How loud it is, is told once in this many blocks. */
const OFTEN = 6;
/** Someone whose microphone was off counts on from another time, which is then
 *  off by more than this, in microseconds. */
const ANEW = 300_000;

/** `after` is for the film, whose pictures are due as well. */
export type Film = { stamp: number; samples: Float32Array<ArrayBuffer>[]; after: number };
/** When it was said within `all`, by a clock of theirs, and for how long it
 *  was held back. */
export type Said = { time: number; all: number; held: number; samples: Float32Array<ArrayBuffer> };

const now = () => Math.round(currentTime * 1e6);

class Microphone extends AudioWorkletProcessor {
  private part = new Float32Array(PACKET);
  private at = 0;
  process([heard]: Float32Array[][]): boolean {
    for (const v of heard?.[0] ?? []) {
      this.part[this.at++] = v;
      if (this.at < PACKET) continue;
      this.port.postMessage(this.part, [this.part.buffer]);
      [this.part, this.at] = [new Float32Array(PACKET), 0];
    }
    return true;
  }
}
/** The film's sound. The page is told when each part of it came. */
class Player extends AudioWorkletProcessor {
  private track = new Track(2);
  private after: number | null = null;
  constructor() {
    super();
    this.port.onmessage = ({ data }: { data: Film }) => {
      this.after = data.after;
      this.track.hear(data.stamp, data.samples);
      this.port.postMessage([now(), data.stamp]);
    };
  }
  process(_: unknown, [out]: Float32Array[][]): boolean {
    if (this.after !== null && out?.length === 2) this.track.play(now() - this.after, out);
    return true;
  }
}
/** Someone else's voice. The page is told how loud it is. */
class Speaker extends AudioWorkletProcessor {
  private track = new Track(1);
  private due: Due | null = null;
  private power = 0;
  private blocks = 0;
  /** They have left. */
  private gone = false;
  constructor() {
    super();
    this.port.onmessage = ({ data }: { data: Said | null }) => {
      if (data) this.hear(data);
      else this.gone = true;
    };
  }
  private hear({ time, all, held, samples }: Said): void {
    // They count only so far, and then again from the beginning.
    const about = this.due?.stamp(now()) ?? 0;
    const turn = (v: number) => ((v % all) + all) % all;
    const stamp = about + turn(time - about + all / 2) - all / 2;
    // What was held back until it was sure to be a voice has not been on its
    // way for longer.
    const there = now() - held;
    if (!this.due || Math.abs(this.due.stamp(there) - stamp) > ANEW) this.due = new Due();
    this.due.came(there, stamp);
    this.track.hear(stamp, [samples]);
  }
  process(_: unknown, [out]: Float32Array[][]): boolean {
    if (this.gone) return false;
    if (!this.due || !out?.length || !this.track.play(this.due.stamp(now()), out)) return true;
    for (const v of out[0]!) this.power += v * v;
    if (++this.blocks === OFTEN) {
      this.port.postMessage(Math.sqrt(this.power / (OFTEN * out[0]!.length)));
      [this.power, this.blocks] = [0, 0];
    }
    return true;
  }
}
registerProcessor("microphone", Microphone);
registerProcessor("player", Player);
registerProcessor("speaker", Speaker);
