//! src/ui/shell/camera.rs: a camera for pictures of oneself and whoever else is
//! in theater. Its window stands in the room, where it is put by hand, and shows
//! what the camera sees: what is behind the window, or flipped who stands before
//! it. As a drone it leaves the window and is flown with the sticks, which move
//! nobody meanwhile. Let go of, it stays where it has flown.
import { Dressing } from "../../avatar/dressed.ts";
import type { Finder, Person, View } from "../../contract.ts";
import { Glide, QUICK, Tween, ease } from "../anim.ts";
import * as chrome from "../chrome.ts";
import { type World, plan } from "../environment.ts";
import { type Matrix, type Pair, type Point, Pose, aimed, clamp, hit, wrap } from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import { Facing, around } from "../layout.ts";
import { type Desktop, type Sample, type Spec, scrolls } from "../mod.ts";
import { floorAt } from "../walk.ts";
import { Canvas, GLASS, type Rect, UNIT, WHITE, place as spot } from "./canvas.ts";
import * as lobby from "./lobby.ts";

export const KEY = "camera";
export const PILL = "camera.pill";
const OVER = "camera.over";
const TITLE = "Camera";
const SIZE: Pair = [420, 303];
/** Where on the window its picture is. */
const FINDER: Rect = [10, 10, 400, 225];
const ROW = 247;
const BUTTON = 44;
const GAP = 8;
/** The one that takes the picture, across. */
const SHUTTER = 52;
/** The picture in the window and what is over that are this far in front. */
const FRONT = 0.002;
/** It opens this far away and this far over eye level. */
const DEPTH = 0.9;
const RISE = -0.06;
/** It sees this far up for each meter ahead, as wide as its pictures are. */
const SIGHT = 0.5;
const ZOOMS = [0.6, 1, 1.5, 2, 3, 4];
const PLAIN = 1;
/** How long there is to get ready, in seconds. */
const COUNT = 5;
const NUMBER = 110;
/** The button in the picture's corner that has a drone back. */
const LAND: Rect = [FINDER[2] - 44, 8, 36, 36];
const FLASH = 0.4;
/** A drone's meters and radians a second, how soon it has them, and how far from
 *  its window it goes. */
const FLIES = 2;
const TURNS = 1.4;
const EASE = 7;
const FAR = 20;
/** It keeps this far off the floor, and looks this far up and down. */
const LOW = 0.12;
const STEEP = 1.45;
/** A stick pushed less than this far is at rest. */
const REST = 0.15;

export type Act =
  /** Bring it or put it away, from theater's panel. */
  | "Toggle"
  | "Close"
  /** Anywhere on the window, to hold it by. */
  | "Body"
  | "Take"
  /** Take one in a moment, or not after all. */
  | "Timer"
  /** Look the other way. A drone turns to us. */
  | "Flip"
  /** Fly it, or leave it where it is. */
  | "Drone"
  /** Have the drone back in the window. */
  | "Land"
  | { Zoom: number };
/** What flies it: both sticks, right and up, and whether the right one tilts
 *  it. */
