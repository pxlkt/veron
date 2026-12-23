//! src/ui/shell/theater.rs: a fullscreen window becomes a big screen,
//! everything else steps away and the room goes dark. Its panel picks the
//! environment and the screen's size, curve, lights and glow, and has the
//! lobby's card.
import { type Build, type Stance, WAIST, eyesIn, waistOf } from "../../avatar/figure.ts";
import { TALL } from "../../avatar/rig.ts";
import type { Glow } from "../../contract.ts";
import { Glide, PANEL as PANEL_TIME, Tween, ease } from "../anim.ts";
import * as chrome from "../chrome.ts";
import {
  ENVIRONMENTS,
  type Environment,
  type Room,
  WORLDS,
  type World,
  ambienceOf,
  between,
  hasDaylight,
  itemsOf,
  nameOf,
  partAt,
  drawn,
  plan as planOf,
  screenPose,
  seatFrame,
  type Seat,
} from "../environment.ts";
import {
  M,
  type Matrix,
  OUTPUT,
  PI,
  type Pair,
  type Point,
  Pose,
  TAU,
  aimed,
  clamp,
  dot,
  hit,
  single,
  sum,
  tenths,
} from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import { Facing } from "../layout.ts";
import { type Desktop, type Sample, type Spec, scrolls, touch } from "../mod.ts";
import { type Registry, placement } from "../registry.ts";
import { RUN, STANDS, Walk, floorAt, hangs, human, push, pushed, under } from "../walk.ts";
import { tide } from "../waves.ts";
import {
  BUTTON_RADIUS,
  Canvas,
  type Color,
  GLASS,
  HI,
  type Rect,
  type Seg,
  WHITE,
} from "./canvas.ts";
import * as camera from "./camera.ts";
import * as control from "./control.ts";
import * as dressing from "./dressing.ts";
import * as lobby from "./lobby.ts";
import { type Btn, type Shell, aside, stance, turn } from "./mod.ts";
import type { Cinema } from "./services.ts";
import type { Body } from "./tags.ts";
import * as tags from "./tags.ts";
import * as taskbar from "./taskbar.ts";

/** The screen hangs this far away and this far above the center point. */
const DEPTH = 3.2;
const RISE = 0.34;
/** Screen width, and how much each Size step changes it. */
const WIDTH = 5.5;
const STEP = 0.45;
const SIZES: Pair = [-3, 5];
/** A curved screen spans this many degrees of a cylinder. */
const ARC = 50;
const ENTER = 2;
const EXIT = 1.3;
const ASK_IN = 0.35;
const ASK_OUT = 0.2;
/** The pill on a chair a hand points at, how far over the cushion it is, and
 *  from how far away it is there. */
const SIT: Pair = [84, 36];
/** The one on what can be taken along. */
const TAKE: Pair = [144, 36];
const OVER = 0.14;
const FARTHEST = 4;
/** Whoever points at the picture, or this much of its size past it, does not
 *  mean a chair that is in between. */
const AROUND = 0.2;
/** The least a seat on the plan takes up to be pressed. */
const PRESSED = 13;
const CURVE_TIME = 0.8;
const GLOW_TIME = 0.6;
/** The other windows sink down and back as they fade. */
const SINK = [0.12, 0.4] as const;
/** House lights: how much of the environment is left with them down or up. */
const LIGHTS_DOWN = 0.36;
const LIGHTS_UP = 0.78;
/** The volume has this many steps, each of as many percent. */
export const LOUDEST = 10;
const GLOW = 0.55;
/** The glow reaches this far past the screen's edges. */
const GLOW_REACH = 1.5;
/** Mini windows stand in an arc behind the taskbar, this wide and this far
 *  apart along the arc. */
export const MINI_WIDTH = 0.8;
const MINI_PITCH = 0.83;
export const MINI_SIZE: Pair = [1024, 640];
const MINI_BOTTOM = taskbar.TOP + 0.035;
const MINI_BEHIND = 0.3;
const MINI_TILT = 16;
/** The pill under one, in mockup pixels, and how far its middle is below the
 *  window. */
const MINI_PILL = 290;
const MINI_DROP = 0.042;
/** `stage::MINIMIZE` in Rust. */
const MINIMIZE = 0.8;
/** A window pulled down from the desktop flies to its spot this long. */
const PULL = 0.6;
/** A seat is left once they are this far from its edges, and one this near is
 *  sat down in without pointing at it. */
const LEAVES = 0.6;
const REACH = 0.8;
/** Changing seats is a blink: this long, and dark at this share of it, when
 *  the room is swapped. */
const BLINK = 0.36;
const SHUT = 0.4;
/** Who falls into the water sees all color drain away, for as long as this.
 *  Then a word comes up before them, over so long, and in the end they are back
 *  in their seat. */
const DRAIN = 0.5;
const WORD: Pair = [0.45, 0.35];
const LIES = 3.2;
/** The word's strip in mockup pixels, and how far from them it hangs. */
const STRIP: Pair = [2600, 330];
const BLOOD: Color = [0.86, 0.09, 0.11, 1];
const AWAY = 2.6;
/** Who walks into another part of a room has the film follow them there: it
 *  goes dark on one screen and comes on on the other. */
const CARRY = 0.6;
/** The panel: the picker, the lobby's card and who we are, side by side. The
 *  seats of a room are behind the picker's button. A guest has nothing to pick
 *  but a seat, so they have those in its place. */
const HEIGHT = lobby.HEIGHT;
const PICKER = 236;
/** Where its last row is. */
const BOTTOM = HEIGHT - 44;
/** What the picker has room for between its edges. */
const INSET = 12;
const INNER = PICKER - 2 * INSET;
const GAP = 10;
const TILT = 10;
/** A seat someone else has, in the color of the screen on the plan. */
const TAKEN: Color = [1, 0.85, 0.6, 0.6];
/** One's own, for as long as one walks about. */
const LEFT: Color = [1, 1, 1, 0.55];

/** What the picker shows: the rooms, or their seats, which without a room are
 *  the screen's size and curve. A browser hosts nothing. */
export type Side = "Scenes" | "Seats";
export type Tab = "Rooms" | "Ambient";
export type Scene = { Ambient: Environment } | { Room: World };
export type { Glow } from "../../contract.ts";
export type TimeOfDay = "Day" | "Sunset" | "Night";
const phase = (time: TimeOfDay): number => ["Day", "Sunset", "Night"].indexOf(time);
/** `Room` in src/lobby/wire.rs: what a lobby's host has chosen. */
/** What is to be heard of the room itself: one of assets/ambience, and how loud,
 *  from 0 to 1. */
export interface Bed {
  name: string | null;
  loud: number;
}
export interface Hosted {
  /** Without a room it is the environment. */
  world: World | null;
  environment: Environment;
  time: number;
  lights: boolean;
  glow: boolean;
  curve: boolean;
  size: number;
  /** Something plays there. */
  plays: boolean;
}
/** The screen's window and a mini one flying to each other's place. */
interface Trade {
  /** Each window, where it was and how wide. */
  from: [number, Matrix, number][];
  along: Tween;
}
/** A seat, and where the head of whoever took it was from the center point.
 *  The room stands so that the seat's eyes are theirs. Once they have got up it
 *  stands so for wherever they have walked, and the seat is still theirs until
 *  they have left it. */
