//! What plays: a file, or a picture made up here to try the screen with.
import type { Screen } from "../contract.ts";
import { type Pair, clamp } from "../ui/geom.ts";
import { type MediaAction, NOTHING, type Player } from "../ui/shell/services.ts";

/** The app whose window it is. */
export const APP = "film";
/** Seconds that a press goes back or on. */
const SKIP = 10;
const LOUDER = 0.1;

export interface Film {
  title: string;
  /** In pixels. */
  size: Pair;
  /** Null while there is nothing to see. */
  picture(): Screen["picture"];
  playing: boolean;
  /** Seconds. */
  position: number;
  length: number;
  volume: number | null;
  /** How loud theater has it, from 0 to 1, whatever its own volume is. */
  loud: number;
  close(): void;
}
/** What samples are multiplied by, for a volume as the system has them. */
export const gain = (volume: number): number => volume ** 3;
/** Do what a button of the player says. */
export function act(film: Film, action: MediaAction): void {
  if (action === "toggle") film.playing = !film.playing;
  else if (action === "back" || action === "forward") {
    const to = film.position + (action === "back" ? -SKIP : SKIP);
    film.position = clamp(to, 0, film.length);
  } else if (film.volume !== null && (action === "quieter" || action === "louder")) {
    const by = action === "quieter" ? -LOUDER : LOUDER;
    film.volume = clamp(film.volume + by, 0, 1);
  }
}
/** `on` says whether its window is theater's screen. */
export function player(film: Film, on: boolean): Player {
  return {
    ...NOTHING,
    id: 1,
    screen: on,
    playing: film.playing,
    app: APP,
    icon: APP,
    title: film.title,
    position: Math.floor(film.position),
    length: Math.floor(film.length),
    seeks: film.length > 0,
    volume: film.volume !== null,
  };
}
export class Clip implements Film {
  readonly title: string;
  private at: string;
  private video = document.createElement("video");
  /** Its first frame is there, which the video itself says too early. */
  private begun = false;
  private own = 1;
  private share = 1;
  private constructor(file: File) {
    this.title = file.name.replace(/\.[^.]+$/, "");
    this.at = URL.createObjectURL(file);
    this.video.playsInline = true;
    this.video.requestVideoFrameCallback(() => (this.begun = true));
    this.video.src = this.at;
  }
  /** Once it is known how large it is. Fails for what the browser cannot
   *  play. */
  static async open(file: File): Promise<Clip> {
    const clip = new Clip(file);
    const { video } = clip;
    try {
      await new Promise((done, fail) => {
        video.onloadedmetadata = done;
        video.onerror = () => fail(video.error);
      });
      if (!video.videoWidth) throw new Error("no picture");
    } catch (error) {
      clip.close();
      throw error;
    }
    return clip;
  }
  get size(): Pair {
    return [this.video.videoWidth, this.video.videoHeight];
  }
  picture(): HTMLVideoElement | null {
    return this.begun ? this.video : null;
  }
  get playing(): boolean {
    return !this.video.paused;
  }
  set playing(on: boolean) {
    if (!on) this.video.pause();
    // A pause before it has begun is no failure.
    else this.video.play().catch((error: Error) => error.name === "AbortError" || console.error(error));
  }
  get position(): number {
    return this.video.currentTime;
  }
  set position(to: number) {
    this.video.currentTime = to;
  }
  get length(): number {
    return Number.isFinite(this.video.duration) ? this.video.duration : 0;
  }
  get volume(): number {
    return this.own;
  }
  set volume(to: number) {
    this.own = to;
    this.video.volume = to * gain(this.share);
  }
  get loud(): number {
    return this.share;
  }
  set loud(to: number) {
    this.share = to;
    this.volume = this.own;
  }
  close(): void {
    this.video.pause();
    this.video.removeAttribute("src");
    this.video.load();
    URL.revokeObjectURL(this.at);
  }
}
const BARS = ["#c0c0c0", "#c0c000", "#00c0c0", "#00c000", "#c000c0", "#c00000", "#0000c0"];
/** Color bars, a ball that crosses them, and a ramp from black to white. */
export class Pattern implements Film {
  readonly title = "Test pattern";
  readonly size: Pair = [1280, 720];
  readonly length = 60;
  volume = null;
  loud = 1;
  private canvas = document.createElement("canvas");
  /** Where it was, and when it was there. */
  private from = 0;
  private since: number | null = null;
  constructor() {
    [this.canvas.width, this.canvas.height] = this.size;
  }
  picture(): HTMLCanvasElement {
    const c = this.canvas.getContext("2d")!;
    const [w, h] = this.size;
    const bars = h * 0.75;
    for (const [i, color] of BARS.entries()) {
      c.fillStyle = color;
      c.fillRect(Math.floor((i * w) / BARS.length), 0, Math.ceil(w / BARS.length), bars);
    }
    const ramp = c.createLinearGradient(0, 0, w, 0);
    ramp.addColorStop(0, "#000");
    ramp.addColorStop(1, "#fff");
    c.fillStyle = ramp;
    c.fillRect(0, bars, w, h - bars);
    const t = this.position;
    c.fillStyle = "#fff";
    c.beginPath();
    c.arc(w * (0.5 + 0.4 * Math.sin(t)), bars * (0.5 + 0.3 * Math.cos(2 * t)), h / 12, 0, 7);
    c.fill();
    return this.canvas;
  }
  get playing(): boolean {
    return this.since !== null;
  }
  set playing(on: boolean) {
    this.from = this.position;
    this.since = on ? performance.now() : null;
  }
  get position(): number {
    const run = this.since === null ? 0 : (performance.now() - this.since) / 1000;
    return (this.from + run) % this.length;
  }
  set position(to: number) {
    this.from = to;
    if (this.playing) this.since = performance.now();
  }
  close(): void {}
}
