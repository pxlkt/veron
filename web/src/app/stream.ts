//! A lobby's film: pictures and sound as they come from its host, shown and
//! played when they are due.
import type { Pair } from "../ui/geom.ts";
import { Due } from "./due.ts";
import { type Film, gain } from "./film.ts";
import type { FromGuest, Media } from "./wire.ts";
import type { Film as Heard } from "./worklet.ts";

/** Pictures are decoded this long before they are shown, in microseconds.
 *  Decoders can hold only a few. */
const AHEAD = 90_000;
/** Pictures wait for a decoder that takes this long. Waiting is no help to one
 *  that does not keep up: once it is this far behind it goes on from a newer
 *  picture, after it had some time to begin. */
const TAKES = 50_000;
const BEHIND = 150_000;
const BEGIN = 1_000_000;
/** A decoder is made anew this many times before it has shown anything. Whole
 *  pictures are large, and all in the lobby get those that we ask for. */
const TRIES = 5;
/** This long after it is due a picture is not late, in microseconds. */
const JUST = 12_000;
/** And this long after, nobody looks. */
const GONE = 50_000;
/** Each time we look, no more than this has passed for the decoder. If the page
 *  was held up, what is decoded has yet to be told. */
const AWAKE = 30_000;
/** The host hears this often which picture was the last to come. */
const SAY = 200_000;
/** Sound may be heard this much later than its picture is seen, and nobody
 *  notices. Headphones may take longer than that, and then the pictures wait
 *  for them. */
const UNNOTICED = 80_000;
/** The sound's clock is taken to be another once it is this far off. */
const OFF = 50_000;
/** Each look at it is off by some milliseconds, and this many are not. */
const LOOKS = 256;
/** Samples a second of Opus. */
const RATE = 48000;