interface Seated {
  seat: number;
  head: Point;
  walk: Walk | null;
  left: boolean;
  /** Where the word hangs that they have before them once they fell. */
  word: Matrix | null;
}
const taking = (seat: number, head: Point): Seated => ({ seat, head, walk: null, left: false, word: null });
export interface Mini {
  id: number;
  /** The size it has on the desktop, which it gets back. */
  normal: Pair;
  /** It came from the layout, and goes back to its spot there. */
  pulled: boolean;
  /** 0 at its spot on the desktop, 1 above the taskbar. */
  down: Tween;
  /** 1 once it has gone into its icon on the taskbar: minimized. */
  away: Tween;
}
/** How much of its place beside the others it takes. */
const takes = (m: Mini, now: number): number => 1 - clamp(m.away.value(now), 0, 1);
export class Theater {
  daylight = Tween.at(phase("Sunset"));
  screen: number | null = null;
  prompt: number | null = null;
  asking = Tween.at();
  transition = Tween.at();
  /** Theater's own environment. The desktop's returns on exit. */
  environment: Environment = ENVIRONMENTS[0]!;
  room: World = "Cinema";
  /** The seat taken in the room, the one before it, and the blink between
   *  them, 0 to 1. */
  seat: [Seated, Seated] = [
    taking(planOf("Cinema").home, [0, 0, 0]),
    taking(planOf("Cinema").home, [0, 0, 0]),
  ];
  /** How large the avatar is that they look out of, which everything in a room
   *  is seen from: they are in its place, with its eyes. */
  build: Build = { small: 1, sits: null };
  blink = Tween.at(1);
  /** They sit down, and once it is dark the world comes round to them. */
  turns = false;
  /** The part of the room the film is on in and the one it was on in before,
   *  and how far it has got from there, 0 to 1. */
  parts: Pair = [0, 0];
  carried = Tween.at(1);
  /** How much of the way from the center point to their head whoever is seated
   *  still has. */
  aside = Tween.at(1);
  /** Where the left stick pushes, right and forward, and whether it is for
   *  walking until it rests again. */
  push: Pair = [0, 0];
  strides: boolean | null = null;
  /** They hold the stick down, to run. */
  runs = false;
  /** What of the room's items they have on, by its place among them. */
  private has: number | null = null;
  /** How far the time that waves go by is ahead of the shell's own. Whatever plays
   *  the shell by a clock of its own leaves it at 0. */
  tides: number | null = null;
  /** Where their hands point. */
  points: Sample["poses"] = [null, null];
  immersion = Tween.at(1);
  tab: Tab = "Rooms";
  side: Side = "Scenes";
  /** The taskbar has been called back with X. */
  menu = false;
  /** Where the taskbar was on the desktop, for after theater. */
  desk: Matrix = new Glide().target();
  size = 0;
  zoom = Tween.at();
  curve = false;
  bend = Tween.at();
  lights = false;
  house = Tween.at();
  glow = true;
  /** How loud what is on the screen is, for us alone, in steps of a tenth, and what
   *  was last asked for. */
  volume = LOUDEST;
  /** Something plays, and the room keeps quiet. */
  plays = false;
  private told = 100;
  spill = Tween.at(1);
  glowing: Glow | null = null;
  cinema: Cinema = { active: false, unavailable: null };
  /** Mini windows: opened while in theater, or pulled down into it from the
   *  desktop. */
  mini: Mini[] = [];
  trade: Trade | null = null;
  /** 0 on the desktop, 1 in theater. */
  amount(now: number): number {
    return this.transition.value(now);
  }
  /** Entering or in theater, as opposed to leaving it. */
  active(): boolean {
    return this.transition.target() > 0;
  }
  /** Whether this of what the room has goes round the waist. */
  ring(item: number | null): boolean {
    return item !== null && itemsOf(this.room)[item]?.floats != null;
  }
  /** How whoever has this seat holds themselves with their head where `body`
   *  has it from its eyes, or null without a room. */
  stance(seat: number, { head, stands, jumps }: Body): Stance | null {
    const taken = this.immersion.target() > 0 && planOf(this.room).seats[seat];
    if (!taken) return null;
    if (!stands || !head) return { Seated: taken.rest };
    const [x, , z] = Pose(seatFrame(this.room, seat)).apply(Pose(head).origin());
    const below = under(planOf(this.room).ground, [x, z]);
    // Their feet come along, drawn up a little.
    const hung = (over: number): Stance => {
      const [air, up] = hangs(over);
      return { Standing: { floor: STANDS + over - head[1][3] - up, air } };
    };
    if (below === null) return hung(1);
    const floor = taken.eye[1] - below;
    const over = head[1][3] + floor - STANDS;
    return jumps && over > 0 ? hung(over) : { Standing: { floor, air: 0 } };
  }
  /** Where the head would be, from the eyes of their seat, of someone as tall as
   *  people are who holds it like this in their place: what others are told, who see an
   *  avatar do as whoever is in it does. `stance` goes back from that. */
  human([x, y, z]: Point): Point {
    const { small } = this.build;
    const there = this.immersion.target() > 0;
    const { seat } = this.seat[0];
    const taken = planOf(this.room).seats[seat]!;
    if (there && !this.stood()) {
      const [a, b, c] = eyesIn(this.build, taken.rest);
      return [(x - a) / small, (y - b) / small, (z - c) / small];
    }
    let floor: number | null = lobby.FLOOR;
    if (there) {
      const [a, , c] = Pose(seatFrame(this.room, seat)).apply([x, y, z]);
      const below = under(planOf(this.room).ground, [a, c]);
      floor = below === null ? null : taken.eye[1] - below;
    }
    return [x, human(y, floor, small, this.jumps()), z];
  }
  /** They look out of another avatar. */
  grow(build: Build): void {
    if (JSON.stringify(this.build) === JSON.stringify(build)) return;
    this.build = build;
    for (const { walk } of this.seat) walk?.grow(build.small * TALL);
  }
  /** Only watching: in theater with the taskbar away. */
  watching(): boolean {
    return this.active() && !this.menu;
  }
  /** The room round the viewer, for a desktop that `stands` round them. It
   *  is level even when that leans back. */
  world(now: number, stands: Facing): Room | null {
    const amount = this.amount(now) * this.immersion.value(now);
    const [seat, blink] = this.seated(now);
    const { rest } = planOf(this.room).seats[seat.seat]!;
    let viewer = Pose(seatFrame(this.room, seat.seat)).translateLocal(...eyesIn(this.build, rest));
    if (seat.walk) {
      const { at } = seat.walk;
      viewer = viewer.map(([a, b, c], i) => [a, b, c, at[i]!]) as Matrix;
    }
    const aside = this.aside.value(now);
    stands.center = stands.center.map((v, i) => v + seat.head[i]! * aside) as Point;
    if (amount <= 0) return null;
    return {
      world: this.room,
      part: this.film(now)[0],
      time: hasDaylight(this.room) ? this.daylight.value(now) : 0,
      amount,
      // Whoever is small is so because all else is large.
      frame: Pose(stands.upright()).then(Pose(Pose(viewer).inverse()).times(1 / this.build.small)),
      blink,
      drained: this.fallen(now, 0, DRAIN),
      tide: this.tide(now),
    };
  }
  /** The seat the room is seen from, and how dark it is in between two. */
  seated(now: number): [Seated, number] {
    const t = this.blink.value(now);
    return t < SHUT ? [this.seat[1], t / SHUT] : [this.seat[0], (1 - t) / (1 - SHUT)];
  }
  /** Whoever has their head at `head` from the center point takes `seat`. */
  sit(now: number, seat: number, head: Point): void {
    // The one before is seen until it is dark.
    const [before] = this.seated(now);
    const aside = this.aside.value(now);
    const was = before.head.map((v) => v * aside) as Point;
    this.aside = Tween.at(1);
    this.seat = [
      taking(seat, head),
      { ...before, head: was },
    ];
    this.has = null;
  }
  /** The time that waves go by. */
  tide(now: number): number {
    return now + (this.tides ?? 0);
  }
  /** What of the room they have on. */
  item(): number | null {
    return this.active() && this.stood() ? this.has : null;
  }
  /** How far whoever fell into the water has got with something that begins and
   *  takes this many seconds, from 0 to 1. */
  fallen(now: number, begins: number, takes: number): number {
    const fell = this.seated(now)[0].walk?.fell ?? null;
    return fell === null ? 0 : ease("InOut", clamp((fell - begins) / takes, 0, 1));
  }
  /** Whoever has lain in the water for long enough is back where they came
   *  from: in their seat, or beside it if it is someone else's by now. */
  wake(now: number, free: boolean, head: Point): void {
    const [{ seat, walk }] = this.seat;
    // Rounding, which Rust has another of, takes no frame more.
    if ((walk?.fell ?? 0) < LIES - 1e-4) return;
    this.sit(now, seat, head);
    this.turns = free;
    // Whoever still holds the stick does not go right back.
    this.strides = false;
    if (!free) {
      this.seat[0].walk = Walk.beside(planOf(this.room).ground, seatFrame(this.room, seat), this.build.small * TALL);
      this.seat[0].left = true;
    }
    this.blink = Tween.at();
    this.blink.set(now, 1, BLINK, "InOut");
  }
  /** The room stands from now on so that their real `head` is where it is in
   *  it, which moves nothing. That is where they are, in the room. */
  private settle(now: number, head: Matrix, stands: () => Facing): Point | null {
    const room = this.world(now, stands());
    if (!room) return null;
    const { center } = stands();
    this.seat[0].head = Pose(head).origin().map((v, i) => v - center[i]!) as Point;
    this.aside = Tween.at(1);
    return Pose(Pose(head).within(room.frame)).origin();
  }
  /** Get up, once the room is there. */
  private rise(now: number, head: Matrix | null, stands: () => Facing): void {
    const there = this.active() && this.amount(now) * this.immersion.value(now) === 1;
    if (this.stood() || !there || !this.immersion.target() || this.blink.value(now) < 1) return;
    const seat = seatFrame(this.room, this.seat[0].seat);
    const from = (head && this.settle(now, head, stands)) ?? Pose(seat).origin();
    this.seat[0].walk = Walk.begin(planOf(this.room).ground, seat, from, this.build.small * TALL);
  }
  /** As tall as whoever stands, however they hold their head now. */
  private stretch(now: number, head: Matrix | null, stands: () => Facing): void {
    const at = head && this.settle(now, head, stands);
    if (at) this.seat[0].walk!.at = at;
  }
  /** Off the floor, or first out of the seat. */
  jump(now: number, head: Matrix | null, stands: () => Facing): void {
    const { walk } = this.seat[0];
    if (walk) walk.jump();
    else this.rise(now, head, stands);
  }
  jumps(): boolean {
    const { walk } = this.seat[0];
    return walk !== null && (walk.jumps() || walk.floats);
  }
  /** Sit down in the chair they stand at, which `take` does, or get up from the
   *  one they are in. With no chair near, they stand as tall as they do. */
  sitOrStand(d: Desktop, take: (b: { Seat: number } | { Item: number }) => void): void {
    const { now, shell } = d;
    const { head } = shell;
    const stands = () => d.layout.stands();
    const { walk } = this.seat[0];
    if (!walk) return this.rise(now, head, stands);
    if (walk.risen() < 1 || walk.jumps()) return;
    const room = this.world(now, stands());
    const [x, , z] = room && head ? Pose(Pose(head).within(room.frame)).origin() : walk.at;
    // What lies there to be taken comes first.
    const there = itemsOf(this.room).findIndex((item) =>
      item.piles.some(([a, b, r]) => Math.hypot(x - a, z - b) < r + REACH),
    );
    if (there >= 0) return take({ Item: there });
    const plan = planOf(this.room);
    let [near, nearest]: [number | null, number] = [null, REACH];
    for (const [i, seat] of plan.seats.entries()) {
      const far = away(seat, [x, z]);
      if (far >= nearest || shell.lobby.taken(i) || between(plan, [x, z], middle(seat)[0])) continue;
      [near, nearest] = [i, far];
    }
    if (near === null) this.stretch(now, head, stands);
    else take({ Seat: near });
  }
  /** In a room with the taskbar away, the buttons are for getting about. */
  roams(): boolean {
    return this.watching() && this.immersion.target() > 0;
  }
  /** Whether they have got up from their seat. */
  stood(): boolean {
    return this.seat[0].walk !== null;
  }
  /** The part of the room the film is on in, and how much of it is gone from
   *  the screen there, on its way from another. */
  film(now: number): [number, number] {
    const k = this.carried.value(now);
    return [this.parts[k < 0.5 ? 1 : 0], 1 - Math.abs(1 - 2 * k)];
  }
  /** The part of the room they are in. */
  part(now: number): number {
    const plan = planOf(this.room);
    const [{ seat, walk }] = this.seated(now);
    return walk ? partAt(plan, walk.at, this.parts[0]) : plan.seats[seat]!.part;
  }
  /** Go where the stick pushes for `since` seconds, and have the film follow. */
  stroll(now: number, since: number, head: Matrix | null, stands: () => Facing): void {
    const { ground, seats } = planOf(this.room);
    const shown = this.active() && this.immersion.target() > 0;
    const still = this.blink.value(now) === 1;
    if (pushed(this.push)) this.rise(now, head, stands);
    this.tides ??= tide() - now;
    const [own] = this.seat;
    const room = shown && head && own.walk && this.world(now, stands());
    if (room && own.walk) {
      const within = Pose(Pose(head).within(room.frame)).squared();
      const [x, , z] = Pose(within).origin();
      const aside: Pair = [x - own.walk.at[0], z - own.walk.at[2]];
      const to = push(this.push, within).map((v) => v * (this.runs ? RUN : 1)) as Pair;
      own.walk.tide = this.tide(now);
      // Whose waist is lower sits higher out of the water.
      const floats = this.has === null ? null : itemsOf(this.room)[this.has]!.floats;
      own.walk.buoy = floats === null ? null : floats + waistOf(this.build) - WAIST;
      own.walk.update(ground, to, aside, since);
      const at: Pair = [own.walk.at[0] + aside[0], own.walk.at[2] + aside[1]];
      own.left ||= away(seats[own.seat]!, at) > LEAVES;
      if (own.walk.fell !== null && !own.word) {
        // Level before them, however they look, and there it stays.
        const [x, z] = push([0, 1], head);
        const [a, b, c] = Pose(head).origin();
        own.word = aimed([a + AWAY * x, b, c + AWAY * z], Math.atan2(x, -z), 0);
      }
    }
    const part = this.part(now);
    if (part === this.parts[0]) return;
    this.parts = [part, this.film(now)[0]];
    // While a seat is changed the room is dark anyway, and in some the film is on
    // wherever one goes.
    const fades = still && !planOf(this.room).parts[part]!.copies.length;
    this.carried = Tween.at(fades ? 0 : 1);
    if (fades) this.carried.set(now, 1, CARRY, "InOut");
  }
  /** Whether they are in the dark on their way to a seat, which happens once for
   *  each: their head is the center point from now on. */
  lands(now: number): boolean {
    const lands = this.turns && this.blink.value(now) >= SHUT;
    if (lands) {
      this.turns = false;
      this.seat[0].head = [0, 0, 0];
      this.aside = Tween.at(1);
    }
    return lands;
  }
  /** The world comes round to the user, and its center point to their head. */
  face(now: number): void {
    this.aside.set(now, 0, PANEL_TIME, "InOut");
  }
  /** Layout windows that theater keeps out of sight and reach. */
  hides(id: number): boolean {
    return this.screen !== null && this.screen !== id && !this.isMini(id);
  }
  isMini(id: number): boolean {
    return this.mini.some((m) => m.id === id);
  }
  /** Start turning window `id` into the screen. */
  begin(now: number, id: number): void {
    this.screen = id;
    this.menu = false;
    this.transition.toggle(now, true, ENTER, "InOut");
  }
  /** What is heard of the room by itself while nothing plays. */
  ambience(now: number): Bed {
    const there = this.active() && this.immersion.target() > 0;
    return {
      name: (there && ambienceOf(this.room)[this.part(now)]) || null,
      // Whoever has it quiet wants it quiet.
      loud: this.plays ? 0 : this.volume / LOUDEST,
    };
  }
  /** The volume in percent, if it has changed since the last time. */
  louder(): number | null {
    const loud = this.volume * LOUDEST;
    const before = this.told;
    this.told = loud;
    return loud === before ? null : loud;
  }
  width(now: number): number {
    return WIDTH + this.zoom.value(now) * STEP;
  }
  /** Have the room as the host of a lobby has it. */
  follow(now: number, to: Hosted, head: Point): void {
    this.plays = to.plays;
    const world = this.immersion.target() > 0 ? this.room : null;
    const click = (b: Btn) => this.click(now, b, head);
    // One from before all lobbies were in a room may have none.
    const room = to.world ?? world ?? this.room;
    if (world !== room) click({ Scene: { Room: room } });
    if (this.lights !== to.lights) click("Lights");
    if (this.glow !== to.glow) click("Glow");
    if (this.curve !== to.curve) click("Curve");
    if (this.size !== to.size) click({ Size: to.size - this.size });
    this.daylight.set(now, clamp(to.time, 0, 2), 1.5, "InOut");
  }
  houseLights(now: number): number {
    const left = LIGHTS_DOWN + (LIGHTS_UP - LIGHTS_DOWN) * this.house.value(now);
    return 1 - this.amount(now) * (1 - left);
  }
  /** `head` is where the user's is from the center point. */
  click(now: number, b: Btn, head: Point): void {
    if (b === "Curve") {
      this.curve = !this.curve;
      this.bend.toggle(now, this.curve, CURVE_TIME, "InOut");
    } else if (b === "Lights") {
      this.lights = !this.lights;
      this.house.toggle(now, this.lights, GLOW_TIME, "Out");
    } else if (b === "Glow") {
      this.glow = !this.glow;
      this.spill.toggle(now, this.glow, GLOW_TIME, "Out");
    } else if (typeof b !== "object") return;
    else if ("Side" in b) this.side = b.Side;
    else if ("Tab" in b) this.tab = b.Tab;
    else if ("Scene" in b) {
      if ("Ambient" in b.Scene) {
        this.environment = b.Scene.Ambient;
        this.immersion.toggle(now, false, CURVE_TIME, "InOut");
      } else {
        const room = b.Scene.Room;
        if (this.room !== room) {
          const { home, seats } = planOf(room);
          for (const seated of this.seat) Object.assign(seated, { seat: home, walk: null, left: false, word: null });
          this.parts = [seats[home]!.part, seats[home]!.part];
          this.carried = Tween.at(1);
          this.has = null;
        }
        this.room = room;
        this.immersion.toggle(now, true, CURVE_TIME, "InOut");
      }
    } else if ("TimeOfDay" in b) this.daylight.set(now, phase(b.TimeOfDay), 1.5, "InOut");
    else if ("Seat" in b) {
      const seat = b.Seat;
      const elsewhere = seat !== this.seat[0].seat || this.stood();
      if (seat < planOf(this.room).seats.length && elsewhere) {
        this.sit(now, seat, head);
        this.turns = true;
        this.blink = Tween.at();
        this.blink.set(now, 1, BLINK, "InOut");
      }
    } else if ("Item" in b) {
      if (b.Item < itemsOf(this.room).length && this.stood()) this.has = this.has === b.Item ? null : b.Item;
    } else if ("Volume" in b) this.volume = clamp(this.volume + b.Volume, 0, LOUDEST);
    else if ("Size" in b) {
      this.size = clamp(this.size + b.Size, ...SIZES);
      this.zoom.set(now, this.size, PANEL_TIME, "Spring");
    }
  }
}
/** The left stick walks through the room, as long as nothing else wants it: a
 *  panel that it scrolls, or the window which its laser is `over`. Whatever has
 *  it keeps it until it rests. This is what is left for everything else. Where
 *  the hands point is kept, for the chairs. */
