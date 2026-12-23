//! src/ui/shell/tags.rs: who is who in a lobby. Everyone has their name over
//! their head, which fills with the color of voices while they speak, and what
//! they say over that, if the lobby writes it down. Their camera is a circle
//! with whose it is over it.
import { Dressing } from "../../avatar/dressed.ts";
import { type Curls, RELAXED, type Stance } from "../../avatar/figure.ts";
import type { Fetch, Look } from "../../avatar/mod.ts";
import { QUICK, Tween } from "../anim.ts";
import { type Matrix, type Pair, type Point, Pose, aimed, clamp, dot } from "../geom.ts";
import type { Desktop, Spec } from "../mod.ts";
import { Canvas, type Color, DARK, GLASS, UNIT, WHITE } from "./canvas.ts";
import { flown } from "./camera.ts";
import * as lobby from "./lobby.ts";
import * as talk from "./talk.ts";

/** What someone says, and what is shown while they do. */
const HEARD: Color = [0.243, 0.91, 0.839, 1];
/** The name's pill and the picture in it, in mockup pixels, and room round it
 *  for a voice to swell into. */
const HEIGHT = 36;
const PICTURE = 28;
const SWELL = 8;
const NAME = 15;
/** Bars that move with a voice, and the room they take with it. A microphone
 *  that is off has a mark there. */
const BARS = 4;
const VOICE = 30;
const MUTED = 20;
/** Captions: so wide, this large and this many lines, of the last words of so
 *  many letters. */
const WIDEST = 300;
const TEXT = 15;
const LINES = 3;
const LETTERS = 160;
const BESIDE: Pair = [15, 9];
/** They stay this long once they are complete, and longer for each letter. */
const STAY = 3;
const READ = 0.05;
/** A tag is this far over the top of the head, in meters, and the top this far
 *  over the eyes of whoever is not there to be measured. From `NEAR` it is as
 *  large as it is made. Further away it is larger, though it does not look
 *  it. */
const OVER = 0.06;
const TOP = 0.16;
const NEAR = 1.3;
const SIZES: Pair = [0.7, 7];
/** A camera's circle, and how far under whose it is. */
const CIRCLE = 40;
const UNDER = 8;
const COMES = 0.4;
const GOES = 0.3;
/** Nobody gets this far between two of their messages. */
const GONE = 1.5;
/** Where others are comes many times a second, but less often than a frame:
 *  they get there this much of the way each second. Bars follow a voice
 *  faster. */
const EASE = 16;
const FOLLOW = 20;