interface Push {
  sticks: [Pair, Pair];
  tilts: boolean;
}
const still = (): Push => ({ sticks: [[0, 0], [0, 0]], tilts: false });
/** Away from its window, in the frame that the window stands in. */
class Drone {
  at: Point;
  /** To the right and up. */
  aim: Pair = [0, 0];
  speed: Point = [0, 0, 0];
  turning: Pair = [0, 0];
  /** From how the camera was. */
  constructor(at: Matrix) {
    this.at = Pose(at).origin();
    this.look(Pose(at).axis(2).map((v) => -v) as Point);
  }
  look([x, y, z]: Point): void {
    this.aim = [Math.atan2(x, -z), clamp(Math.atan2(y, Math.hypot(x, z)), -STEEP, STEEP)];
  }
  pose(): Matrix {
    return aimed(this.at, ...this.aim);
  }
  /** The left stick moves it level, ahead and to the side. The right one turns it
   *  round and moves it up and down, or tilts it with the trigger held. It turns
   *  the slower the closer it has zoomed in. */
  fly({ sticks, tilts }: Push, zoom: number, since: number): void {
    const push = (v: number) => {
      const by = Math.sign(v) * clamp((Math.abs(v) - REST) / (1 - REST), 0, 1);
      return by * Math.abs(by);
    };
    const k = 1 - Math.exp(-since * EASE);
    const [[side, ahead], [round, up]] = sticks.map((s) => s.map(push)) as [Pair, Pair];
    const [rises, looks] = tilts ? [0, up] : [up, 0];
    const [s, c] = [Math.sin(this.aim[0]), Math.cos(this.aim[0])];
    const to = [side * c + ahead * s, rises, side * s - ahead * c];
    for (let i = 0; i < 3; i++) {
      this.speed[i]! += (to[i]! * FLIES - this.speed[i]!) * k;
      this.at[i]! += this.speed[i]! * since;
    }
    const turns = TURNS / Math.max(zoom, 1);
    this.turning[0] += (round * turns - this.turning[0]) * k;
    this.turning[1] += (looks * turns - this.turning[1]) * k;
    this.aim[0] = wrap(this.aim[0] + this.turning[0] * since);
    this.aim[1] = clamp(this.aim[1] + this.turning[1] * since, -STEEP, STEEP);
  }
}
export class State {
  /** Where the window stands, from `base`. */
  at = new Glide();
  show = Tween.at();
  /** The room it was put in, if there is one. */
  room: World | null = null;
  flip = false;
  zoom = PLAIN;
  closer = Tween.at(ZOOMS[PLAIN]);
  drone: Drone | null = null;
  /** The sticks are the drone's. */
  steered = false;
  push = still();
  /** The right trigger went down for it, and is its own until it is let go. */
  trigger = false;
  /** Whether that was down the last time. */
  held = false;
  /** Counting down since then, with this many numbers told. */
  count: [number, number] | null = null;
  flash: number | null = null;
  /** A picture is to be taken of what this frame shows. */
  request = false;
  /** We ourselves, as others see us. */
  own = new Dressing();
  land(): void {
    [this.drone, this.steered] = [null, false];
  }
  open(): boolean {
    return this.show.target() > 0;
  }
  /** Whether the sticks are its own. */
  flies(): boolean {
    return this.open() && this.steered;
  }
}
/** The frame it stands in: the room's, which a walk or a turn moves round us, or
 *  without one the desktop's. A camera is as large as we make it, so this is not
 *  scaled. */
function base(d: Desktop): Matrix {
  const room = lobby.place(d);
  return room ? Pose(room[1]).squared() : d.layout.ground();
}
const roomOf = (d: Desktop): World | null => lobby.place(d)?.[0] ?? null;
export function stood(d: Desktop): Matrix {
  return Pose(base(d)).then(d.shell.camera.at.at(d.now));
}
/** A hand puts the window there, or lets it go there in `time`. */
export function stand(d: Desktop, at: Matrix, time: number): void {
  d.shell.camera.at.set(d.now, Pose(at).within(base(d)), time, "Out");
}
/** Put the window before the user, wherever they look, with the camera in it. */
function place(d: Desktop): void {
  const user = d.layout.user(d.shell.head);
  const ahead = around(0, RISE, DEPTH);
  const facing = d.shell.head && Facing.toward(d.shell.head);
  const at = facing ? Pose(facing.frame()).then(ahead) : d.layout.room(ahead);
  const s = d.shell.camera;
  s.at.snap(Pose(Pose(at).facing(user.eyes, user.up)).within(base(d)));
  s.room = roomOf(d);
  s.land();
}
function open(d: Desktop): void {
  if (d.shell.camera.show.value(d.now) === 0) d.shell.camera = new State();
  place(d);
  d.shell.camera.show.toggle(d.now, true, QUICK, "Out");
  d.cues.push(["open", 1, stood(d)]);
}
function close(d: Desktop): void {
  const s = d.shell.camera;
  s.count = null;
  s.land();
  s.show.toggle(d.now, false, QUICK, "Out");
}
function take(d: Desktop): void {
  Object.assign(d.shell.camera, { request: true, count: null, flash: d.now });
}
export function click(d: Desktop, act: Act): void {
  const s = d.shell.camera;
  if (act === "Toggle") {
    if (s.open()) return close(d);
    open(d);
    // It is there to be used now, and an open panel keeps it from that.
    d.shell.show(d.now, null);
  } else if (act === "Close") close(d);
  else if (act === "Take") take(d);
  else if (act === "Timer") s.count = s.count ? null : [d.now, 0];
  else if (act === "Flip") {
    if (s.drone) face(d);
    else s.flip = !s.flip;
  } else if (act === "Drone") {
    s.steered = !s.steered;
    if (s.drone) [s.drone.speed, s.drone.turning] = [[0, 0, 0], [0, 0]];
    else s.drone = new Drone(Pose(eye(d)).within(base(d)));
  } else if (act === "Land") s.land();
  else if (act !== "Body") {
    s.zoom = clamp(s.zoom + act.Zoom, 0, ZOOMS.length - 1);
    s.closer.set(d.now, ZOOMS[s.zoom]!, QUICK, "Out");
  }
}
/** Turn the drone to who flies it. */
function face(d: Desktop): void {
  const { drone } = d.shell.camera;
  if (!drone) return;
  const eyes = Pose(Pose(base(d)).inverse()).apply(Pose(d.shell.head ?? lobby.own(d)).origin());
  drone.look(eyes.map((v, i) => v - drone.at[i]!) as Point);
  drone.turning = [0, 0];
}
/** The sticks and the right trigger fly the drone, unless something else in front
 *  of the user or in a hand wants them. This is what is left for everything
 *  else. On the page the button looks round, and Shift is the trigger. */