export function stride(d: Desktop, sample: Sample, over: boolean): Sample {
  const { theater: t, open } = d.shell;
  t.points = sample.poses;
  // An open panel keeps the laser from what is behind it.
  const busy =
    open === "Activity" ||
    open === "Dressing" ||
    (over && !d.shell.holds()) ||
    sample.grips.includes(true) ||
    // It has the sticks even while something else borrows them.
    d.shell.camera.flies();
  const [left, right] = sample.sticks;
  t.push = [0, 0];
  t.runs = sample.run && t.roams();
  if (!pushed(left)) {
    t.strides = null;
    return sample;
  }
  const room = t.active() && t.immersion.target() > 0;
  t.strides ??= room && !busy;
  if (!t.strides || !room) return sample;
  t.push = left;
  return scrolls({ ...sample, sticks: [[0, 0], right] });
}
/** A client asks to be fullscreen or no longer. */
export function request(r: Registry, id: number, on: boolean): void {
  const now = r.desktop.now;
  const t = r.desktop.shell.theater;
  if (!on) {
    // Nobody hosts a lobby here, whose others would go on watching.
    if (t.screen === id) exit(r);
    else {
      if (t.prompt === id) t.asking.toggle(now, false, ASK_OUT, "Out");
      r.command({ Respond: [id, "Fullscreen", false] });
    }
  } else if (t.screen === id && t.active()) {
    r.command({ Respond: [id, "Fullscreen", true] });
  } else if (t.screen !== null) {
    fill(r, id);
  } else {
    const old = t.prompt;
    t.prompt = id;
    t.asking.toggle(now, true, ASK_IN, "Spring");
    if (old !== null && old !== id) fill(r, old);
  }
}
/** Fullscreen without theater: the app fills its own window. */
function fill(r: Registry, id: number): void {
  r.command({ Respond: [id, "Fullscreen", true] });
}
export function answer(r: Registry, id: number, yes: boolean): void {
  const w = r.windows.get(id);
  if (!w) return;
  const [now, head] = [r.desktop.now, aside(r.desktop)];
  const s = r.desktop.shell;
  s.theater.asking.toggle(now, false, ASK_OUT, "Out");
  if (!yes) return fill(r, id);
  s.show(now, null);
  if (s.theater.amount(now) === 0) {
    s.theater.sit(now, s.theater.seat[0].seat, head);
    s.theater.seat[1] = { ...s.theater.seat[0] };
  }
  if (!s.theater.active()) s.theater.desk = s.dock.target();
  s.theater.begin(now, id);
  s.send({ screen: { pid: w.pid } });
  r.desktop.cues.push(["theater-enter", 1, w.transform]);
  r.command({ Respond: [id, "Fullscreen", true] });
  r.command({ Focus: id });
  r.requestSize(id, ...OUTPUT);
}
/** The screen and mini window `id` trade places. */
export function swap(r: Registry, id: number): void {
  const now = r.desktop.now;
  const t = r.desktop.shell.theater;
  const [i, before] = [t.mini.findIndex((m) => m.id === id), t.screen];
  if (i < 0 || before === null || !t.active()) return;
  const [on, off] = [r.windows.get(id), r.windows.get(before)];
  if (!on || !off) return;
  const from = [on, off].map((w): [number, Matrix, number] => [
    w.id,
    w.transform,
    w.geometry[0] * M * w.scale,
  ]);
  // It leaves from where it is, also when that is the taskbar.
  r.minimize(id, false);
  const l = r.desktop.layout;
  const came = t.mini[i]!;
  t.mini[i] = {
    id: before,
    normal: l.logicalSize(before) ?? off.geometry,
    pulled: true,
    down: Tween.at(1),
    away: Tween.at(),
  };
  t.screen = id;
  const along = Tween.at();
  along.set(now, 1, PULL, "InOut");
  t.trade = { from, along };
  // Opened in theater, it has had no place on the desktop.
  if (!came.pulled) l.setSize(id, came.normal);
  r.desktop.shell.send({ screen: { pid: on.pid } });
  r.command({ Respond: [before, "Fullscreen", false] });
  r.requestSize(before, ...MINI_SIZE);
  r.command({ Respond: [id, "Fullscreen", true] });
  r.requestSize(id, ...OUTPUT);
  r.command({ Focus: id });
  r.arrange();
}
/** A window that opened in theater: it stands above the taskbar, laid out
 *  small. `size` is the size it opened at. */