/** Where someone's head, hands and camera are, from where their seat's eyes are. */
export interface Body {
  head: Matrix | null;
  hands: [Matrix | null, Matrix | null];
  /** How far each hand's fingers are curled, 0 to 1, from the thumb on. */
  curls: Curls;
  /** They have stood up from their seat. */
  stands: boolean;
  /** They have walked away from it since, and others can have it. */
  left: boolean;
  /** They are in the air. */
  jumps: boolean;
  /** Their hands hold the controllers, as they do while they use the taskbar. */
  holds: boolean;
  /** The camera they take pictures with, which looks along its -z. */
  camera: Matrix | null;
}
/** Nobody yet. */
export const NOBODY: Body = {
  head: null,
  hands: [null, null],
  curls: [RELAXED, RELAXED],
  stands: false,
  left: false,
  jumps: false,
  holds: false,
  camera: null,
};
/** Someone else, as they are seen. */
export class Person {
  name = "";
  /** How wide that is. */
  wide = 0;
  /** What their camera is called, and how wide that is. */
  camera: [number, string] = [0, ""];
  muted = false;
  speaks = Tween.at();
  level = 0;
  private said = "";
  words: [talk.Page, Pair] | null = null;
  shown = Tween.at();
  private until = 0;
  /** Their avatar, and the expression they have. */
  dressing = new Dressing();
  private expression: string | null = null;
  constructor(
    readonly id: number,
    /** On its way to where they are. */
    public body: Body,
  ) {}
  /** They look like this. */
  wear(look: Look, fetch: Fetch): void {
    this.expression = look.expression;
    if (!this.dressing.has(look)) this.dressing.copy(look, fetch, this.id);
  }
  /** Where their eyes are, from their seat's. In a small avatar they are lower
   *  than those of who wears it. */
  eyes(): Matrix | null {
    return this.body.head && (this.dressing.figure()?.eyes() ?? this.body.head);
  }
  /** The top of their head, over their eyes. */
  top(): number {
    return this.dressing.figure()?.rig.top ?? TOP;
  }
  /** They are here now, sitting or standing like this, and speak this loud if
   *  they do. */
  update(now: number, since: number, body: Body, stance: Stance, ring: boolean, level: number | null): void {
    const [was, is] = [this.body.head, body.head];
    // Who is somewhere else all of a sudden did not go there.
    const gone = was && is && Math.hypot(...is.map((row, i) => row[3] - was[i]![3])) > GONE;
    const k = gone ? 1 : 1 - Math.exp(-since * EASE);
    const toward = (from: Matrix | null, to: Matrix | null) =>
      from && to ? Pose(Pose(from).blend(to, k)).squared() : to;
    this.body = {
      ...body,
      head: toward(this.body.head, body.head),
      hands: [toward(this.body.hands[0], body.hands[0]), toward(this.body.hands[1], body.hands[1])],
      curls: [0, 1].map((i) =>
        body.curls[i]!.map((to, f) => {
          const from = this.body.curls[i]![f]!;
          return from + (to - from) * k;
        }),
      ) as Curls,
      camera: toward(this.body.camera, body.camera),
    };
    if (level !== null) this.speaks.set(now, 1, COMES, "Spring");
    else this.speaks.set(now, 0, GOES, "Out");
    this.level += ((level ?? 0) - this.level) * Math.min(since * FOLLOW, 1);
    if (this.body.head) {
      // A mouth is never one shape for long.
      const open = clamp(this.level, 0, 1);
      const [wide, round] = [7.3, 5.1].map((v) => Math.max(Math.sin(now * v + v), 0) * open * 0.5);
      const { head, hands, curls, holds } = this.body;
      const { expression } = this;
      this.dressing.step(
        { head, hands, curls, holds, stance, ring, mouth: [open, wide!, round!], expression },
        since,
      );
    }
    this.shown.toggle(now, now < this.until, QUICK, "Out");
    if (this.shown.target() === 0 && this.shown.settled(now)) [this.words, this.said] = [null, ""];
  }
  call(name: string, muted: boolean): void {
    this.muted = muted;
    if (this.name === name) return;
    this.name = name;
    const wide = (v: string) => talk.plain(v, NAME, 1000)[1][0] + 3;
    const camera = `${name}’s camera`;
    this.wide = wide(name);
    this.camera = [wide(camera), camera];
  }
  /** This is what they have said since they last paused. */
  say(now: number, said: string): void {
    const text = said.trim();
    if (!text || text === this.said) return;
    this.said = text;
    const letters = [...text];
    this.until = now + STAY + READ * Math.min(letters.length, LETTERS);
    // Its end, from the beginning of a word.
    const start = Math.max(letters.length - LETTERS - 1, 0);
    let rest = letters.slice(start).join("");
    if (start > 0) rest = rest.slice(rest.indexOf(" ") + 1);
    for (;;) {
      const [page, size] = talk.plain(rest, TEXT, WIDEST);
      if (size[1] < TEXT * talk.SPACED * (LINES + 0.5)) {
        this.words = [page, size];
        return;
      }
      const next = rest.indexOf(" ") + 1;
      if (next === 0) return;
      rest = rest.slice(next);
    }
  }
}
/** Someone's picture in a circle. The placeholder is a grey Tworpian from the
 *  shoulders up. */
