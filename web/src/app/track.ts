//! Sound that comes in packets, played when it is due: the film's with its
//! pictures, and what each of the others says. Where that changes, a little
//! of it is left out or heard twice, where it hides best, and what is late is
//! guessed. This is src/lobby/track.rs for browsers.

export const RATE = 48000;
/** Microseconds in a sample. */
const SAMPLE = 1e6 / RATE;
const samples = (ms: number) => (RATE / 1000) * ms;
/** Sounds follow each other unless they are off by this much, in microseconds. */
const APART = 5_000;
/** This far from when it is due it is played a little faster or slower, at
 *  the most by `BEND`, to be there this soon. */
const NEAR = 2_000;
const BEND = 0.01;
const SOON = 500_000;
/** Further than this some of it is left out or repeated, and further than
 *  `FAR` it jumps. */
const OFF = 8_000;
const FAR = 200_000;
/** How much of it: a voice's pitch is somewhere in this. What comes together
 *  there is blended for `BLEND`, and it plays for `REST` before the next. */
const PITCH = [samples(2.5), samples(14)] as const;
const BLEND = samples(5);
const REST = samples(15);
/** Nobody hears what is left out where it is as quiet as this. */
const QUIET = 0.002;
/** What stops or begins within a sound fades for this many samples. */
const FADE = samples(2);
/** This much is guessed when it is late, from what came before, each time a
 *  little quieter. */
const GUESS = samples(60);
const QUIETER = 0.85;
/** If it is not played, no more than this waits. */
const FULL = samples(1000);
/** What was played is kept for this long, to guess from. */
const KEPT = PITCH[1] + BLEND + 1;

const blend = (from: number, to: number, gone: number) => from * (1 - gone) + to * gone;