export function opened(r: Registry, id: number, size: Pair): void {
  const mini = { id, normal: size, pulled: false, down: Tween.at(1), away: Tween.at() };
  r.desktop.shell.theater.mini.push(mini);
  r.requestSize(id, ...MINI_SIZE);
}
/** Minimize windows that stand beside the screen: each goes into its icon on the
 *  taskbar, and is minimized on the desktop too. Whether any did. */
export function putAway(r: Registry, ids: number[]): boolean {
  const { theater: t } = r.desktop.shell;
  const going = t.mini.filter((m) => ids.includes(m.id));
  going.sort((a, b) => ids.indexOf(a.id) - ids.indexOf(b.id));
  for (const m of going) {
    m.away.set(r.desktop.now, 1, MINIMIZE, "InOut");
    r.minimize(m.id, true);
  }
  if (going.length && r.focused() === null) r.command({ Focus: t.screen });
  return going.length > 0;
}
/** Bring an app's windows open on the desktop down into theater beside the
 *  screen, and those back that were minimized there. The first of them has the
 *  focus, or the screen if that is all the app has. */
export function pull(r: Registry, ids: number[]): void {
  const now = r.desktop.now;
  const t = r.desktop.shell.theater;
  const coming = ids.filter((id) => t.screen !== id && !t.isMini(id));
  const first = ids.find((id) => t.screen !== id) ?? t.screen;
  if (first === null) return;
  for (const id of ids) {
    const m = t.mini.find((m) => m.id === id);
    if (!m) continue;
    m.away.set(now, 0, MINIMIZE, "InOut");
    r.minimize(id, false);
  }
  for (const id of coming) {
    const normal = r.desktop.layout.logicalSize(id);
    if (!normal) continue;
    r.minimize(id, false);
    const down = Tween.at();
    down.set(now, 1, PULL, "InOut");
    t.mini.push({ id, normal, pulled: true, down, away: Tween.at() });
    r.requestSize(id, ...MINI_SIZE);
  }
  r.command({ Focus: first });
  r.arrange();
}
export function exit(r: Registry): void {
  const now = r.desktop.now;
  const s = r.desktop.shell;
  const id = s.theater.screen;
  if (id === null || !s.theater.active()) return;
  const at = r.windows.get(id)?.transform ?? hang(r.desktop, 1).pose;
  s.show(now, null);
  s.theater.menu = false;
  s.dock.set(now, s.theater.desk, EXIT, "InOut");
  s.theater.transition.toggle(now, false, EXIT, "InOut");
  s.send({ screen: { pid: null } });
  s.theater.cinema.active = false;
  r.desktop.cues.push(["theater-exit", 1, at]);
  // Mini windows get their own size back, and those pulled down from the
  // desktop fly back to their spots as the room comes back.
  for (const m of s.theater.mini) {
    if (m.pulled) m.down.set(now, 0, EXIT, "InOut");
    r.requestSize(m.id, ...m.normal);
  }
  // The layout still holds the size the window had before it went fullscreen.
  const size = r.desktop.layout.logicalSize(id);
  if (size) {
    r.command({ Respond: [id, "Fullscreen", false] });
    r.requestSize(id, ...size);
  }
}
export function unmapped(r: Registry, id: number): void {
  const now = r.desktop.now;
  const t = r.desktop.shell.theater;
  t.mini = t.mini.filter((m) => m.id !== id);
  if (t.prompt === id) t.asking.toggle(now, false, ASK_OUT, "Out");
  if (t.screen === id) exit(r);
}
/** Finish transitions that have run out, and walk on. */
export function update(r: Registry, since: number): void {
  const d = r.desktop;
  const t = d.shell.theater;
  const loud = t.louder();
  if (loud !== null) d.shell.send({ volume: loud });
  if (t.asking.target() === 0 && t.asking.value(d.now) === 0) t.prompt = null;
  if (t.trade && t.trade.along.value(d.now) >= 1) t.trade = null;
  t.stroll(d.now, since, d.shell.head, () => d.layout.stands());
  t.wake(d.now, !d.shell.lobby.taken(t.seat[0].seat), aside(d));
  const to = d.shell.head && Facing.toward(d.shell.head);
  if (to && t.lands(d.now)) turn(d, to);
  if (t.screen !== null && !t.active() && t.amount(d.now) === 0) {
    t.screen = null;
    // Windows opened in theater take their place on the desktop, and those
    // pulled down from it are back in theirs.
    for (const m of t.mini.splice(0)) {
      if (!m.pulled && r.windows.has(m.id)) d.layout.setSize(m.id, m.normal);
    }
  }
}
/** How the screen hangs. */
interface Hang {
  pose: Matrix;
  width: number;
  /** How much it belongs to a room, and how dark that is. */
  immersion: number;
  blink: number;
  /** How much of the film is, on its way to another screen. */
  gone: number;
}
/** For a picture this many times as wide as it is tall. */
function hang(d: Desktop, aspect: number): Hang {
  const [now, t, l] = [d.now, d.shell.theater, d.layout];
  // The screen belongs to the room. Moving the desktop moves only the shelf
  // and controls. Ambient mode retains the layout's screen.
  const immersion = t.immersion.value(now);
  const [part, gone] = t.film(now);
  const { screen } = planOf(t.room).parts[part]!;
  const [halfWidth, halfHeight] = screen.half;
  const room = t.world(now, l.stands());
  const [hall, blink] = room
    ? [room.frame, 1 - (1 - room.blink * room.amount) * (1 - gone)]
    : [l.frame(), 0];
  const ambient = l.room(stance(0, RISE, DEPTH, 0));
  // Fit the picture inside the proscenium, including 4:3 films.
  const fit = 2 * Math.min(halfWidth, halfHeight * aspect);
  return {
    pose: Pose(ambient).blend(Pose(Pose(hall).then(screenPose(screen))).squared(), immersion),
    width: t.width(now) + (fit * Pose(hall).scale() - t.width(now)) * immersion,
    immersion,
    blink,
    gone: gone * immersion,
  };
}
/** Lay theater over the stage's arrangement: the screen flies out, the rest
 *  sinks away, and windows opened in theater line up above the taskbar. */
