//! A lobby's film: pictures and sound as they come from its host, shown a
//! moment later so that what comes late is still on time.
import type { Pair } from "../ui/geom.ts";
import type { Film } from "./film.ts";
import type { Media } from "./wire.ts";

/** Milliseconds between when something could be shown and when it is. */
const DELAY = 250;
/** Pictures are decoded this long before they are shown. Decoders can hold
 *  only a few. */
const AHEAD = 90;
/** How long it takes to know how fast the connection is, and how often it is
 *  looked at again. */
const SETTLE = 1000;
const LOOK = 5000;
/** Sounds follow each other without a gap unless they are off by this many
 *  seconds. */
const OFF = 0.04;
/** Samples a second of Opus. */
const RATE = 48000;

/** When something with a stamp of the host's is due here. */
export class Due {
  /** The host's clock is this far behind ours, by the fastest message. */
  private offset = Infinity;
  private began: number | null = null;
  private least = Infinity;
  private looked = 0;
  /** Something came at `now`, all in milliseconds. */
  came(now: number, stamp: number): void {
    this.began ??= this.looked = now;
    const offset = now - stamp;
    // What was kept for whoever joins comes first, and is old.
    if (now - this.began < SETTLE) this.offset = Math.min(this.offset, offset);
    else if (this.at(stamp) < now) this.offset = offset;
    this.least = Math.min(this.least, this.at(stamp) - now);
    if (now - this.looked < LOOK) return;
    // The connection is faster than it was.
    if (this.least > DELAY * 1.4) this.offset -= this.least - DELAY;
    [this.least, this.looked] = [Infinity, now];
  }
  at(stamp: number): number {
    return stamp + this.offset + DELAY;
  }
}
type Encoded = { data: Uint8Array<ArrayBuffer>; whole: boolean; stamp: number };
export class Stream implements Film {
  readonly title = "Lobby";
  size: Pair = [1920, 1080];
  /** It is the host's to play. */
  readonly playing = true;
  readonly position = 0;
  readonly length = 0;
  private due = new Due();
  private config: VideoDecoderConfig | null = null;
  private video: VideoDecoder | null = null;
  private coming: Encoded[] = [];
  private decoded: VideoFrame[] = [];
  private shown: VideoFrame | null = null;
  /** Pictures were lost, and those that follow from them show nothing. */
  private lost = true;
  private audio: AudioDecoder | null = null;
  private gain: GainNode;
  /** When the sound that follows the last begins. */
  private next = 0;
  /** `context` was made by a press, or it makes no sound. */
  constructor(private context: AudioContext) {
    this.gain = context.createGain();
    this.gain.connect(context.destination);
  }
  static supported(): boolean {
    return typeof VideoDecoder !== "undefined";
  }
  get volume(): number {
    return this.gain.gain.value;
  }
  set volume(to: number) {
    this.gain.gain.value = to;
  }
  take(media: Exclude<Media, { bodies: unknown } | { voice: unknown }>): void {
    const now = performance.now();
    if ("config" in media) {
      const { config, size } = media;
      const hex = [...config.subarray(1, 4)].map((v) => v.toString(16).padStart(2, "0"));
      // Those of the film before it are of another kind.
      this.coming = [];
      this.size = size;
      this.config = { codec: `avc1.${hex.join("")}`, description: config };
      this.restart();
    } else if ("picture" in media) {
      const stamp = media.stamp / 1000;
      this.due.came(now, stamp);
      this.coming.push({ data: media.picture, whole: media.whole, stamp });
      // A page out of sight draws nothing, and would keep them all.
      this.advance(now);
    } else if ("sound" in media) {
      const stamp = media.stamp / 1000;
      this.due.came(now, stamp);
      this.hear(media.sound, stamp);
    }
  }
  /** Begin with the next picture that stands on its own. */
  private restart(): void {
    if (this.video && this.video.state !== "closed") this.video.close();
    this.video = null;
    this.lost = true;
    if (!this.config) return;
    const video = new VideoDecoder({
      output: (frame) => {
        if (this.video === video) this.decoded.push(frame);
        else frame.close();
      },
      error: (error) => {
        console.warn(error);
        // It is made anew at the next picture that stands on its own.
        if (this.video === video) [this.video, this.lost] = [null, true];
      },
    });
    video.configure({ ...this.config, optimizeForLatency: true });
    this.video = video;
  }
  private advance(now: number): void {
    while (this.coming.length && this.due.at(this.coming[0]!.stamp) < now + AHEAD) {
      const { data, whole, stamp } = this.coming.shift()!;
      if (whole) {
        if (!this.video) this.restart();
        this.lost = false;
      }
      if (this.lost || this.video?.state !== "configured") continue;
      const timestamp = Math.round(stamp * 1000);
      this.video.decode(new EncodedVideoChunk({ type: whole ? "key" : "delta", timestamp, data }));
    }
    // The last that is due is shown, and those before it were.
    while (this.decoded.length && this.due.at(this.decoded[0]!.timestamp / 1000) <= now) {
      this.shown?.close();
      this.shown = this.decoded.shift()!;
    }
  }
  picture(): VideoFrame | null {
    this.advance(performance.now());
    return this.shown;
  }
  private hear(data: Uint8Array<ArrayBuffer>, stamp: number): void {
    if (typeof AudioDecoder === "undefined") return;
    if (this.audio?.state !== "configured") {
      const audio = new AudioDecoder({
        output: (sound) => this.play(sound),
        error: (error) => console.warn(error),
      });
      audio.configure({ codec: "opus", sampleRate: RATE, numberOfChannels: 2 });
      this.audio = audio;
    }
    const timestamp = Math.round(stamp * 1000);
    this.audio.decode(new EncodedAudioChunk({ type: "key", timestamp, data }));
  }
  private play(sound: AudioData): void {
    const { numberOfChannels, numberOfFrames, sampleRate, timestamp } = sound;
    const buffer = this.context.createBuffer(numberOfChannels, numberOfFrames, sampleRate);
    for (let i = 0; i < numberOfChannels; i++)
      sound.copyTo(buffer.getChannelData(i), { planeIndex: i, format: "f32-planar" });
    sound.close();
    if (this.context.state !== "running") return;
    const wait = (this.due.at(timestamp / 1000) - performance.now()) / 1000;
    const at = this.context.currentTime + wait;
    if (Math.abs(at - this.next) > OFF) this.next = at;
    if (this.next >= this.context.currentTime) {
      const source = this.context.createBufferSource();
      source.buffer = buffer;
      source.connect(this.gain);
      source.start(this.next);
    }
    this.next += buffer.duration;
  }
  close(): void {
    this.config = null;
    this.restart();
    if (this.audio && this.audio.state !== "closed") this.audio.close();
    for (const frame of this.decoded.splice(0)) frame.close();
    this.shown?.close();
    this.shown = null;
    this.coming = [];
    this.gain.disconnect();
  }
}