export class Track {
  /** The channels, and which part of them waits. */
  private data: Float32Array<ArrayBuffer>[];
  private from = KEPT;
  private to = KEPT;
  /** How long the last packet was. */
  private packet = 0;
  /** So many at the end of them, and played after them, were guessed. */
  private guessed = 0;
  /** The stamp of the first of these, and how far into it we are. */
  private first = 0;
  private into = 0;
  private playing = false;
  /** How late it is, more or less, and whether it is bent. */
  off = 0;
  private bending = false;
  /** How much was played since some was left out. */
  private since = 0;
  constructor(channels: number) {
    this.data = Array.from({ length: channels }, () => new Float32Array(FULL * 2 + KEPT));
  }
  private get waiting(): number {
    return this.to - this.from;
  }
  /** This has the stamp, and comes after what came last. */
  hear(stamp: number, packet: Float32Array[]): void {
    this.packet = packet[0]!.length;
    this.add(stamp, packet);
    this.skip(Math.max(this.waiting - FULL, 0));
  }
  private add(stamp: number, packet: Float32Array[]): void {
    const apart = stamp - this.first - this.waiting * SAMPLE;
    const { guessed } = this;
    this.guessed = 0;
    let begin = 0;
    if (guessed && apart >= -APART - guessed * SAMPLE && apart < APART) {
      // It takes the place of the guess, which may have been played.
      const over = Math.min(Math.trunc(Math.max(-apart / SAMPLE, 0)), guessed);
      const left = Math.min(over, this.waiting);
      begin = over - left;
      if (begin >= this.packet) {
        this.guessed = over - this.packet;
        return;
      }
      this.to -= left;
      const fade = Math.min(FADE, left, this.packet - begin);
      this.data.forEach((data, c) => {
        for (let i = 0; i < fade; i++)
          data[this.to + i] = blend(data[this.to + i]!, packet[c]![begin + i]!, i / fade);
      });
      this.to += fade;
      begin += fade;
    } else if (!this.waiting || apart < -APART || apart >= 1e6) {
      this.to = this.from;
      this.first = stamp;
    } else if (apart > APART) {
      // It was silent.
      const silent = Math.trunc(apart / SAMPLE);
      this.room(silent);
      for (const data of this.data) data.fill(0, this.to, this.to + silent);
      this.to += silent;
    } else this.first += apart / 16;
    this.room(this.packet - begin);
    this.data.forEach((data, c) => data.set(packet[c]!.subarray(begin), this.to));
    this.to += this.packet - begin;
  }
  /** Have room for this many after the others, or before them. */
  private room(after: number, before = 0): void {
    if (this.to + after <= this.data[0]!.length && this.from - before >= KEPT) return;
    const at = KEPT + before;
    for (const data of this.data) data.copyWithin(at - KEPT, this.from - KEPT, this.to);
    [this.from, this.to] = [at, at + this.waiting];
  }
  private skip(count: number): void {
    this.from += count;
    this.first += count * SAMPLE;
  }
  /** Play what is due, which begins with this stamp. `false` if that is
   *  nothing. */
  play(due: number, out: Float32Array[]): boolean {
    for (const channel of out) channel.fill(0);
    const length = out[0]!.length;
    let late = due - this.first - this.into * SAMPLE;
    if (this.playing && Math.abs(late) > FAR) {
      // It fades, and goes on next time from where it should be.
      const count = this.part(out, 0, Math.min(FADE, length), 1);
      fade(out, 0, count, true);
      this.playing = false;
      return true;
    }
    const begins = !this.playing;
    let from = 0;
    if (begins) {
      if (late > FAR) {
        const count = Math.min(Math.trunc(late / SAMPLE), this.waiting);
        this.skip(count);
        late -= count * SAMPLE;
      } else if (late < 0) from = Math.trunc(-late / SAMPLE);
      if (this.waiting < FADE || from >= length) return false;
      this.playing = true;
      this.into = 0;
      this.bending = false;
      this.off = Math.max(0, Math.min(late, FAR));
      this.since = REST;
    } else {
      // When it is asked for is not exact.
      this.off += ((late - this.off) * length) / samples(160);
    }
    this.shift();
    this.bending = Math.abs(this.off) > (this.bending ? NEAR / 8 : NEAR);
    let speed = 1;
    if (this.bending) speed += Math.max(-BEND, Math.min(this.off / SOON, BEND));
    else this.into = Math.round(this.into);
    const wanted = Math.trunc((length - from) * speed) + 3;
    if (this.waiting < wanted) {
      // With some to spare, for what comes to fade in from.
      while (this.waiting < wanted + FADE && this.guess());
    }
    const count = this.part(out, from, length - from, speed);
    this.since += count;
    if (begins) fade(out, from, Math.min(FADE, count), false);
    if (count < length - from) {
      // It is over, or very late.
      this.playing = false;
      const part = Math.min(FADE, count);
      fade(out, from + count - part, part, true);
    }
    return true;
  }
  /** Leave some out, or have it twice, to be nearer to when it is due. */
  private shift(): void {
    while (Math.abs(this.off) > OFF && !this.guessed) {
      const most = Math.min(this.waiting - BLEND, PITCH[1]);
      if (most < PITCH[0]) return;
      let by: number;
      if (this.quiet(most + BLEND)) by = Math.min(most, Math.trunc(Math.abs(this.off) / SAMPLE));
      else {
        if (this.since < REST) return;
        let alike: number;
        [by, alike] = this.alike(this.from, most, 1);
        // The later it is, the less it matters how that sounds.
        if (alike < 0.9 - Math.abs(this.off) / 100_000) return;
        this.since = 0;
      }
      const time = by * SAMPLE;
      const before = this.data.map((data) => data[this.from - 1]!);
      if (this.off > 0) {
        const { from } = this;
        for (const data of this.data)
          for (let i = BLEND - 1; i >= 0; i--)
            data[from + by + i] = blend(data[from + i]!, data[from + by + i]!, i / BLEND);
        this.skip(by);
        this.off -= time;
      } else {
        // Up to `by` and the blend back to the beginning, and then all that
        // followed the beginning.
        this.room(0, by);
        const { from } = this;
        for (const data of this.data) {
          const again = data.slice(from, from + by + BLEND);
          for (let i = 0; i < BLEND; i++) again[by + i] = blend(again[by + i]!, again[i]!, i / BLEND);
          data.set(again, from - by);
        }
        this.skip(-by);
        this.off += time;
      }
      this.data.forEach((data, c) => (data[this.from - 1] = before[c]!));
    }
  }
  private quiet(count: number): boolean {
    return this.data.every((data) =>
      data.subarray(this.from, this.from + count).every((v) => Math.abs(v) < QUIET),
    );
  }
  /** How much later (or `way` -1, sooner) it sounds most like it does from
   *  there on, and how much so, up to 1. */
  private alike(at: number, most: number, way: 1 | -1): [number, number] {
    let best: [number, number] = [PITCH[0], -Infinity];
    const sum = (i: number) => this.data.reduce((sum, data) => sum + data[i]!, 0);
    // Every fourth sample tells enough.
    const here = Array.from({ length: BLEND / 4 }, (_, i) => sum(at + i * 4));
    const own = here.reduce((sum, v) => sum + v * v, 0);
    for (let by = PITCH[0]; by <= most; by += 4) {
      let [both, power] = [0, 0];
      for (let i = 0; i < here.length; i++) {
        const v = sum(at + way * by + i * 4);
        both += here[i]! * v;
        power += v * v;
      }
      const alike = both / Math.max(Math.sqrt(own * power), 1e-9);
      if (alike > best[1]) best = [by, alike];
    }
    return best;
  }
  /** What may have come next. `false` once nobody can tell. */
  private guess(): boolean {
    if (this.guessed >= GUESS || !this.packet) return false;
    this.room(this.packet);
    const { to } = this;
    // The last of it again, from where it sounded like this.
    const [by] = this.alike(to - BLEND, PITCH[1], -1);
    for (const data of this.data) {
      const step = this.guessed ? 0 : data[to - 1]! - data[to - by - 1]!;
      for (let i = 0; i < this.packet; i++) {
        const quieter = this.guessed + i < by ? 1 - ((1 - QUIETER) * i) / by : QUIETER;
        data[to + i] = data[to + i - by]! * quieter + step * Math.max(1 - i / FADE, 0);
      }
    }
    this.to += this.packet;
    this.guessed += this.packet;
    return true;
  }
  /** The next samples at this speed. Says how many there were. */
  private part(out: Float32Array[], at: number, count: number, speed: number): number {
    for (let i = 0; i < count; i++) {
      const whole = Math.trunc(this.into);
      this.into -= whole;
      if (whole >= this.waiting) {
        this.skip(Math.min(whole, this.waiting));
        this.into = 0;
        return i;
      }
      this.skip(whole);
      const t = this.into;
      const last = this.to - 1;
      this.data.forEach((data, channel) => {
        const { from } = this;
        const b = data[from]!;
        if (t === 0) {
          out[channel]![at + i] = b;
          return;
        }
        // A curve through all four.
        const [a, c, d] = [
          data[from - 1]!,
          data[Math.min(from + 1, last)]!,
          data[Math.min(from + 2, last)]!,
        ];
        const bend = 2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a);
        out[channel]![at + i] = b + 0.5 * t * (c - a + t * bend);
      });
      this.into += speed;
    }
    return count;
  }
}
function fade(out: Float32Array[], at: number, count: number, away: boolean): void {
  for (const channel of out)
    for (let i = 0; i < count; i++) channel[at + i]! *= away ? 1 - i / count : i / count;
}