export function apply(r: Registry): void {
  const d = r.desktop;
  const now = d.now;
  const s = d.shell;
  const l = d.layout;
  const t = s.theater;
  t.glowing = null;
  if (t.screen === null) return;
  const a = t.amount(now);
  const shelfAlpha = clamp(s.bar.show.value(now), 0, 1) * (1 - s.dim);
  for (const [id, w] of r.windows) {
    const natural = Math.max(w.geometry[0], 1) * M;
    const mini = t.mini.findIndex((m) => m.id === id);
    if (t.screen === id) {
      const hung = hang(d, w.geometry[0] / Math.max(w.geometry[1], 1));
      const { immersion } = hung;
      w.transform = Pose(w.transform).blend(hung.pose, a);
      const size = l.logicalSize(id);
      const before = size ? size[0] * M : natural;
      const width = before + (hung.width - before) * a;
      w.scale = width / natural;
      w.curve = (t.bend.value(now) * a * (1 - immersion) * ARC) / 360;
      w.opacity *= 1 - hung.blink;
      if (a * immersion > 0.5) w.order = "Room";
      const amount = GLOW * a * t.spill.value(now) * (1 - hung.gone);
      if (amount > 0) {
        // The environment and its halo stand on the ground.
        const v = Pose(Pose(w.transform).within(l.ground())).origin();
        const distance = Math.hypot(v[0], v[2]);
        const height = (width * w.geometry[1]) / Math.max(w.geometry[0], 1);
        t.glowing = {
          center: [
            0.5 + Math.atan2(v[0], -v[2]) / TAU,
            0.5 - Math.atan2(v[1], distance) / PI,
          ],
          extent: [
            (Math.atan2(width / 2, distance) / TAU) * GLOW_REACH,
            (Math.atan2(height / 2, distance) / PI) * GLOW_REACH,
          ],
          amount,
        };
      }
    } else if (mini >= 0) {
      const m = t.mini[mini]!;
      // The others close up when one is minimized.
      const all = (m: Mini[]) => m.reduce((sum, m) => sum + takes(m, now), 0);
      const offset = all(t.mini.slice(0, mini)) + (takes(m, now) - all(t.mini)) / 2;
      const depth = taskbar.DEPTH + MINI_BEHIND;
      const height = (w.geometry[1] * M * MINI_WIDTH) / natural;
      const shelf = s.stand(
        d,
        (offset * MINI_PITCH) / depth,
        MINI_BOTTOM + height / 2,
        depth,
        MINI_TILT,
      );
      // From where the stage put it on the desktop, a pulled window flies
      // down, growing to its size above the taskbar. One opened here is
      // placed by nothing else.
      const k = m.down.value(now);
      w.transform = m.pulled ? Pose(w.transform).blend(shelf, k) : shelf;
      // The stage's own scale is the window's arrival and leaving.
      w.scale *= 1 + (MINI_WIDTH / natural - 1) * k;
      w.opacity *= 1 - (1 - shelfAlpha) * k;
      const away = m.away.value(now);
      if (away > 0) {
        // Into its icon whole, where the desktop has only its pill go.
        const [to, wide] = taskbar.iconOf(d, id) ?? [shelf, 0];
        w.transform = Pose(w.transform).blend(to, away);
        w.scale = (MINI_WIDTH + (wide - MINI_WIDTH) * away) / natural;
        w.opacity = shelfAlpha * (1 - ease("Out", (away - 0.7) / 0.3));
      }
      w.order = "Raised";
    } else {
      w.transform = Pose(w.transform).translateLocal(0, -SINK[0] * a, -SINK[1] * a);
      w.opacity *= 1 - Math.min(a * 2, 1);
    }
    const traded = t.trade?.from.find((v) => v[0] === id);
    if (t.trade && traded) {
      const [, from, width] = traded;
      const k = t.trade.along.value(now);
      const mix = (from: number, to: number) => from + (to - from) * k;
      w.transform = Pose(from).blend(w.transform, k);
      w.scale = mix(width, natural * w.scale) / natural;
      w.curve *= k;
      w.opacity = mix(1, w.opacity);
      // Over the chairs, until it is where it goes.
      if (k < 1) w.order = "Raised";
    }
  }
}
/** What whoever fell into the water reads, on a dark strip that ends far to
 *  their sides. */
