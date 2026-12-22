//! src/ui/shell/grab.rs: moving shell surfaces by hand. A grip on any bare part
//! of what stands with the taskbar holds all of that. The camera is held the
//! same way, by itself: it turns and tilts with the controller, as if it were in
//! the hand, and stays how it is left. On the page the pointer holds the camera,
//! with its button.
import { PANEL, QUICK } from "../anim.ts";
import { type Matrix, type Pair, Pose, clamp, dot } from "../geom.ts";
import { Hold, Trail, push as pushed } from "../hold.ts";
import type { Desktop, Sample } from "../mod.ts";
import * as camera from "./camera.ts";
import type { Shell } from "./mod.ts";
import * as taskbar from "./taskbar.ts";

/** Face me brings a surface home that is this far from there, as an angle from
 *  the eyes. */
const ASTRAY = 0.8;
/** And one that is this far out, or that shows the user its edge. */
const FAR = 2;
const EDGE_ON = 0.2;
/** How near to the hand and how far from it what is fixed to it goes. */
const REACH: Pair = [-9, -0.15];

/** The taskbar and everything attached to it, or the camera. */
export type Handle = "Taskbar" | "Camera";
/** What a grip on the surface with this key holds. All that has a place to be
 *  held by, but the camera, stands with the taskbar. */
export function handleOf(key: string): Handle | null {
  if (key === camera.KEY || key === camera.PILL) return "Camera";
  const attached = key === taskbar.KEY || key.startsWith("now") || PANELS.includes(key);
  return attached ? "Taskbar" : null;
}
const PANELS = ["theater", "share", "activity", "dressing", "leave"];
/** A surface in the hand. */
export interface Grab {
  hand: number;
  handle: Handle;
  /** Its laser carries it round the user, whom it faces, or it stands here, as
   *  the laser has its axes. */
  way: Hold | Matrix;
  trail: Trail;
  /** The last frame's time. */
  time: number;
}
/** Where the middle of what it holds stands in the room. */
function stood(d: Desktop, handle: Handle): Matrix {
  if (handle === "Camera") return camera.stood(d);
  return d.layout.room(Pose(d.shell.dock.at(d.now)).then(taskbar.home()));
}
/** Stand it there, or have it go there in `time`. */
function stand(d: Desktop, handle: Handle, at: Matrix, time: number): void {
  if (handle === "Camera") return camera.stand(d, at, time);
  const within = Pose(at).within(d.layout.frame());
  d.shell.dock.set(d.now, Pose(within).then(Pose(taskbar.home()).inverse()), time, "Out");
}
/** Take hold of `handle` where `ray` meets it, `length` along. */
export function take(d: Desktop, handle: Handle, hand: number, ray: Matrix, length: number): void {
  const at = stood(d, handle);
  const way =
    handle === "Camera" ? Pose(at).within(ray) : new Hold(at, ray, length, d.layout.user(d.shell.head));
  d.shell.grab = { hand, handle, way, trail: new Trail(at), time: d.now };
  d.cues.push(["pickup", hand, ray]);
}
/** A held surface follows its laser until the grip lets go, and then comes to
 *  face the user from where it is, unless it is fixed to the hand. Returns
 *  whether one is held, which takes the pointer from everything else. */
export function hold(d: Desktop, sample: Sample): boolean {
  const { grab } = d.shell;
  if (!grab) return false;
  const { hand, handle, way, trail } = grab;
  const ray = sample.poses[hand];
  const user = d.layout.user(d.shell.head);
  const held = d.shell.page === null ? sample.grips : sample.clicks;
  if (!held[hand]) {
    d.shell.grab = null;
    const at = way instanceof Hold ? way.squared(Pose(trail.at).apply(way.arm), user) : trail.at;
    stand(d, handle, at, QUICK);
    d.cues.push(["place", hand, ray ?? at]);
    return true;
  }
  if (ray) {
    const dt = clamp(d.now - grab.time, 0, 0.05);
    const by = pushed(sample.scroll[1], dt);
    push(d, way instanceof Hold ? 0 : by);
    const to =
      way instanceof Hold ? way.follow(ray, by, user) : Pose(ray).then(grab.way as Matrix);
    stand(d, handle, trail.step(to, dt), 0);
  }
  grab.time = d.now;
  return true;
}
/** What is fixed to the hand goes this much farther from it. */
export function push(d: Desktop, by: number): void {
  const { grab } = d.shell;
  if (!grab || grab.way instanceof Hold) return;
  grab.way = grab.way.map(([a, b, c, v], i) => [
    a,
    b,
    c,
    i === 2 ? clamp(v - by, ...REACH) : v,
  ]) as Matrix;
}
/** Whether a surface that opens at `home` in the world's frame has been left at
 *  `at`, somewhere the user facing them now would not find it. */
function astray(at: Matrix, home: Matrix): boolean {
  const [p, q] = [Pose(at).origin(), Pose(home).origin()];
  const [out, near] = [Math.hypot(...p), Math.hypot(...q)];
  const off = Math.acos(clamp(dot(p, q) / Math.max(out * near, 1e-6), -1, 1));
  const facing = -dot(p, Pose(at).axis(2)) / Math.max(out, 1e-6);
  return off > ASTRAY || out > FAR || facing < EDGE_ON;
}
/** The user has just been faced: what they would not find comes home. */
export function gather(s: Shell, now: number): void {
  const bar = taskbar.home();
  if (astray(Pose(s.dock.target()).then(bar), bar)) s.dock.set(now, LEVEL, PANEL, "InOut");
}
/** The taskbar opens before someone the world would face if it stood at `at` in
 *  its own frame. */
export function bring(s: Shell, now: number, at: Matrix): void {
  if (s.bar.show.value(now) === 0) s.dock.snap(at);
  else s.dock.set(now, at, PANEL, "InOut");
}
const LEVEL: Matrix = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]];
