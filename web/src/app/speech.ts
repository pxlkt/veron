//! src/lobby/voice/mic.rs: what the microphone hears, on its way out: without
//! the noise, about as loud for everyone, and only while someone speaks. The
//! filter is RNNoise, as it is there, which also says how sure it is that it
//! hears a voice. Typing and fans are loud, but no voice.
import wasm from "@jitsi/rnnoise-wasm/dist/rnnoise.wasm?url";

/** The filter takes 10 ms at a time, as whole numbers of 16 bits. */
const FRAME = 480;
const FULL = 32768;
/** This sure that it is a voice, for this many frames, and it is let out. */
const SURE = 0.75;
const ONSET = 3;
/** Speech goes on while it is this sure, and for this many frames after. */
const LIKELY = 0.35;
const HOLD = 40;
/** So many packets that came before are let out as well: words begin
 *  quietly. */
const LEAD = 6;
/** How loud a voice is to be, how much louder it may be made, and how much of
 *  the way there it gets each frame. */
const LEVEL = 0.08;
const GAINS = [0.4, 10] as const;
const FOLLOW = 0.015;

/** How loud these samples are. */
export function loud(samples: Float32Array): number {
  return Math.sqrt(samples.reduce((sum, v) => sum + v * v, 0) / Math.max(samples.length, 1));
}
/** What of the module is used here, by the names it has there. */
interface Exports {
  c: WebAssembly.Memory;
  /** Has it begin. */
  d(): void;
  /** `rnnoise_create`, `malloc` and `rnnoise_process_frame`. */
  f(model: number): number;
  g(bytes: number): number;
  j(state: number, out: number, heard: number): number;
}
type Samples = Float32Array<ArrayBuffer>;

/** Hears packets of 20 ms, and lets them through while someone speaks. */
export class Speech {
  private state: number;
  private at: number;
  private lead: Samples[] = [];
  private onset = 0;
  private hold = 0;
  private gain = 1;
  private constructor(private rnn: Exports) {
    rnn.d();
    this.state = rnn.f(0);
    this.at = rnn.g(FRAME * 4);
  }
  static async open(): Promise<Speech> {
    const file = await fetch(wasm);
    if (!file.ok) throw new Error("the microphone's filter did not load");
    return Speech.of(await file.arrayBuffer());
  }
  static async of(file: ArrayBuffer): Promise<Speech> {
    let memory: WebAssembly.Memory;
    const { instance } = await WebAssembly.instantiate(file, {
      // It has all the memory it needs from the beginning.
      a: {
        a: () => 0,
        b: (to: number, from: number, bytes: number) =>
          new Uint8Array(memory.buffer).copyWithin(to, from, from + bytes),
      },
    });
    const rnn = instance.exports as unknown as Exports;
    memory = rnn.c;
    return new Speech(rnn);
  }
  /** What there is to say, now that this was heard as well. */
  pass(packet: Samples): Samples[] {
    const clean = new Float32Array(packet.length);
    // Speech that ends or begins within a packet has all of it.
    let speaks = this.hold > 0;
    for (let i = 0; i < packet.length; i += FRAME) {
      const sure = this.filter(packet.subarray(i, i + FRAME), clean.subarray(i, i + FRAME));
      if (this.hold > 0) this.hold = sure > LIKELY ? HOLD : this.hold - 1;
      else {
        this.onset = sure > SURE ? this.onset + 1 : 0;
        if (this.onset >= ONSET) [this.onset, this.hold, speaks] = [0, HOLD, true];
      }
    }
    this.lead.push(clean);
    if (speaks) return this.lead.splice(0);
    if (this.lead.length > LEAD) this.lead.shift();
    return [];
  }
  /** One frame without its noise, and how sure it is that this is a voice. */
  private filter(heard: Float32Array, out: Float32Array): number {
    const { rnn, at } = this;
    const frame = new Float32Array(rnn.c.buffer, at, FRAME);
    for (let i = 0; i < FRAME; i++) frame[i] = heard[i]! * FULL;
    const sure = rnn.j(this.state, at, at);
    for (let i = 0; i < FRAME; i++) out[i] = frame[i]! / FULL;
    const level = loud(out);
    if (sure > SURE && level > 1e-4) {
      const wanted = Math.min(Math.max(LEVEL / level, GAINS[0]), GAINS[1]);
      this.gain += (wanted - this.gain) * FOLLOW;
    }
    // Bent rather than cut where it is too loud.
    for (let i = 0; i < FRAME; i++) out[i] = Math.tanh(out[i]! * this.gain * 0.9);
    return sure;
  }
}