function word(t: Theater, now: number): Spec | null {
  const [seated, blink] = t.seated(now);
  const k = t.fallen(now, ...WORD);
  if (!seated.word || k <= 0) return null;
  const [w, h] = STRIP;
  const c = new Canvas(w, h);
  // Its edges fade over a pixel or two, as nothing else smooths them.
  c.fill([4, 4, w - 8, h - 8], 0, [0, 0, 0, 0.55]);
  c.shout([0, 0, w, h], "WASTED", 240, { Color: BLOOD });
  const spec = c.finish("wasted", seated.word, k * (1 - blink) * t.amount(now));
  // It settles as it comes.
  spec.scale = 1.12 - 0.12 * k;
  spec.order = "Word";
  spec.solid = false;
  return spec;
}
/** The word for a fall, the fullscreen prompt and the pills of windows opened in
 *  theater. */
export function extras(r: Registry, out: Spec[]): void {
  const d = r.desktop;
  const t = d.shell.theater;
  const wasted = word(t, d.now);
  if (wasted) out.push(wasted);
  const asking = t.prompt === null ? undefined : r.windows.get(t.prompt);
  if (asking) {
    const { id } = asking;
    const [app] = chrome.label(asking);
    const c = new Canvas(310, 126);
    c.fill([0, 0, 310, 126], 20, GLASS);
    c.icon([16, 18, 28, 28], app, 1);
    const title = `${app} wants to go fullscreen`;
    c.line([54, 12, 245, 22], title, 14, "Bright");
    const note = "Theater mode takes over the view and the sound.";
    c.line([54, 33, 245, 18], note, 11.5, "Dim");
    c.button([16, 72, 135, 38], { Text: "Keep as window" }, { Answer: [id, false] });
    c.primary([159, 72, 135, 38], { Text: "Theater mode" }, { Answer: [id, true] });
    const a = t.asking.value(d.now);
    const pose = Pose(asking.transform).translateLocal(0, -0.03 * (1 - a), 0.035);
    const prompt = c.finish("fullscreen", pose, a);
    if (t.asking.target() === 0) prompt.regions = [];
    out.push(prompt);
  }
  for (const m of t.mini) {
    const { id } = m;
    const w = r.windows.get(id);
    if (!w || w.opacity <= 0) continue;
    // The same pill as on the desktop.
    const [wide, high] = [MINI_PILL, (chrome.PILL[1] / chrome.PILL[0]) * MINI_PILL];
    const c = new Canvas(wide, high);
    c.pill([0, 0, wide, high], chrome.label(w));
    for (const [control, r] of chrome.pillButtons(wide)) {
      const does: Btn =
        control === "Minimize" ? { Minimize: id } : control === "Theater" ? { Swap: id } : { Close: id };
      c.hit(r, r[3] / 2, does);
    }
    const below = (w.geometry[1] * M * w.scale) / 2 + MINI_DROP;
    const pose = Pose(w.transform).translateLocal(0, -below, 0.005);
    // It comes once its window is there, and goes before that does.
    const there = (t.trade ? t.trade.along.value(d.now) ** 4 : 1) * takes(m, d.now) ** 4;
    const pill = c.finish(`mini.${id}`, pose, w.opacity * there);
    pill.owner = id;
    if (w.minimized) pill.regions = [];
    out.push(pill);
  }
  chairs(r, out);
}
/** The chairs that hands point at can be sat in, once they have stood up or the
 *  taskbar is out: while they watch, nothing comes up over the picture, and a
 *  panel has the pointer to itself. What stands in front of the room is what is
 *  meant, though a chair may be nearer. */
