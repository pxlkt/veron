//! Everyone in a lobby hears each other, as in src/lobby/voice. The browser
//! has echoes and noise taken out of what the microphone hears, and it goes
//! out as Opus while someone speaks. What comes in is played from where
//! whoever says it is, in a place that sounds as it looks.
import { type Matrix, Pose } from "../ui/geom.ts";
import { ACOUSTICS, type Said, TIMES } from "./wire.ts";
import type { Said as Heard } from "./worklet.ts";

const RATE = 48000;
/** Every packet is this many samples: 20 ms. */
const PACKET = 960;
const BITRATE = 32000;
/** What the times of `Said` count, in microseconds. */
const TIME = 10_000;
/** They are shown to speak this long after their last sound. */
const AFTER = 0.18;
/** The place before goes on for as long as any does. */
const LINGERS = 2;

/** How loud these samples are. */
export function loud(samples: Float32Array): number {
  return Math.sqrt(samples.reduce((sum, v) => sum + v * v, 0) / Math.max(samples.length, 1));
}
/** The same as it is shown: 1 is someone speaking up. */
const shown = (loud: number) => Math.sqrt(Math.min(loud / 0.12, 1));

/** Lets packets through while someone speaks. */
export class Gate {
  /** How loud it is while nobody does. */
  private floor = 0.004;
  private hold = 0;
  private lead: Float32Array<ArrayBuffer>[] = [];
  /** What there is to say, now that this was heard as well. */
  pass(packet: Float32Array<ArrayBuffer>): Float32Array<ArrayBuffer>[] {
    const level = loud(packet);
    const speaks = level > Math.max(this.floor * 3, 0.006);
    // It gets quieter at once, and louder slowly.
    this.floor += (level - this.floor) * (level < this.floor ? 0.2 : speaks ? 0.0005 : 0.02);
    if (speaks) this.hold = 25;
    else if (this.hold) this.hold--;
    // The beginning of a word is quiet, and is let out as well.
    this.lead.push(packet);
    if (this.hold) return this.lead.splice(0);
    if (this.lead.length > 6) this.lead.shift();
    return [];
  }
}
const ENCODER: AudioEncoderConfig = {
  codec: "opus",
  sampleRate: RATE,
  numberOfChannels: 1,
  bitrate: BITRATE,
  opus: { frameDuration: 20_000, application: "voip" } as OpusEncoderConfig,
};
/** Our own microphone. */
class Mic {
  private gate = new Gate();
  /** How many packets it heard and how many went out, and when each of those
   *  that are not yet encoded was heard. */
  private packets = 0;
  private sent = 0;
  private times: Omit<Said, "opus">[] = [];
  /** How loud we are, and until when that is so. */
  level: [number, number] = [0, 0];
  private encoder: AudioEncoder;
  private constructor(
    private context: AudioContext,
    private stream: MediaStream,
    private node: AudioWorkletNode,
    say: (said: Said) => void,
  ) {
    this.encoder = new AudioEncoder({
      output: (chunk) => {
        const opus = new Uint8Array(chunk.byteLength);
        chunk.copyTo(opus);
        const time = this.times.shift();
        if (time) say({ ...time, opus });
      },
      error: (error) => console.warn(error),
    });
    this.encoder.configure(ENCODER);
    const source = context.createMediaStreamSource(stream);
    source.connect(node);
    // Without somewhere to go, it would not run. It is silent.
    node.connect(context.destination);
    node.port.onmessage = ({ data }) => this.hear(data);
  }
  static async open(
    context: AudioContext,
    ready: Promise<void>,
    say: (said: Said) => void,
  ): Promise<Mic> {
    if (typeof AudioEncoder === "undefined" || !(await AudioEncoder.isConfigSupported(ENCODER)).supported)
      throw new Error("this browser does not encode voices");
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
    });
    try {
      await ready;
      const node = new AudioWorkletNode(context, "microphone", {
        channelCount: 1,
        channelCountMode: "explicit",
      });
      return new Mic(context, stream, node, say);
    } catch (error) {
      for (const track of stream.getTracks()) track.stop();
      throw error;
    }
  }
  private hear(packet: Float32Array<ArrayBuffer>): void {
    this.packets++;
    if (this.encoder.state !== "configured") return;
    const says = this.gate.pass(packet);
    for (const [i, data] of says.entries()) {
      const held = says.length - 1 - i;
      this.times.push({ time: (this.packets - 1 - held) * 2, held });
      const sound = new AudioData({
        format: "f32-planar",
        sampleRate: RATE,
        numberOfFrames: PACKET,
        numberOfChannels: 1,
        timestamp: (this.sent++ * PACKET * 1e6) / RATE,
        data,
      });
      this.encoder.encode(sound);
      sound.close();
      this.level = [shown(loud(data)), this.context.currentTime + AFTER];
    }
  }
  close(): void {
    this.node.port.onmessage = null;
    this.node.disconnect();
    if (this.encoder.state !== "closed") this.encoder.close();
    for (const track of this.stream.getTracks()) track.stop();
  }
}
/** Someone else's voice. */
class Speaker {
  private decoder: AudioDecoder | null = null;
  /** What was said and is not yet decoded. */
  private coming: Said[] = [];
  private count = 0;
  /** How loud they are, and until when that is so. */
  private level: [number, number] = [0, 0];
  private node: AudioWorkletNode | null = null;
  private gone = false;
  /** Duller the further they turn away. */
  private muffle: BiquadFilterNode;
  private panner: PannerNode;
  private room: GainNode;
  /** How loud they are to be here. */
  private volume: GainNode;
  constructor(
    private context: AudioContext,
    ready: Promise<void>,
    walls: AudioNode,
  ) {
    this.muffle = new BiquadFilterNode(context, { type: "lowpass", frequency: 20000, Q: 0 });
    this.panner = new PannerNode(context, {
      panningModel: "HRTF",
      distanceModel: "inverse",
      refDistance: 1,
      rolloffFactor: 0.6,
      coneInnerAngle: 100,
      coneOuterAngle: 360,
      coneOuterGain: 0.7,
    });
    this.room = context.createGain();
    this.volume = context.createGain();
    this.volume.connect(this.muffle);
    this.volume.connect(this.room);
    this.muffle.connect(this.panner).connect(context.destination);
    this.room.connect(walls);
    void ready.then(() => {
      if (this.gone || context.state === "closed") return;
      this.node = new AudioWorkletNode(context, "speaker", {
        numberOfInputs: 0,
        outputChannelCount: [1],
      });
      this.node.connect(this.volume);
      this.node.port.onmessage = ({ data }: { data: number }) => {
        const [level] = this.level;
        this.level = [Math.max(shown(data), level * 0.9), context.currentTime + AFTER];
      };
    }, console.warn);
  }
  hear(said: Said): void {
    if (!this.node) return;
    if (this.decoder?.state !== "configured") {
      const decoder = new AudioDecoder({
        output: (sound) => this.play(sound),
        error: (error) => console.warn(error),
      });
      decoder.configure({ codec: "opus", sampleRate: RATE, numberOfChannels: 1 });
      this.decoder = decoder;
      this.coming = [];
    }
    this.coming.push(said);
    const timestamp = this.count++ * 20_000;
    this.decoder.decode(new EncodedAudioChunk({ type: "key", timestamp, data: said.opus }));
  }
  private play(sound: AudioData): void {
    const samples = new Float32Array(sound.numberOfFrames);
    sound.copyTo(samples, { planeIndex: 0, format: "f32-planar" });
    sound.close();
    const said = this.coming.shift();
    if (this.context.state !== "running" || !said) return;
    const heard: Heard = {
      time: said.time * TIME,
      all: TIMES * TIME,
      held: said.held * 2 * TIME,
      samples,
    };
    this.node?.port.postMessage(heard, [samples.buffer]);
  }
  turn(volume: number): void {
    this.volume.gain.setTargetAtTime(volume, this.context.currentTime, 0.03);
  }
  /** They are at `head`, and we at `ears`. */
  stand(head: Matrix, ears: Matrix): void {
    const [at, to] = [Pose(head), Pose(ears).origin()];
    const now = this.context.currentTime;
    const set = (param: AudioParam, v: number) => param.setTargetAtTime(v, now, 0.03);
    const [x, y, z] = at.origin();
    const [back, up, side] = at.axis(2);
    const { panner } = this;
    set(panner.positionX, x);
    set(panner.positionY, y);
    set(panner.positionZ, z);
    set(panner.orientationX, -back);
    set(panner.orientationY, -up);
    set(panner.orientationZ, -side);
    const way = [to[0] - x, to[1] - y, to[2] - z] as const;
    const away = Math.hypot(...way);
    // 1 with their back to us.
    const turned = (1 + (way[0] * back + way[1] * up + way[2] * side) / Math.max(away, 0.25)) / 2;
    const dull = Math.min(0.6 * turned + 0.012 * away, 0.85);
    set(this.muffle.frequency, 1800 + 18000 * (1 - dull) ** 2);
    // The walls hear them as well from anywhere.
    set(this.room.gain, 1 / (1 + 0.12 * Math.max(away - 1, 0)));
  }
  /** How loud they are now, while they speak. */
  now(): number | null {
    const [level, until] = this.level;
    if (this.context.currentTime < until) return level;
    this.level = [0, 0];
    return null;
  }
  close(): void {
    this.gone = true;
    this.node?.port.postMessage(null);
    this.node?.disconnect();
    if (this.decoder && this.decoder.state !== "closed") this.decoder.close();
    this.panner.disconnect();
    this.room.disconnect();
  }
}
export class Voice {
  private mic: Mic | null = null;
  /** The microphone is on its way. */
  private opening = false;
  private muted = true;
  private closed = false;
  private speakers = new Map<number, Speaker>();
  /** All voices, on their way to the walls. */
  private walls: GainNode;
  private place: string | null = null;
  private room: ConvolverNode | null = null;
  /** `context` was made by a press, or it makes no sound, and `ready` once it
   *  has worklet.ts. `say` sends what we say, and `silent` hears that there is
   *  no microphone. */
  constructor(
    private context: AudioContext,
    private ready: Promise<void>,
    private say: (said: Said) => void,
    private silent: () => void,
  ) {
    this.walls = context.createGain();
  }
  /** Turn our microphone on or off. Off, it is let go of. */
  mute(muted: boolean): void {
    this.muted = muted;
    if (muted) {
      this.mic?.close();
      this.mic = null;
    } else if (!this.mic && !this.opening) void this.open();
  }
  private async open(): Promise<void> {
    this.opening = true;
    try {
      const mic = await Mic.open(this.context, this.ready, (said) => {
        if (!this.muted) this.say(said);
      });
      // They may have thought better of it, or left.
      if (this.muted || this.closed) mic.close();
      else this.mic = mic;
    } catch (error) {
      console.warn(error);
      if (!this.muted && !this.closed) this.silent();
    } finally {
      this.opening = false;
    }
  }
  hear(id: number, said: Said): void {
    if (typeof AudioDecoder === "undefined") return;
    let speaker = this.speakers.get(id);
    if (!speaker) this.speakers.set(id, (speaker = new Speaker(this.context, this.ready, this.walls)));
    speaker.hear(said);
  }
  /** We are at `ears` in `place`, and everyone else here, as loud as `gain`
   *  says. */
  stand(
    ears: Matrix,
    heads: Map<number, Matrix>,
    place: string | null,
    gain: (id: number) => number,
  ): void {
    const { listener, currentTime: now } = this.context;
    const at = Pose(ears);
    const [o, back, up] = [at.origin(), at.axis(2), at.axis(1)];
    if (listener.positionX) {
      const set = (param: AudioParam, v: number) => param.setTargetAtTime(v, now, 0.02);
      set(listener.positionX, o[0]);
      set(listener.positionY, o[1]);
      set(listener.positionZ, o[2]);
      set(listener.forwardX, -back[0]);
      set(listener.forwardY, -back[1]);
      set(listener.forwardZ, -back[2]);
      set(listener.upX, up[0]);
      set(listener.upY, up[1]);
      set(listener.upZ, up[2]);
    } else {
      // Firefox has only these.
      listener.setPosition(...o);
      listener.setOrientation(-back[0], -back[1], -back[2], ...up);
    }
    for (const [id, speaker] of this.speakers) {
      speaker.turn(gain(id));
      const head = heads.get(id);
      if (head) speaker.stand(head, ears);
    }
    if (place !== this.place) void this.enter((this.place = place));
  }
  private async enter(place: string | null): Promise<void> {
    const old = this.room;
    this.room = null;
    if (old) {
      // What was said there dies away there.
      this.walls.disconnect(old);
      setTimeout(() => old.disconnect(), LINGERS * 1000);
    }
    if (!place) return;
    try {
      const answer = await fetch(`${ACOUSTICS}${place}.wav`);
      if (!answer.ok) throw new Error(`${place}: ${answer.status}`);
      const buffer = await this.context.decodeAudioData(await answer.arrayBuffer());
      // Meanwhile they may be somewhere else.
      if (this.place !== place || this.closed) return;
      // It is as loud as it should be.
      const room = new ConvolverNode(this.context, { buffer, disableNormalization: true });
      this.walls.connect(room).connect(this.context.destination);
      this.room = room;
    } catch (error) {
      console.warn(error);
    }
  }
  /** Only these are still there. */
  keep(ids: Set<number>): void {
    for (const [id, speaker] of this.speakers) {
      if (ids.has(id)) continue;
      speaker.close();
      this.speakers.delete(id);
    }
  }
  /** Who is speaking, and how loud. We are `own`. */
  levels(own: number): Map<number, number> {
    const all = new Map<number, number>();
    for (const [id, speaker] of this.speakers) {
      const level = speaker.now();
      if (level !== null) all.set(id, level);
    }
    const [level, until] = this.mic?.level ?? [0, 0];
    if (until > this.context.currentTime) all.set(own, level);
    return all;
  }
  close(): void {
    this.closed = true;
    this.mic?.close();
    this.mic = null;
    this.keep(new Set());
    this.walls.disconnect();
    this.room?.disconnect();
  }
}
