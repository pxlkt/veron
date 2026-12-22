//! src/ui/mod.rs: a frame describes both drawing and interaction.
import type { Highlight, Rect } from "../contract.ts";
import { Highlights } from "./highlight.ts";
import { type Environment, ENVIRONMENTS } from "./environment.ts";
import { type Matrix, type Pair, Pose, type ZOrder, hit as meet } from "./geom.ts";
import { SCROLL_REST } from "./input.ts";
import { Layout } from "./layout.ts";
import { type Registry, placement } from "./registry.ts";
import type { Context, Item } from "./shell/canvas.ts";
import * as shell from "./shell/mod.ts";
import type { Cue } from "./shell/services.ts";
import * as camera from "./shell/camera.ts";
import * as theater from "./shell/theater.ts";

export class Desktop {
  /** Seconds on the frame clock. Every animation reads this. */
  now = 0;
  shell = new shell.Shell();
  layout = new Layout();
  /** Sounds and haptics to play this frame: what, which hand, where. */
  cues: [Cue, number, Matrix][] = [];
  /** Each hand's laser this frame: the ray and how far it reaches. */
  beams: [[Matrix, number] | null, [Matrix, number] | null] = [null, null];
  highlights = new Highlights();
  environment: Environment = ENVIRONMENTS[0]!;
  frame: Spec[] = [];
}
export interface Region {
  /** Left, top, width and height in surface UV. */
  rect: Rect;
  /** Corner radius as a fraction of the surface's height. */
  radius: number;
  action: shell.Btn;
}
/** Whether `uv` lies inside the rounded rectangle of a surface whose size is
 *  `size`. */
function contains(region: Region, uv: Pair, size: Pair): boolean {
  const [l, t, w, h] = region.rect;
  if (!(uv[0] >= l && uv[1] >= t && uv[0] < l + w && uv[1] < t + h)) return false;
  // Measure in meters so the corners stay round on wide surfaces.
  const r = Math.min(region.radius * size[1], (w * size[0]) / 2, (h * size[1]) / 2);
  const corner = (v: number, lo: number, extent: number, scale: number) => {
    const [p, half] = [(v - lo - extent / 2) * scale, (extent * scale) / 2];
    return Math.max(Math.abs(p) - half + r, 0);
  };
  return Math.hypot(corner(uv[0], l, w, size[0]), corner(uv[1], t, h, size[1])) <= r;
}
export interface Spec {
  key: string;
  owner: number | null;
  pose: Matrix;
  /** The picture's size in meters, which sets its resolution. */
  size: Pair;
  /** Drawn this many times its size, at the picture's own resolution. */
  scale: number;
  order: ZOrder;
  alpha: number;
  regions: Region[];
  /** Whether all of the surface stops a laser, or only its regions do. */
  solid: boolean;
  /** It is only what is drawn on it, with no glass behind that. */
  plain?: boolean;
  /** The lit region. */
  highlight: Highlight | null;
  items: Item[];
  revision: string;
  draw(c: Context): void;
}
/** How large it is where it stands, in meters. */
const sizeOf = ({ size, scale }: Spec): Pair => [size[0] * scale, size[1] * scale];
/** What a ray meets on the surface's regions. */
function hit(spec: Spec, ray: Matrix): [number, shell.Btn] | null {
  const met = Pose(ray).rayPlane(spec.pose);
  if (!met) return null;
  const [distance, at] = met;
  const size = sizeOf(spec);
  const uv: Pair = [at[0] / size[0] + 0.5, at[1] / size[1] + 0.5];
  const region = spec.regions.findLast((region) => contains(region, uv, size));
  return region ? [distance, region.action] : null;
}
/** The first surface a laser meets: how far along it, what pressing there
 *  does if anything, and the surface. */
export interface Touch {
  distance: number;
  action: shell.Btn | null;
  spec: Spec;
}
export function touch(frame: Spec[], ray: Matrix): Touch | null {
  let first: Touch | null = null;
  for (const spec of frame) {
    let met: Touch | null = null;
    const found = hit(spec, ray);
    if (found) met = { distance: found[0], action: found[1], spec };
    else if (spec.solid && spec.alpha > 0) {
      const at = meet({ pose: spec.pose, size: sizeOf(spec), curve: 0 }, ray);
      if (at) met = { distance: at[0], action: null, spec };
    }
    if (met && (!first || met.distance < first.distance)) first = met;
  }
  return first;
}
export function prepare(r: Registry): void {
  r.desktop.frame = shell.surfaces(r);
}
/** What the hands do this frame. */
export interface Sample {
  /** Where each hand points. */
  poses: [Matrix | null, Matrix | null];
  /** Each trigger. */
  clicks: [boolean, boolean];
  /** What each hand holds things with. */
  grips: [boolean, boolean];
  /** Right and up, and the hand whose stick that is. */
  scroll: Pair;
  stick: number | null;
  /** Both of them. */
  sticks: [Pair, Pair];
  /** X, which calls the taskbar, and Y, which held brings the world round and
   *  tapped sits down or stands up. */
  taskbar: boolean;
  face: boolean;
  /** A, and the left stick pressed. */
  jump: boolean;
  run: boolean;
}
export const IDLE: Sample = {
  poses: [null, null],
  clicks: [false, false],
  grips: [false, false],
  scroll: [0, 0],
  stick: null,
  sticks: [[0, 0], [0, 0]],
  taskbar: false,
  face: false,
  jump: false,
  run: false,
};
/** Has it scroll by whichever of its sticks is farther from rest. */
export function scrolls(sample: Sample): Sample {
  const [left, right] = sample.sticks;
  const stick = Math.hypot(...left) >= Math.hypot(...right) ? 0 : 1;
  const scroll = sample.sticks[stick];
  return { ...sample, scroll, stick: Math.hypot(...scroll) > 0 ? stick : null };
}
/** How far each hand's laser reaches before it meets a window. */
type Clients = [number, number];
export class Router {
  /** What was held down the frame before. */
  last: Sample = IDLE;
  /** The hand whose trigger went down last, which the pointer follows. */
  private left = false;
  hand(): number {
    return this.left ? 0 : 1;
  }
  /** Take in the hands, on the frame as it was last drawn. */
  deliver(r: Registry, sample: Sample): void {
    const d = r.desktop;
    const clients = sample.poses.map((ray) => {
      const windows = [...r.windows.values()].filter((w) => r.reachable(w.id));
      const met = windows.map((w) => (ray && meet(placement(w), ray)?.[0]) ?? Infinity);
      return Math.min(Infinity, ...met);
    }) as Clients;
    const s = theater.stride(d, camera.fly(d, sample), clients[0] < Infinity);
    const h = d.highlights;
    [h.hover, h.held] = [null, null];
    h.near = [];
    for (const hand of [0, 1]) {
      if (s.clicks[hand] && !this.last.clicks[hand]) this.left = hand === 0;
    }
    // The hand that scrolls points, too, unless something is held.
    const [x, y] = s.scroll.map(Math.abs) as Pair;
    if (
      s.stick !== null &&
      !s.clicks.includes(true) &&
      s.poses[s.stick] &&
      y > Math.max(SCROLL_REST, x)
    )
      this.left = s.stick === 0;
    shell.shortcuts(this, r, s);
    shell.route(this, r, s, clients);
    d.beams = s.poses.map((ray, i) => {
      // The laser stops at the first thing it meets.
      const distance = ray && Math.min(touch(d.frame, ray)?.distance ?? Infinity, clients[i]!);
      return ray && distance! < 10 ? [ray, distance!] : null;
    }) as Desktop["beams"];
    this.last = s;
  }
}