export function fly(d: Desktop, sample: Sample): Sample {
  const s = d.shell;
  const c = s.camera;
  const page = s.page !== null;
  // The trigger still presses what its laser is on.
  const ray = sample.poses[1];
  const pressing = () =>
    ray !== null &&
    d.frame.some((v) => v.regions.length && hit({ pose: v.pose, size: v.size, curve: 0 }, ray));
  const flies = c.flies() && !s.holds() && !sample.grips.includes(true);
  const held = sample.clicks[1] && !page;
  c.trigger = held && (c.trigger || (flies && !c.held && !pressing()));
  c.held = held;
  c.push = still();
  if (flies) {
    c.push = { sticks: sample.sticks, tilts: c.trigger || (page && sample.run) };
    sample = scrolls({ ...sample, sticks: still().sticks });
  }
  return c.trigger ? { ...sample, clicks: [sample.clicks[0], false] } : sample;
}
export function update(d: Desktop, since: number): void {
  const { now, shell } = d;
  if (shell.camera.show.value(now) === 0 && !shell.camera.open()) {
    // What we have on is not kept for it.
    if (shell.camera.own.seen.length) shell.camera.own = new Dressing();
    return;
  }
  if (shell.camera.open() && !shell.theater.active()) close(d);
  // The room it stood in is gone.
  if (shell.camera.open() && shell.camera.room !== roomOf(d)) place(d);
  // How large the room is to us.
  const scale = 1 / shell.theater.build.small;
  const s = shell.camera;
  const { drone } = s;
  if (drone && s.steered) {
    drone.fly(s.push, s.closer.value(now), since);
    const from = Pose(s.at.at(now)).origin();
    const away = drone.at.map((v, i) => v - from[i]!) as Point;
    const share = FAR / Math.max(Math.hypot(...away), FAR);
    drone.at = from.map((v, i) => v + away[i]! * share) as Point;
    if (s.room) {
      const floor = floorAt(plan(s.room).ground, [drone.at[0] / scale, drone.at[2] / scale]);
      drone.at[1] = Math.max(drone.at[1], (floor + LOW) * scale);
    }
  }
  if (s.flash !== null && now - s.flash >= FLASH) s.flash = null;
  if (s.count) {
    const [start, told] = s.count;
    const passed = Math.trunc(now - start);
    if (passed >= COUNT) {
      take(d);
      // Nobody has pressed anything for this one.
      d.cues.push(["press", 1, eye(d)]);
    } else if (passed >= told) {
      s.count = [start, passed + 1];
      d.cues.push(["tick", 1, eye(d)]);
    }
  }
  if (shell.sees) dress(d, since);
}
/** We are in our own pictures whole, wherever our head and hands are now. */
function dress(d: Desktop, since: number): void {
  const { shell } = d;
  const { head, hands, curls, holds, ...body } = lobby.body(d);
  const { own } = shell.camera;
  const { closet } = shell.dressing;
  own.wear(closet.avatar, closet.worn(), 0);
  if (!head) {
    own.seen = [];
    return;
  }
  const { theater } = shell;
  const all = { head, hands, curls, holds, ...body };
  const stance = theater.stance(theater.seat[0].seat, all) ?? { Standing: { floor: lobby.FLOOR, air: 0 } };
  const { expression } = closet;
  own.step({ head, hands, curls, holds, stance, ring: theater.ring(theater.item()), mouth: [0, 0, 0], expression }, since);
}
/** Everyone the camera sees: all others, and us, each whole. */
function people(d: Desktop): Person[] {
  const { seen } = d.shell.camera.own;
  const own = seen.length ? [{ worn: seen, pose: lobby.own(d) }] : [];
  return [...lobby.people(d), ...own];
}
/** Where the camera is and the way it looks. */
function eye(d: Desktop): Matrix {
  const s = d.shell.camera;
  if (s.drone) return Pose(base(d)).then(s.drone.pose());
  const at = placeOn(stood(d), FINDER, 0);
  // The window's back is the camera's: it looks out of its front.
  return s.flip ? Pose(at).about(Pose(at).origin(), Pose(at).axis(1), Math.PI) : at;
}
/** The camera for everyone else, while there is one. */
export function shown(d: Desktop): Matrix | null {
  return d.shell.camera.open() ? eye(d) : null;
}
/** The camera for us: a drone. One in its window is where that is. */
export function flown(d: Desktop): Matrix | null {
  return d.shell.camera.drone ? shown(d) : null;
}
/** What the camera sees, while there is one. */
export function view(d: Desktop): View | null {
  const s = d.shell.camera;
  const high = SIGHT / s.closer.value(d.now);
  const wide = (high * FINDER[2]) / FINDER[3];
  if (s.show.value(d.now) <= 0) return null;
  return { pose: eye(d), fov: [-wide, wide, high, -high] };
}
/** The middle of a part of the window, this far in front of it. */
function placeOn(pose: Matrix, [x, y, w, h]: Rect, front: number): Matrix {
  return Pose(spot(pose, SIZE, [x + w / 2, y + h / 2])).translateLocal(0, 0, front);
}
const alphaOf = (d: Desktop): number => clamp(d.shell.camera.show.value(d.now), 0, 1) * d.shell.veil();
/** What it sees, where that is shown and how much. It is as bright as without a
 *  panel open. */