function chairs(r: Registry, out: Spec[]): void {
  const d = r.desktop;
  const { theater: t, lobby: m } = d.shell;
  const place = lobby.place(d);
  if (!place || d.shell.holds() || !(t.stood() || !t.watching())) return;
  const [world, frame] = place;
  const viewer = Pose(d.shell.head ?? lobby.own(d)).origin();
  const plan = planOf(world);
  const { seats } = plan;
  // Whoever sits points out over their own chair.
  const own = t.stood() ? null : t.seat[0].seat;
  let found: number | null = null;
  for (const ray of t.points) {
    if (!ray) continue;
    const within = Pose(ray).within(frame);
    const first = met(seats, own, within);
    if (!first) continue;
    const [i, distance] = first;
    const { screen } = plan.parts[t.parts[0]]!;
    const past = Pose(within).rayPlane(screenPose(screen));
    const film = past !== null && past[1].every((v, i) => Math.abs(v) < screen.half[i]! * (1 + 2 * AROUND));
    const beside = t.mini.flatMap(({ id }) => (r.reachable(id) ? (r.windows.get(id) ?? []) : []));
    const other = touch(out, ray) || beside.some((w) => hit(placement(w), ray));
    // Not one in the next room.
    const [ax, , az] = Pose(within).origin();
    const hidden = between(plan, [ax, az], middle(seats[i]!)[0]);
    if (other || film || hidden || found === i || distance > FARTHEST || m.taken(i)) continue;
    found = i;
    // It stands over the cushion.
    const seat = seats[i]!;
    const [[x, z], [wide]] = middle(seat);
    const at: Point = [x, seat.eye[1] - seat.rest.cushion + OVER, z];
    out.push(pill(frame, viewer, at, wide, SIT, "Seat", "Sit", `chair.${i}`, { Seat: i }));
  }
  if (t.stood()) piles(r, frame, viewer, out);
}
/** The same over what lies there to be taken along, or to be put back to. */
function piles(r: Registry, frame: Matrix, viewer: Point, out: Spec[]): void {
  const { theater: t } = r.desktop.shell;
  const { ground } = planOf(t.room);
  for (const [i, item] of itemsOf(t.room).entries()) {
    const foot = ([x, z, r]: Point) => floorAt(ground, [x + r + 0.1, z]);
    let over: Point | null = null;
    for (const ray of t.points) {
      if (!ray || over) continue;
      const within = Pose(ray).within(frame);
      let [near, nearest]: [Point | null, number] = [null, FARTHEST];
      for (const pile of item.piles) {
        const [[x, z, r], floor] = [pile, foot(pile)];
        const far = through([[x - r, x + r], [floor, floor + item.high], [z - r, z + r]], within);
        if (far !== null && far < nearest) [near, nearest] = [pile, far];
      }
      const beside = t.mini.flatMap(({ id }) => (r.reachable(id) ? (r.windows.get(id) ?? []) : []));
      if (near && !beside.some((w) => hit(placement(w), ray)) && !touch(out, ray)) over = near;
    }
    if (!over) continue;
    const on = t.item() === i;
    const at: Point = [over[0], foot(over) + item.high * 0.6, over[1]];
    const [glyph, says] = on ? (["Close", item.leave] as const) : (["Plus", item.take] as const);
    out.push(pill(frame, viewer, at, 2 * over[2], TAKE, glyph, says, `item.${i}`, { Item: i }));
  }
}
/** A pill over something in the room that is so wide, toward whoever looks. */
function pill(
  frame: Matrix,
  viewer: Point,
  over: Point,
  wide: number,
  [w, h]: Pair,
  glyph: Glyph,
  says: string,
  key: string,
  b: Btn,
): Spec {
  const at = Pose(frame).apply(over);
  const to = viewer.map((v, i) => v - at[i]!) as Point;
  const away = Math.sqrt(dot(to, to));
  const near = Math.min((wide * Pose(frame).scale()) / 2, away / 2) / away;
  const spot = at.map((v, i) => v + to[i]! * near) as Point;
  const pose = Pose(aimed(spot, 0, 0)).facing(viewer, Pose(frame).axis(1));
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], h / 2, GLASS);
  c.glyph(glyph, [14, 0, 20, h], 20, "Bright");
  c.line([42, 0, w - 50, h], says, 15, "Bright");
  // Only this is pressed, and not all of what it is over.
  c.hit([0, 0, w, h], h / 2, b);
  const pill = c.finish(key, pose, 1);
  pill.scale = tags.sizeAt(away);
  pill.solid = false;
  pill.order = "Raised";
  return pill;
}
/** The middle of a chair and its size, in x and z. */
function middle({ shape }: Seat): [Pair, Pair] {
  const end = (i: number, pick: (...v: number[]) => number) => pick(...shape.map((p) => p[i]!));
  const [low, high] = [Math.min, Math.max].map((pick) => [end(0, pick), end(1, pick)]) as [Pair, Pair];
  return [
    [(low[0] + high[0]) / 2, (low[1] + high[1]) / 2],
    [high[0] - low[0], high[1] - low[1]],
  ];
}
/** How far a place in x and z is from a chair's edges. */
function away(seat: Seat, from: Pair): number {
  const [at, size] = middle(seat);
  const out = at.map((v, i) => Math.max(Math.abs(from[i]! - v) - size[i]! / 2, 0));
  return Math.hypot(...out);
}
/** The first chair that a ray in the room meets below its shoulders, from
 *  outside of it, and how far along it is. It goes through the one it is
 *  pointed from. */
function met(seats: Seat[], own: number | null, ray: Matrix): [number, number] | null {
  let first: [number, number] | null = null;
  for (const [n, seat] of seats.entries()) {
    if (n === own) continue;
    const [at, size] = middle(seat);
    const reach = (i: 0 | 1): Pair => [at[i] - size[i] / 2, at[i] + size[i] / 2];
    const far = through([reach(0), [seat.eye[1] - seat.rest.feet, seat.eye[1] - 0.25], reach(1)], ray);
    if (far !== null && (!first || far < first[1])) first = [n, far];
  }
  return first;
}
/** How far along a ray a box between these is, if it is met from outside. */
function through(sides: [Pair, Pair, Pair], ray: Matrix): number | null {
  const [from, back] = [Pose(ray).origin(), Pose(ray).axis(2)];
  let [enter, leave] = [0, Infinity];
  for (const [i, side] of sides.entries()) {
    const to = side.map((v) => (v - from[i]!) / -back[i]!);
    enter = Math.max(enter, Math.min(...to));
    leave = Math.min(leave, Math.max(...to));
  }
  return enter > 0 && enter < leave ? enter : null;
}
/** Where the lobby's card begins, where our own does, and all of it. */
const LOBBY = PICKER + GAP;
const OWN = LOBBY + lobby.CARD + GAP;
/** A function, as the card's own module may load after this one. */
const whole = (): Pair => [OWN + dressing.CARD[0], HEIGHT];
/** The panel's place and size, and where on it our own card begins. */
export function own(d: Desktop): { pose: Matrix; size: Pair; left: number } {
  return { pose: d.shell.above(d, "Theater", HEIGHT, TILT), size: whole(), left: OWN };
}
export function draw(r: Registry, a: number): Spec {
  const d = r.desktop;
  const s = d.shell;
  const [t, m] = [s.theater, s.lobby];
  const room = t.immersion.target() > 0;
  const { pose, size, left } = own(d);
  const c = new Canvas(...size);
  c.fill([0, 0, PICKER, HEIGHT], 22, GLASS);
  if (m.guest()) {
    if (room) ticket(c, t, m);
    else c.line([14, 11, 170, 16], "Screen", 11.5, "Dim");
    volume(c, t, [INSET, BOTTOM, INNER, 32]);
    corner(c, s);
  } else if (t.side === "Scenes") {
    picker(c, t, room);
    corner(c, s);
  }
  else if (room) ticket(c, t, m);
  else screen(c, t, d.now);
  lobby.draw(c, m, LOBBY);
  dressing.card(c, s.dressing, left);
  return c.finish("theater", pose, a);
}
/** The camera, in the corner of the picker. */
function corner(c: Canvas, s: Shell): void {
  camera.button(c, s.camera, [PICKER - INSET - 34, 5, 34, 27]);
}
/** What the picker has given way to, and the way back to it. */
function heading(c: Canvas, title: string): void {
  const back: Rect = [8, 6, 26, 26];
  c.glyph("Left", back, 21, "Bright");
  c.hit(back, 9, { Side: "Scenes" });
  c.line([40, 6, INNER - 28, 26], title, 13, "Bright");
}
/** Without a room: the screen's size and curve. */
function screen(c: Canvas, t: Theater, now: number): void {
  const [left, wide] = [INSET, INNER];
  heading(c, "Screen");
  const size = `${tenths(sum(WIDTH, single(t.size * single(STEP))))} m`;
  control.step(c, [left, 40], wide, "Size", size, (n) => ({ Size: n }));
  const [curve, on] = [t.curve ? "Curved" : "Flat", clamp(t.bend.value(now), 0, 1)];
  control.tile(c, [left, 130], wide, "Curve", curve, on, "Curve");
}
/** The `i`th of so many side by side, together as wide as the picker has room
 *  for. */
function row(i: number, count: number, y: number, h: number): Rect {
  const wide = (INNER - (count - 1) * 8) / count;
  return [INSET + i * (wide + 8), y, wide, h];
}
/** Theater environments, as Rooms and Ambient tabs, the way to the seats, and
 *  the light. `there` if we are in a room. */