const micros = () => performance.now() * 1000;
type Encoded = { data: Uint8Array<ArrayBuffer>; whole: boolean; stamp: number; came: number };
export class Stream implements Film {
  readonly title = "Lobby";
  size: Pair = [1920, 1080];
  /** It is the host's to play. */
  readonly playing = true;
  readonly position = 0;
  readonly length = 0;
  private due = new Due();
  /** What the decoder has, by their stamps: when each came, and what `awake`
   *  was when it was given to the decoder. */
  private decoding = new Map<number, [number, number]>();
  /** How long the page has been running, as `AWAKE` has it, and when it last
   *  was. */
  private awake = 0;
  private looked = 0;
  /** And what it was when the decoder was made. */
  private began = 0;
  /** How many of them failed since something was decoded. */
  private failed = 0;
  private config: VideoDecoderConfig | null = null;
  private video: VideoDecoder | null = null;
  private coming: Encoded[] = [];
  private decoded: VideoFrame[] = [];
  private shown: VideoFrame | null = null;
  /** Pictures were lost, and those that follow from them show nothing. */
  private lost = true;
  /** The last one that did not follow from another. */
  private whole = 0;
  /** The last one that came, and which the host was told of when. */
  private seen = 0;
  private told: [number, number] = [0, 0];
  private audio: AudioDecoder | null = null;
  /** The stamps of what it has. Its own do not know of silence, which is not
   *  sent. */
  private hearing: number[] = [];
  private player: AudioWorkletNode | null = null;
  private gain: GainNode;
  private share = 1;
  /** What is played at a time of `context`'s is heard this much later by
   *  the page's clock, but for what nobody notices. */
  private heard = 0;
  /** How often that was looked at, up to `LOOKS`. */
  private looks = 0;
  /** `context` was made by a press, or it makes no sound, and `ready` once it
   *  has worklet.ts. `say` tells the host. */
  constructor(
    private context: AudioContext,
    ready: Promise<void>,
    private say: (what: FromGuest) => void,
  ) {
    this.gain = context.createGain();
    this.gain.connect(context.destination);
    void ready.then(() => {
      if (context.state === "closed") return;
      this.player = new AudioWorkletNode(context, "player", {
        numberOfInputs: 0,
        outputChannelCount: [2],
      });
      this.player.connect(this.gain);
      this.player.port.onmessage = ({ data: [now, stamp] }: { data: [number, number] }) =>
        this.due.came(now + this.later(), stamp);
    }, console.warn);
  }
  static async supported(): Promise<boolean> {
    if (typeof VideoDecoder === "undefined") return false;
    // High profile, 1080p, 60 times a second: what a host sends unless it is
    // told to send another.
    const usual = { codec: "avc1.64002a", codedWidth: 1920, codedHeight: 1080 };
    return (await VideoDecoder.isConfigSupported(usual)).supported ?? false;
  }
  get volume(): number {
    return this.gain.gain.value;
  }
  set volume(to: number) {
    this.gain.gain.value = to;
  }
  get loud(): number {
    return this.share;
  }
  set loud(to: number) {
    this.share = to;
    this.volume = gain(to);
  }
  take(media: Exclude<Media, { bodies: unknown } | { voice: unknown }>): void {
    if ("config" in media) {
      const { config, size } = media;
      const hex = [...config.subarray(1, 4)].map((v) => v.toString(16).padStart(2, "0"));
      // Those of the film before it are of another kind.
      this.coming = [];
      this.size = size;
      this.config = { codec: `avc1.${hex.join("")}`, description: config };
      this.end();
      this.failed = 0;
      // It has begun by the time the first picture comes.
      this.begin();
    } else if ("picture" in media) {
      const { picture: data, whole, stamp } = media;
      const came = micros();
      this.seen = stamp;
      this.due.came(came, stamp);
      this.coming.push({ data, whole, stamp, came });
    } else this.hear(media.sound, media.stamp);
    this.advance();
  }
  /** The next picture that is shown stands on its own. */
  private end(): void {
    if (this.video && this.video.state !== "closed") this.video.close();
    this.video = null;
    this.lost = true;
    this.decoding.clear();
  }
  private begin(): void {
    if (!this.config) return;
    const video = new VideoDecoder({
      output: (frame) => {
        if (this.video !== video) return frame.close();
        const { timestamp } = frame;
        const now = micros();
        const [came] = this.decoding.get(timestamp) ?? [now];
        this.decoding.delete(timestamp);
        this.failed = 0;
        this.due.came(Math.min(now, came + TAKES), timestamp);
        this.decoded.push(frame);
      },
      error: (error) => {
        console.warn(error);
        if (this.video !== video) return;
        // Another is made for the next whole picture, and not at once: this
        // one may have failed because none can decode it.
        this.end();
        if (++this.failed <= TRIES) this.say("lost");
      },
    });
    video.configure({ ...this.config, optimizeForLatency: true });
    this.video = video;
    this.began = this.awake;
  }
  /** Whether the decoder does not keep up. What it still had when it was
   *  last found not to is no sign of that. */
  private behind(now: number): boolean {
    if (this.lost || this.awake - this.began < BEGIN) return false;
    for (const [stamp, [, given]] of this.decoding)
      if (stamp >= this.whole) return this.awake - given > BEHIND && now > this.due.at(stamp);
    return false;
  }
  /** Show what is due, and see to what comes next. */
  advance(): void {
    const now = micros();
    this.awake += Math.min(now - this.looked, AWAKE);
    this.looked = now;
    if (this.behind(now)) {
      this.lost = true;
      this.say("lost");
    }
    while (this.coming.length && this.due.at(this.coming[0]!.stamp) < now + AHEAD) {
      const { data, whole, stamp, came } = this.coming.shift()!;
      if (whole) {
        if (!this.video) this.begin();
        this.lost = false;
        this.whole = stamp;
      }
      if (this.lost || this.video?.state !== "configured") continue;
      this.decoding.set(stamp, [came, this.awake]);
      this.video.decode(
        new EncodedVideoChunk({ type: whole ? "key" : "delta", timestamp: stamp, data }),
      );
    }
    // A page out of sight draws nothing, and decoders have few places.
    while (this.decoded[1] && now - this.due.at(this.decoded[1].timestamp) > GONE)
      this.decoded.shift()!.close();
    if (this.seen !== this.told[1] && now - this.told[0] >= SAY) {
      this.told = [now, this.seen];
      this.say({ seen: this.seen });
    }
  }
  /** Asked for each time something is drawn. */
  picture(): VideoFrame | null {
    this.advance();
    const now = micros();
    const late = (i: number) => (this.decoded[i] ? now - this.due.at(this.decoded[i].timestamp) : -1);
    // One that became due just now waits for the one before it, or when it is
    // drawn would decide which of them are seen.
    while (late(0) >= 0) {
      this.shown?.close();
      this.shown = this.decoded.shift()!;
      if (late(0) < JUST) break;
    }
    return this.shown;
  }
  private hear(data: Uint8Array<ArrayBuffer>, stamp: number): void {
    if (typeof AudioDecoder === "undefined" || !this.player) return;
    if (this.audio?.state !== "configured") {
      const audio = new AudioDecoder({
        output: (sound) => this.play(sound),
        error: (error) => console.warn(error),
      });
      audio.configure({ codec: "opus", sampleRate: RATE, numberOfChannels: 2 });
      this.audio = audio;
      this.hearing = [];
    }
    this.hearing.push(stamp);
    this.audio.decode(new EncodedAudioChunk({ type: "key", timestamp: stamp, data }));
  }
  private play(sound: AudioData): void {
    const samples = Array.from({ length: 2 }, (_, i) => {
      const channel = new Float32Array(sound.numberOfFrames);
      const planeIndex = Math.min(i, sound.numberOfChannels - 1);
      sound.copyTo(channel, { planeIndex, format: "f32-planar" });
      return channel;
    });
    sound.close();
    const stamp = this.hearing.shift();
    if (this.context.state !== "running" || stamp === undefined) return;
    const heard: Heard = { stamp, samples, after: this.due.after - this.later() };
    this.player?.port.postMessage(
      heard,
      samples.map((v) => v.buffer),
    );
  }
  /** What is played now is heard, or as good as heard, so much later by the
   *  page's clock than it is by the context's. */
  private later(): number {
    const { context } = this;
    const [now, at] = [micros(), context.currentTime * 1e6];
    const { contextTime = 0, performanceTime = 0 } = context.getOutputTimestamp();
    const known = contextTime > 0 && performanceTime > 0;
    const later = known
      ? (performanceTime - contextTime * 1000) * 1000
      : now + (context.outputLatency || 0) * 1e6 - at;
    // How long it is on its way.
    const takes = at + later - now;
    const next = later - Math.max(0, Math.min(takes, UNNOTICED));
    if (Math.abs(next - this.heard) > OFF) this.looks = 0;
    this.looks = Math.min(this.looks + 1, LOOKS);
    this.heard += (next - this.heard) / this.looks;
    return this.heard;
  }
  close(): void {
    this.config = null;
    this.end();
    this.player?.disconnect();
    if (this.audio && this.audio.state !== "closed") this.audio.close();
    for (const frame of this.decoded.splice(0)) frame.close();
    this.shown?.close();
    this.shown = null;
    this.coming = [];
    this.gain.disconnect();
  }
}