export function face(c: Canvas, [x, y]: Pair, size: number, picture?: string): void {
  const at = (a: number, b: number): Pair => [x + a * size, y + b * size];
  const grey = (v: number): Color => [v, v, v, 1];
  c.fill([x, y, size, size], size / 2, grey(0.24));
  if (picture && c.art([x, y, size, size], size / 2, picture, 1)) return;
  // The body ends with the circle.
  c.solid(
    [
      { Move: at(0.5, 0.6) },
      { Line: at(0.74, 0.939) },
      { Curve: [at(0.6, 1.02), at(0.4, 1.02), at(0.26, 0.939)] },
      "Close",
    ],
    grey(0.52),
  );
  c.fill([...at(0.23, 0.16), 0.54 * size, 0.54 * size], 0.27 * size, grey(0.76));
  for (const eye of [0.355, 0.565])
    c.fill([...at(eye, 0.38), 0.08 * size, 0.11 * size], 0.04 * size, grey(0.05));
}
/** A ring round a picture, for whoever speaks. */
export function ring(c: Canvas, [x, y]: Pair, size: number): void {
  c.outline([x - 2.5, y - 2.5, size + 5, size + 5], size / 2 + 2.5, 2, HEARD);
}
/** How large something is made that is read from this far away. */
export const sizeAt = (away: number): number => clamp((away / NEAR) ** 0.85, ...SIZES);
export function tag(p: Person, picture: string | undefined, now: number): Canvas {
  const k = p.speaks.value(now);
  const full = clamp(k, 0, 1);
  const mark = p.muted ? MUTED : 0;
  const left = PICTURE + 12;
  const most = left + p.wide + 14 + Math.max(mark, VOICE * 1.1);
  const c = new Canvas(most + 2 * SWELL, HEIGHT + 2 * SWELL);
  const wide = left + p.wide + 14 + mark + (VOICE - mark) * Math.max(k, 0);
  const [x, y] = [SWELL + (most - wide) / 2, SWELL];
  const [r, g, b] = HEARD;
  if (full > 0) {
    const by = SWELL * (0.2 + 0.8 * p.level) * full;
    c.fill([x - by, y - by, wide + 2 * by, HEIGHT + 2 * by], HEIGHT / 2 + by, [r, g, b, 0.3 * full]);
  }
  c.fill([x, y, wide, HEIGHT], HEIGHT / 2, GLASS);
  if (full > 0) {
    // It runs out from their picture and over their name.
    const run = HEIGHT + (wide - HEIGHT) * full;
    c.fill([x, y, run, HEIGHT], HEIGHT / 2, [r, g, b, Math.min(full * 4, 1)]);
  }
  face(c, [x + 4, y + 4], PICTURE, picture);
  const over = full * full;
  const dark: Color = [...DARK, 1];
  const ink = [1, 1, 1, 0.94].map((v, i) => v + (dark[i]! - v) * over) as Color;
  c.line([x + left, y, p.wide + 2, HEIGHT], p.name, NAME, { Color: ink });
  const end = x + wide - 14;
  if (full > 0) {
    for (let i = 0; i < BARS; i++) {
      const wave = 0.6 + 0.4 * Math.sin(now * 10 + i * 1.9);
      const high = 5 + 17 * p.level * wave;
      const at = end - (BARS - i) * 6 + 3;
      c.fill([at, y + (HEIGHT - high) / 2, 3, high], 1.5, [...DARK, over]);
    }
  } else if (p.muted) c.glyph("MicOff", [end - MUTED + 6, y, MUTED, HEIGHT], 18, "Dim");
  return c;
}
/** A camera is a circle, under whose it is. */
function camera(whose: [number, string] | null): Canvas {
  if (!whose) {
    const c = new Canvas(CIRCLE, CIRCLE);
    c.fill([0, 0, CIRCLE, CIRCLE], CIRCLE / 2, WHITE);
    return c;
  }
  const [w, name] = whose;
  const wide = w + 28;
  const high = HEIGHT + UNDER;
  const c = new Canvas(wide, high + CIRCLE);
  c.fill([0, 0, wide, HEIGHT], HEIGHT / 2, GLASS);
  c.text([0, 0, wide, HEIGHT], name, NAME);
  c.fill([(wide - CIRCLE) / 2, high, CIRCLE, CIRCLE], CIRCLE / 2, WHITE);
  return c;
}
/** Over everyone's head and where cameras are, for whoever looks from `d`'s. */
export function draw(d: Desktop, out: Spec[]): void {
  const own = lobby.own(d);
  const [up, scale] = [Pose(Pose(own).squared()).axis(1), Pose(own).scale()];
  const viewer = Pose(d.shell.head ?? own).origin();
  const there = d.shell.theater.amount(d.now);
  for (const [p, head] of lobby.heads(d)) {
    const middle = Pose(head).origin();
    const away = middle.map((v, i) => v - viewer[i]!) as Point;
    const size = sizeAt(Math.sqrt(dot(away, away)));
    const hang = (c: Canvas, key: string, high: number, alpha: number) => {
      const by = p.top() * scale + OVER + high * UNIT * size;
      const at = middle.map((v, i) => v + up[i]! * by) as Point;
      const pose = Pose(aimed(at, 0, 0)).facing(viewer, up);
      const spec = c.finish(key, pose, alpha * there);
      out.push(Object.assign(spec, { scale: size, solid: false, order: "Raised" }));
    };
    const c = tag(p, d.shell.lobby.portraits.get(p.id), d.now);
    const high = c.size[1];
    hang(c, `tag.${p.id}`, high / 2, 1);
    const shown = clamp(p.shown.value(d.now), 0, 1);
    if (!p.words || shown <= 0) continue;
    const [page, [w, h]] = p.words;
    const [side, over] = BESIDE;
    const [wide, tall] = [w + 2 * side, h + 2 * over];
    const words = new Canvas(wide, tall);
    words.fill([0, 0, wide, tall], 18, GLASS);
    // It is read in front of anything.
    words.fill([0, 0, wide, tall], 18, [0, 0, 0, 0.4]);
    words.page([side, over, w, h], page, 0);
    hang(words, `said.${p.id}`, high + tall / 2 - 10 * (1 - shown), shown);
  }
  const all = lobby.cameras(d).map(
    ([p, at]): [string, [number, string] | null, Matrix] => [`camera.${p.id}`, p.camera, at],
  );
  const own_ = flown(d);
  if (own_) all.push(["camera.own", null, own_]);
  for (const [key, whose, at] of all) {
    const middle = Pose(at).origin();
    const away = middle.map((v, i) => v - viewer[i]!) as Point;
    const size = sizeAt(Math.sqrt(dot(away, away)));
    const c = camera(whose);
    // The circle is where the camera is.
    const by = ((c.size[1] - CIRCLE) / 2) * UNIT * size;
    const pose = Pose(aimed(middle.map((v, i) => v + up[i]! * by) as Point, 0, 0)).facing(viewer, up);
    const spec = c.finish(key, pose, there);
    out.push(Object.assign(spec, { scale: size, solid: false, order: "Raised" }));
  }
}