export function finder(d: Desktop): Finder | null {
  const seen = view(d);
  if (!seen) return null;
  const size: Pair = [FINDER[2] * UNIT, FINDER[3] * UNIT];
  return {
    view: seen,
    people: people(d),
    shade: d.shell.shade / d.shell.dimmed(),
    place: { pose: placeOn(stood(d), FINDER, FRONT), size, curve: 0 },
    alpha: alphaOf(d),
  };
}
/** The window, whose buttons light up like a panel's. */
export function draw(d: Desktop): Spec | null {
  const s = d.shell.camera;
  const alpha = alphaOf(d);
  if (alpha <= 0) return null;
  const [w, h] = SIZE;
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], 22, GLASS);
  c.hit([0, 0, w, h], 22, { Camera: "Body" });
  let x = FINDER[0];
  for (const [glyph, on, act] of [
    ["Drone", s.steered, "Drone"],
    ["Flip", s.flip && !s.drone, "Flip"],
    ["Timer", s.count !== null, "Timer"],
  ] as [Glyph, boolean, Act][]) {
    toggle(c, [x, ROW, BUTTON, BUTTON], glyph, on, act);
    x += BUTTON + GAP;
  }
  const disc = (v: number): Rect => [(w - v) / 2, ROW + (BUTTON - v) / 2, v, v];
  const shutter = disc(SHUTTER);
  c.outline(shutter, SHUTTER / 2, 2.5, WHITE);
  const inner = disc(SHUTTER - 11);
  c.fill(inner, inner[2] / 2, WHITE);
  c.hit(shutter, SHUTTER / 2, { Camera: "Take" });
  const right = FINDER[0] + FINDER[2];
  const far: Rect = [right - BUTTON, ROW, BUTTON, BUTTON];
  const near: Rect = [right - 2 * BUTTON - 56, ROW, BUTTON, BUTTON];
  c.button(near, { Glyph: "Minimize" }, { Camera: { Zoom: -1 } });
  c.button(far, { Glyph: "Plus" }, { Camera: { Zoom: 1 } });
  c.text([near[0] + BUTTON, ROW, 56, BUTTON], `${ZOOMS[s.zoom]}×`, 14);
  return settle(d, c.finish(KEY, stood(d), alpha));
}
function toggle(c: Canvas, r: Rect, glyph: Glyph, on: boolean, act: Act): void {
  if (on) c.primary(r, { Glyph: glyph }, { Camera: act });
  else c.button(r, { Glyph: glyph }, { Camera: act });
}
/** Nothing on it is there for the lasers on its way out, or while a panel has
 *  them. */