function picker(c: Canvas, t: Theater, there: boolean): void {
  const name = ([x, y, w, h]: Rect): Rect => [x - 4, y + h, w + 8, 20];
  for (const [i, [tab, label]] of (
    [
      ["Rooms", "Rooms"],
      ["Ambient", "Ambient"],
    ] as [Tab, string][]
  ).entries()) {
    const r: Rect = [10 + i * 70, 5, 66, 27];
    if (t.tab === tab) c.fill(r, 10, HI);
    c.text(r, label, 13);
    c.hit(r, 10, { Tab: tab });
  }
  if (t.tab === "Ambient") {
    for (const [i, e] of ENVIRONMENTS.entries()) {
      const card = row(i % 3, 3, 38 + Math.floor(i / 3) * 68, 46);
      c.preview(card, e);
      if (!there && t.environment === e) c.ring(card);
      c.text(name(card), nameOf(e), 11);
      c.hit(card, BUTTON_RADIUS, { Scene: { Ambient: e } });
    }
  } else {
    for (const [i, room] of WORLDS.entries()) {
      const card = row(i % 2, 2, 38 + Math.floor(i / 2) * 74, 52);
      const [x, y, w] = card;
      c.roomPreview(card, room);
      c.fill([x + w - 30, y + 6, 24, 15], 5, GLASS);
      c.text([x + w - 30, y + 6, 24, 15], "3D", 9.5);
      if (there && t.room === room) c.ring(card);
      c.text(name(card), nameOf(room), 11);
      c.hit(card, BUTTON_RADIUS, { Scene: { Room: room } });
    }
    if (there && hasDaylight(t.room)) daylight(c, t);
  }
  const label = there ? "Change Seat" : "Change Screen";
  const way = row(0, 1, 190, 34);
  c.fill(way, BUTTON_RADIUS, HI);
  c.label(way, label, 12.5, "Bright");
  c.hit(way, BUTTON_RADIUS, { Side: "Seats" });
  let x = INSET;
  for (const [label, wide, on, b] of [
    ["Lights", 52, t.lights, "Lights"],
    ["Glow", 46, t.glow, "Glow"],
  ] as [string, number, boolean, Btn][]) {
    const r: Rect = [x, BOTTOM, wide, 32];
    c.fill(r, BUTTON_RADIUS, on ? WHITE : HI);
    c.label(r, label, 12, on ? "Dark" : "Bright");
    c.hit(r, BUTTON_RADIUS, b);
    x += wide + 6;
  }
  volume(c, t, [x, BOTTOM, INSET + INNER - x, 32]);
}
/** How loud what is on the screen is here. */
function volume(c: Canvas, t: Theater, r: Rect): void {
  const [x, y, w, h] = r;
  c.fill(r, BUTTON_RADIUS, HI);
  c.text([x + 28, y, w - 56, h], t.volume ? `${t.volume * LOUDEST}%` : "Off", 12);
  for (const [left, glyph, by] of [
    [x, "Quieter", -1],
    [x + w - 30, "Louder", 1],
  ] as [number, Glyph, number][]) {
    const r: Rect = [left, y, 30, h];
    c.glyph(glyph, r, 17, "Bright");
    c.hit(r, BUTTON_RADIUS, { Volume: by });
  }
}
/** The time of day, in a room that has windows. */
function daylight(c: Canvas, t: Theater): void {
  for (const [i, time] of (["Day", "Sunset", "Night"] as TimeOfDay[]).entries()) {
    const r = row(i, 3, HEIGHT - 82, 30);
    const selected = t.daylight.target() === phase(time);
    c.fill(r, 10, selected ? WHITE : HI);
    c.label(r, time, 11.5, selected ? "Dark" : "Bright");
    c.hit(r, 10, { TimeOfDay: time });
  }
}
/** In a room: its own plan, on which a seat is taken by pressing it. Seats that
 *  others in the lobby have are not there to be taken. Whoever walks is a
 *  dot. */
function ticket(c: Canvas, t: Theater, m: lobby.State): void {
  const area: Rect = [27, 40, 194, HEIGHT - (m.guest() ? 98 : 54)];
  const plan = planOf(t.room);
  if (m.guest()) c.line([14, 11, 170, 16], `${nameOf(t.room)} · Pick a seat`, 11.5, "Dim");
  else heading(c, "Change Seat");
  const charts = plan.parts.flatMap((p) => p.chart ?? []);
  const corners = [...plan.outline, ...charts.flatMap((v) => v.outline.map((p) => drawn(plan, p)))];
  const axis = (i: number) => corners.map((p) => p[i]!);
  const low: Pair = [Math.min(...axis(0)), Math.min(...axis(1))];
  const high: Pair = [Math.max(...axis(0)), Math.max(...axis(1))];
  const scale = Math.min(area[2] / (high[0] - low[0]), area[3] / (high[1] - low[1]));
  const spot = (at: Pair): Pair => {
    const [x, z] = drawn(plan, at);
    return [
      area[0] + area[2] / 2 + (x - (low[0] + high[0]) / 2) * scale,
      area[1] + (z - low[1]) * scale,
    ];
  };
  const on = (line: Pair[]) => line.map(spot);
  for (const outline of [plan.outline, ...charts.map((v) => v.outline)]) {
    const walls = on(outline);
    c.shape(walls, [1, 1, 1, 0.04]);
    const path: Seg[] = walls.map((to) => ({ Line: to }));
    path.push("Close");
    c.stroke(path, 1.5, [1, 1, 1, 0.3]);
  }
  const line = (ends: Pair[]): Seg[] => on(ends).map((to) => ({ Line: to }));
  for (const wall of plan.inside) c.stroke(line(wall), 1.5, [1, 1, 1, 0.3]);
  for (const [i, { stage, across, label }] of plan.parts.entries()) {
    c.shape(on(stage), HI);
    // The film is on one of them.
    c.stroke(line(across), 2.5, [1, 0.85, 0.6, i === t.parts[0] ? 0.9 : 0.3]);
    if (label) {
      const [x, y] = spot(label[1]);
      c.label([x - 50, y - 8, 100, 16], label[0], 11.5, "Bright");
    }
  }
  let row: string | null = null;
  for (const [i, seat] of plan.seats.entries()) {
    const shape = on(seat.shape);
    const of = (i: number, pick: (...v: number[]) => number) => pick(...shape.map((p) => p[i]!));
    const [x, y] = [of(0, Math.min), of(1, Math.min)];
    const size: Pair = [of(0, Math.max) - x, of(1, Math.max) - y];
    if (row !== seat.row && !plan.parts[seat.part]!.label) {
      const at: Rect = [area[0] - 16, y, 12, size[1]];
      c.label(at, seat.row, 9.5, "Dim");
    }
    row = seat.row;
    const taken = m.taken(i);
    // Theirs, though they have got up.
    const own = t.seat[0].seat === i && !t.seat[0].left && (t.stood() ? LEFT : WHITE);
    const color: Color = own || (taken ? TAKEN : [1, 1, 1, 0.24]);
    c.shape(shape, color);
    if (taken) continue;
    // A stool is small.
    const [w, h] = size.map((v) => Math.max(v, PRESSED)) as Pair;
    c.hit([x + (size[0] - w) / 2, y + (size[1] - h) / 2, w, h], 3, { Seat: i });
  }
  const { walk } = t.seat[0];
  if (walk) {
    // Whoever is farther off than the plan goes is at its edge.
    const at = spot([walk.at[0], walk.at[2]]);
    const x = clamp(at[0], area[0], area[0] + area[2]);
    const y = clamp(at[1], area[1], area[1] + area[3]);
    c.fill([x - 6, y - 6, 12, 12], 6, [1, 1, 1, 0.3]);
    c.fill([x - 3.5, y - 3.5, 7, 7], 3.5, WHITE);
  }
}
