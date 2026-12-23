//! What a room is heard to do by itself while nothing plays in it, as
//! src/ambience.rs has it.
import { tide } from "../ui/waves.ts";
import type { Noise, Struck } from "../ui/shell/splash.ts";
import type { Bed } from "../ui/shell/theater.ts";

/** It is gone this many seconds after a film begins, and there again so long
 *  after it stops. */
const FALL = 1.5;
const RISE = 4;
/** Where it goes round, its end is blended into its beginning for so long. */
const BLEND = 0.05;
/** Each change is spread over this long, or it would crackle. */
const SMOOTH = 0.02;

/** splash.ogg has eight, each this many seconds, from a hand's to a whole body's, and
 *  steps.ogg five for each kind of floor. No more than so many are heard at once. */
const TAKE = 3;
const STEP = 1;
const AT_ONCE = 16;
/** Where in its file that is and how long, the `n`th there is: never the same twice in
 *  a row. */
export function take(noise: Noise, hard: number, n: number): [from: number, long: number] {
  if (noise !== "Splash") return [(5 * noise.Step + (n % 5)) * STEP, STEP];
  return [(hard < 0.35 ? n % 4 : hard < 0.7 ? 4 + (n % 2) : 6 + (n % 2)) * TAKE, TAKE];
}

const files = () =>
  import.meta.glob<string>("../../../assets/ambience/*.ogg", {
    eager: true,
    query: "?url",
    import: "default",
  });
/** The whole seconds of it that go round: its last is its first again. */
export function round(sound: AudioBuffer): number {
  const long = Math.round(sound.duration) - 1;
  const [to, count] = [long * sound.sampleRate, BLEND * sound.sampleRate];
  for (let c = 0; c < sound.numberOfChannels; c++) {
    const all = sound.getChannelData(c);
    for (let i = 0; i < count; i++) all[i] = all[to + i]! * (1 - i / count) + all[i]! * (i / count);
  }
  return long;
}
/** How far up it is `since` seconds later, on its way to being as loud as
 *  `loud`. It is heard as loud as the square of it, and so comes from nowhere. */
export function along(up: number, loud: number, since: number): number {
  const to = Math.sqrt(loud);
  return up < to ? Math.min(up + since / RISE, to) : Math.max(up - since / FALL, to);
}
interface Voice {
  up: number;
  gain: GainNode;
  /** None while it is on its way, or if it cannot be had. */
  source: AudioBufferSourceNode | null;
}
export class Ambience {
  private context: AudioContext | null = null;
  private voices = new Map<string, Voice>();
  private last = 0;
  /** What splashes and steps sound like, once that is there. */
  private splashes: AudioBuffer | null = null;
  private steps: AudioBuffer | null = null;
  private shots = 0;
  private struck = 0;
  constructor() {
    // Some browsers let a page make sound only while something on it is pressed.
    const wake = () => {
      if (this.voices.size || this.shots) void this.context?.resume();
    };
    for (const event of ["pointerup", "keydown"]) window.addEventListener(event, wake, true);
    // Nobody looks at the page. If anybody does, the next frame has it go on.
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) void this.context?.suspend();
    });
  }
  /** Say each frame what is to be heard. */
  tell({ name, loud }: Bed): void {
    const wanted = name !== null && loud > 0;
    // Most rooms have none.
    if (wanted) this.start();
    const { context } = this;
    if (!context) return;
    if (wanted && !this.voices.has(name)) this.voices.set(name, this.open(context, name));
    if (this.voices.size && context.state === "suspended") void context.resume();
    const now = context.currentTime;
    const since = Math.min(now - this.last, 0.1);
    this.last = now;
    for (const [of, voice] of this.voices) {
      const to = of === name ? loud : 0;
      const up = voice.source ? along(voice.up, to, since) : voice.up;
      if (up !== voice.up) voice.gain.gain.setTargetAtTime(up * up, now, SMOOTH);
      voice.up = up;
      // Later it begins where the waves are by then.
      if (up === 0 && to === 0) {
        voice.source?.stop(now + 10 * SMOOTH);
        this.voices.delete(of);
      }
    }
    if (!this.voices.size && !this.shots && context.state === "running") void context.suspend();
  }
  /** Before the first press there is no sound. */
  private start(): void {
    if (this.context || navigator.userActivation?.hasBeenActive === false) return;
    const context = (this.context = new AudioContext());
    this.load(context, "splash").then((sound) => (this.splashes = sound), console.warn);
    this.load(context, "steps").then((sound) => (this.steps = sound), console.warn);
  }
  /** Someone did that just now. */
  strike({ noise, hard, loud, side }: Struck): void {
    this.start();
    const { context } = this;
    const buffer = noise === "Splash" ? this.splashes : this.steps;
    this.struck++;
    if (!context || !buffer || this.shots >= AT_ONCE) return;
    if (context.state === "suspended") void context.resume();
    const source = new AudioBufferSourceNode(context, { buffer });
    const gain = new GainNode(context, { gain: loud * (0.3 + 0.7 * hard) });
    source.connect(new StereoPannerNode(context, { pan: side })).connect(gain).connect(context.destination);
    source.onended = () => {
      gain.disconnect();
      this.shots--;
    };
    this.shots++;
    source.start(0, ...take(noise, hard, this.struck));
  }
  private open(context: AudioContext, name: string): Voice {
    const gain = new GainNode(context, { gain: 0 });
    gain.connect(context.destination);
    const voice: Voice = { up: 0, gain, source: null };
    void this.load(context, name)
      .then((buffer) => {
        if (this.voices.get(name) !== voice) return;
        const loopEnd = round(buffer);
        voice.source = new AudioBufferSourceNode(context, { buffer, loop: true, loopEnd });
        voice.source.connect(gain);
        voice.source.onended = () => gain.disconnect();
        // What is heard of the waves is in time with them.
        voice.source.start(0, tide() % loopEnd);
      })
      .catch(console.warn);
    return voice;
  }
  private async load(context: AudioContext, name: string): Promise<AudioBuffer> {
    const url = files()[`../../../assets/ambience/${name}.ogg`];
    if (!url) throw new Error(`there is no ${name} to hear`);
    return context.decodeAudioData(await (await fetch(url)).arrayBuffer());
  }
}