function settle(d: Desktop, spec: Spec): Spec {
  if (d.shell.camera.open() && !d.shell.holds()) return spec;
  return Object.assign(spec, { regions: [], solid: false });
}
/** What is over its picture, and its pill. */
export function extras(d: Desktop): Spec[] {
  const [s, now, alpha] = [d.shell.camera, d.now, alphaOf(d)];
  if (alpha <= 0) return [];
  const out: Spec[] = [];
  const [, , w, h] = FINDER;
  const c = new Canvas(w, h);
  if (s.flash !== null) {
    const left = 1 - ease("Out", clamp((now - s.flash) / FLASH, 0, 1));
    c.fill([0, 0, w, h], 0, [1, 1, 1, left * 0.8]);
  }
  if (s.count) {
    const left = Math.max(COUNT - Math.trunc(now - s.count[0]), 1);
    const r: Rect = [(w - NUMBER) / 2, (h - NUMBER) / 2, NUMBER, NUMBER];
    c.fill(r, NUMBER / 2, [0.05, 0.03, 0.08, 0.5]);
    c.numeral(r, `${left}`, NUMBER * 0.62);
  }
  if (s.drone) {
    const lit = chrome.step(d.highlights.amount({ Camera: "Land" }, now));
    c.fill(LAND, LAND[3] / 2, [0.05, 0.03, 0.08, 0.6]);
    c.fill(LAND, LAND[3] / 2, [1, 1, 1, lit]);
    c.glyph("Close", LAND, 20, "Bright");
    c.hit(LAND, LAND[3] / 2, { Camera: "Land" });
  }
  if (c.items.length) {
    const spec = settle(d, c.finish(OVER, placeOn(stood(d), FINDER, 2 * FRONT), alpha));
    out.push(Object.assign(spec, { plain: true, solid: false }));
  }
  const lit = chrome.step(d.highlights.amount({ Camera: "Close" }, now));
  const size = SIZE.map((v) => v * UNIT) as Pair;
  const pill = new Canvas(...(chrome.pillSize(size[0]).map((v) => v / UNIT) as Pair));
  pill.lone([0, 0, ...pill.size], TITLE, lit);
  pill.hit([0, 0, ...pill.size], pill.size[1] / 2, { Camera: "Body" });
  pill.hit(...chrome.closeButton(pill.size[0]), { Camera: "Close" });
  const spec = settle(d, pill.finish(PILL, chrome.pillPose(stood(d), size), alpha));
  out.push(Object.assign(spec, { plain: true, solid: false }));
  return out;
}
/** The button on theater's panel, in its corner. */
export function button(c: Canvas, s: State, r: Rect): void {
  toggle(c, r, "Camera", s.open(), "Toggle");
}
