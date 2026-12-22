//! Everyone in a lobby hears each other, as in src/lobby/voice. The browser
//! has echoes and noise taken out of what the microphone hears, and it goes
//! out as Opus while someone speaks. What comes in is played from where
//! whoever says it is, in a place that sounds as it looks.
import { type Matrix, Pose } from "../ui/geom.ts";
import { ACOUSTICS } from "./wire.ts";

const RATE = 48000;
/** Every packet is this many samples: 20 ms. */
const PACKET = 960;
const BITRATE = 32000;
/** So much of what someone says is there before it is played, in seconds, or
 *  this long after its beginning came, so that what comes late is still on
 *  time. More than `FULL` never waits. */
const READY = 0.1;
const FULL = 0.5;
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
/** Hands on what the microphone hears, a packet at a time. */
const WORKLET = `registerProcessor("mic", class extends AudioWorkletProcessor {
  part = new Float32Array(${PACKET});
  at = 0;
  process([[heard]]) {
    for (const v of heard ?? []) {
      this.part[this.at++] = v;
      if (this.at < ${PACKET}) continue;
      this.port.postMessage(this.part);
      [this.part, this.at] = [new Float32Array(${PACKET}), 0];
    }
    return true;
  }
});`;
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
  private sent = 0;
  /** How loud we are, and until when that is so. */
  level: [number, number] = [0, 0];
  private constructor(
    private context: AudioContext,
    private stream: MediaStream,
    private node: AudioWorkletNode,
    private encoder: AudioEncoder,
  ) {
    const source = context.createMediaStreamSource(stream);
    source.connect(node);
    // Without somewhere to go, it would not run. It is silent.
    node.connect(context.destination);
    node.port.onmessage = ({ data }) => this.hear(data);
  }
  static async open(context: AudioContext, say: (opus: EncodedAudioChunk) => void): Promise<Mic> {
    if (typeof AudioEncoder === "undefined" || !(await AudioEncoder.isConfigSupported(ENCODER)).supported)
      throw new Error("this browser does not encode voices");
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
    });
    try {
      const at = URL.createObjectURL(new Blob([WORKLET], { type: "text/javascript" }));
      await context.audioWorklet.addModule(at).finally(() => URL.revokeObjectURL(at));
      const node = new AudioWorkletNode(context, "mic", {
        channelCount: 1,
        channelCountMode: "explicit",
      });
      const encoder = new AudioEncoder({ output: say, error: (error) => console.warn(error) });
      encoder.configure(ENCODER);
      return new Mic(context, stream, node, encoder);
    } catch (error) {
      for (const track of stream.getTracks()) track.stop();
      throw error;
    }
  }
  private hear(packet: Float32Array<ArrayBuffer>): void {
    if (this.encoder.state !== "configured") return;
    for (const data of this.gate.pass(packet)) {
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
  private count = 0;
  /** When what follows the last begins, and how loud each part is. */
  private next = 0;
  private parts: [number, number][] = [];
  /** They begin, and this is not played yet. */
  private waiting: AudioBuffer[] = [];
  private patience = 0;
  private level = 0;
  /** Duller the further they turn away. */
  private muffle: BiquadFilterNode;
  private panner: PannerNode;
  private room: GainNode;
  /** How loud they are to be here. */
  private volume: GainNode;
  constructor(
    private context: AudioContext,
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
  }
  hear(data: Uint8Array<ArrayBuffer>): void {
    if (this.decoder?.state !== "configured") {
      const decoder = new AudioDecoder({
        output: (sound) => this.play(sound),
        error: (error) => console.warn(error),
      });
      decoder.configure({ codec: "opus", sampleRate: RATE, numberOfChannels: 1 });
      this.decoder = decoder;
    }
    const timestamp = this.count++ * 20_000;
    this.decoder.decode(new EncodedAudioChunk({ type: "key", timestamp, data }));
  }
  private play(sound: AudioData): void {
    const buffer = this.context.createBuffer(1, sound.numberOfFrames, sound.sampleRate);
    const samples = buffer.getChannelData(0);
    sound.copyTo(samples, { planeIndex: 0, format: "f32-planar" });
    sound.close();
    if (this.context.state !== "running") return;
    const now = this.context.currentTime;
    if (this.next > now + FULL) return;
    if (this.next >= now) return this.follow(buffer);
    // They begin, or what they say came too late.
    if (!this.waiting.length) this.patience = window.setTimeout(() => this.begin(), READY * 1000);
    this.waiting.push(buffer);
    if (this.waiting.reduce((sum, v) => sum + v.duration, 0) >= READY) this.begin();
  }
  private begin(): void {
    clearTimeout(this.patience);
    this.next = this.context.currentTime;
    for (const buffer of this.waiting.splice(0)) this.follow(buffer);
  }
  /** Play this after what came before it. */
  private follow(buffer: AudioBuffer): void {
    const source = new AudioBufferSourceNode(this.context, { buffer });
    source.connect(this.volume);
    source.start(this.next);
    this.parts.push([this.next, shown(loud(buffer.getChannelData(0)))]);
    this.next += buffer.duration;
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
    const now = this.context.currentTime;
    while (this.parts.length > 1 && this.parts[1]![0] <= now) this.parts.shift();
    const [first] = this.parts;
    if (!first || first[0] > now) return null;
    if (now > this.next + AFTER) {
      [this.parts, this.level] = [[], 0];
      return null;
    }
    this.level = Math.max(now < this.next ? first[1] : 0, this.level * 0.9);
    return this.level;
  }
  close(): void {
    clearTimeout(this.patience);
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
  /** `context` was made by a press, or it makes no sound. `say` sends what we
   *  say, and `silent` hears that there is no microphone. */
  constructor(
    private context: AudioContext,
    private say: (opus: EncodedAudioChunk) => void,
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
      const mic = await Mic.open(this.context, (opus) => {
        if (!this.muted) this.say(opus);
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
  hear(id: number, opus: Uint8Array<ArrayBuffer>): void {
    if (typeof AudioDecoder === "undefined") return;
    let speaker = this.speakers.get(id);
    if (!speaker) this.speakers.set(id, (speaker = new Speaker(this.context, this.walls)));
    speaker.hear(opus);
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
