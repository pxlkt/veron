//! src/ui/shell/lobby.rs, of which a browser has the guest's side: the way
//! into a lobby, and once they are in one who is there. Everyone else has a
//! page, with how loud they are to us.
import { type Build, type Curls, gesture, waistOf } from "../../avatar/figure.ts";
import { type Matrix, type Pair, type Point, Pose, clamp } from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import type { Desktop, Spec } from "../mod.ts";
import { BUTTON_RADIUS, Canvas, GLASS, HI, type Ink, type Rect, WHITE } from "./canvas.ts";
import type { World } from "../environment.ts";
import { itemsOf, plan, seatFrame } from "../environment.ts";
import { worn as wornAt } from "../walk.ts";
import type { Person, Prop } from "../../contract.ts";
import type { Avatar, Fetch, Look } from "../../avatar/mod.ts";
import type { Swimmer } from "./splash.ts";
import type * as dressing from "./dressing.ts";
import * as camera from "./camera.ts";
import * as tags from "./tags.ts";

/** The card. */
export const CARD = 340;
export const HEIGHT = 312;
const EDGE = 14;
const INNER = CARD - 2 * EDGE;
/** The card's last buttons, and how far up they begin. */
const LAST = 40;
const FOOT = HEIGHT - EDGE - LAST;
/** The question before leaving theater. */
const ASK: Pair = [330, 126];
const TILT = 10;
/** People stand below each other, and in two columns if they are more than
 *  there are rows. That is room for all that a lobby holds. */
const ROWS = 6;
const ROW = 33;
const PICTURE = 25;
/** On their own page: how large someone's picture is, and how tall what is
 *  beside it. */
const PORTRAIT = 88;
const BESIDE_IT = 40;
/** Voices are set in steps of a tenth, up to twice as loud. */
const PLAIN = 10;
const LOUDEST = 20;
/** Without a room, everyone stands this far beside the next, with a floor this
 *  far below their eyes. */
const BESIDE = 0.9;
export const FLOOR = 1.45;

export type Act =
  | { Type: "Code" }
  | "Leave"
  | "Mic"
  /** Go to the page of whoever has this id, and back to all of them. */
  | { Who: number }
  | "Everyone"
  /** Have them louder or quieter here, or not at all. */
  | { Volume: number }
  | "Quiet"
  /** Leave theater, which leaves the lobby, or do not. */
  | "Exit"
  | "Stay";
/** How someone is heard here. */
interface Volume {
  steps: number;
  quiet: boolean;
}
/** Someone in a lobby. The first is its host. */
export interface Member {
  id: number;
  name: string;
  /** By its place in the room's plan. */
  seat: number;
  /** Their microphone is off. */
  muted: boolean;
  /** Their avatar and what they have on. */
  look: Look;
  /** What of the room they have on, by its place among its items. */
  item?: number | null;
}
/** What someone has said since they last paused. */
export interface Caption {
  id: number;
  text: string;
}
export class State {
  /** Which of the members we are, while in a lobby. */
  own: number | null = null;
  members: Member[] = [];
  /** Our microphone is off, or there is none. */
  muted = false;
  silent = false;
  /** Where everyone else is, who speaks and how loud, and what has been said
   *  and not yet shown. */
  bodies = new Map<number, tags.Body>();
  levels = new Map<number, number>();
  said: Caption[] = [];
  /** Gets the files of everyone's avatars. */
  fetch: Fetch | null = null;
  /** Everyone else, as they are seen. */
  people: tags.Person[] = [];
  /** Pictures of everyone, by who they are. */
  portraits = new Map<number, string>();
  /** Who was here in the last frame, or nobody outside of a lobby. */
  private here: number[] = [];
  /** Whose page is open. */
  who: number | null = null;
  private heard = new Map<number, Volume>();
  volume(id: number): Volume {
    return this.heard.get(id) ?? { steps: PLAIN, quiet: false };
  }
  /** The same, as what their voice is multiplied by. */
  gain(id: number): number {
    const { steps, quiet } = this.volume(id);
    return quiet ? 0 : steps / PLAIN;
  }
  /** What a press does here alone. */
  click(act: Act): void {
    if (typeof act === "object" && "Who" in act) this.who = act.Who;
    else if (act === "Everyone") this.who = null;
    else if (this.who !== null) {
      const { steps, quiet } = this.volume(this.who);
      if (act === "Quiet") this.heard.set(this.who, { steps, quiet: !quiet });
      else if (typeof act === "object" && "Volume" in act)
        this.heard.set(this.who, { steps: clamp(steps + act.Volume, 0, LOUDEST), quiet: false });
    }
  }
  /** In someone else's lobby, whose host decides about the room. */
  guest(): boolean {
    return this.own !== null;
  }
  /** Tell of whoever has come since the last frame. Those who were here
   *  before us have not come. */
  private greet(d: Desktop): void {
    const { own, members } = this;
    const inside = members.some((p) => p.id === own);
    const was = this.here;
    this.here = inside ? members.map((p) => p.id) : [];
    if (!inside || !was.includes(own!)) return;
    const silent = d.shell.open !== null;
    for (const { id, name } of members) {
      if (was.includes(id)) continue;
      const note = `${members.length} in the lobby`;
      d.shell.notifications.push({ message: `${name} joined`, note, glyph: "Group" }, d.now, silent);
    }
  }
  update(d: Desktop, since: number): void {
    const { now, shell } = d;
    this.greet(d);
    if (!this.guest()) {
      this.heard.clear();
      shell.dressing.closet.giveBack();
    }
    if (!this.members.some((p) => p.id === this.who)) this.who = null;
    const before = this.people;
    this.people = this.members.flatMap(({ id, name, muted, seat, look }) => {
      const body = id === this.own ? undefined : this.bodies.get(id);
      if (!body) return [];
      const person = before.find((p) => p.id === id) ?? new tags.Person(id, body);
      person.call(name, muted);
      if (shell.sees && this.fetch) person.wear(look, this.fetch);
      const stance = shell.theater.stance(seat, body) ?? { Standing: { floor: FLOOR, air: 0 } };
      const ring = shell.theater.ring(this.members.find((p) => p.id === id)?.item ?? null);
      person.update(now, since, body, stance, ring, this.levels.get(id) ?? null);
      return [person];
    });
    for (const { id, text } of this.said.splice(0)) this.people.find((p) => p.id === id)?.say(now, text);
    this.portray(shell.dressing);
  }
  /** Everyone has a picture of how they look now, or as they looked until there
   *  is one. */
  private portray({ closet, album }: dressing.State): void {
    const all = this.people.map((p): [number, [Avatar, string[]] | null] => [p.id, p.dressing.on()]);
    if (this.own !== null) all.push([this.own, [closet.avatar, closet.worn()]]);
    for (const id of this.portraits.keys())
      if (!this.members.some((p) => p.id === id)) this.portraits.delete(id);
    for (const [id, on] of all) {
      if (!on) continue;
      const [avatar, worn] = on;
      const shot = { Portrait: worn };
      album.want(avatar, shot);
      const picture = album.of(avatar, shot);
      if (picture) this.portraits.set(id, picture);
    }
  }
  /** Whether someone else sits there, or is about to be back. */
  taken(seat: number): boolean {
    const has = (p: Member) => p.seat === seat && !this.bodies.get(p.id)?.left;
    return this.members.some((p) => p.id !== (this.own ?? 0) && has(p));
  }
}
/** Whether to leave theater, when others are there. */
export function ask(d: Desktop, a: number): Spec {
  const [w, h] = ASK;
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], 22, GLASS);
  c.line([18, 14, w - 36, 24], "Leave the lobby?", 16, "Bright");
  c.line([18, 38, w - 36, 18], "Exiting theater takes you out of it.", 12.5, "Dim");
  const half = (w - 2 * EDGE - 8) / 2;
  const y = h - EDGE - LAST;
  c.button([EDGE, y, half, LAST], { Text: "Stay" }, { Lobby: "Stay" });
  c.primary([EDGE + half + 8, y, half, LAST], { Text: "Exit theater" }, { Lobby: "Exit" });
  return c.finish("leave", d.shell.above(d, "Leave", h, TILT), a);
}
/** The card, `x` from the left. */
export function draw(c: Canvas, s: State, x: number): void {
  c.fill([x, 0, CARD, HEIGHT], 22, GLASS);
  const left = x + EDGE;
  const who = s.members.find((p) => p.id === s.who);
  if (who) return person(c, s, who, left);
  c.line([left + 2, 12, 200, 26], s.guest() ? "People here" : "Watch together", 16, "Bright");
  if (!s.guest()) {
    c.button([left, 250, INNER, 48], { Text: "Join" }, { Lobby: { Type: "Code" } });
    return;
  }
  members(c, s, left);
  const half = (INNER - 8) / 2;
  mic(c, s, [left, FOOT, half, LAST]);
  c.button([left + half + 8, FOOT, half, LAST], { Text: "Leave" }, { Lobby: "Leave" });
}
/** Our own microphone, white while it is on. */
function mic(c: Canvas, s: State, r: Rect): void {
  const [color, ink, glyph, label]: [typeof HI, Ink, Glyph, string] = s.muted
    ? [HI, "Bright", "MicOff", s.silent ? "No mic" : "Muted"]
    : [WHITE, "Dark", "Mic", "Mic on"];
  c.fill(r, BUTTON_RADIUS, color);
  const [x, y, w, h] = r;
  const from = x + (w - 78) / 2;
  c.glyph(glyph, [from, y, 20, h], 20, ink);
  c.line([from + 27, y, 60, h], label, 13, ink);
  c.hit(r, BUTTON_RADIUS, { Lobby: "Mic" });
}
/** Everyone, the host first, and how many they are. */
function members(c: Canvas, s: State, left: number): void {
  const all = s.members;
  c.tail([left + INNER - 42, 12, 40, 26], `${all.length}`, 14, "Dim");
  const columns = all.length > ROWS ? 2 : 1;
  const each = INNER / columns;
  for (const [i, member] of all.slice(0, ROWS * columns).entries()) {
    const x = left + Math.floor(i / ROWS) * each;
    const y = 48 + (i % ROWS) * ROW;
    row(c, s, member, i === 0 && columns === 1, [x, y, each, ROW]);
  }
}
/** Someone's own page: how loud they are here. */
function person(c: Canvas, s: State, who: Member, left: number): void {
  const back: Rect = [left - 4, 10, 30, 30];
  c.glyph("Left", back, 24, "Bright");
  c.hit(back, 10, { Lobby: "Everyone" });
  c.line([left + 32, 10, INNER - 32, 30], who.name, 16, "Bright");
  const top = 52;
  tags.face(c, [left, top], PORTRAIT, s.portraits.get(who.id));
  if (s.levels.has(who.id)) tags.ring(c, [left, top], PORTRAIT);
  const { steps, quiet } = s.volume(who.id);
  const x = left + PORTRAIT + 14;
  const wide = left + INNER - x;
  const end = x + wide;
  c.fill([x, top, wide, BESIDE_IT], BUTTON_RADIUS, HI);
  c.line([x + 14, top, 70, BESIDE_IT], "Volume", 13.5, "Bright");
  const value = `${(steps * 100) / PLAIN} %`;
  c.label([end - 82, top, 56, BESIDE_IT], value, 12.5, quiet ? "Dim" : "Bright");
  for (const [at, glyph, by] of [
    [end - 108, "Left", -1],
    [end - 26, "Right", 1],
  ] as [number, Glyph, number][]) {
    const r: Rect = [at, top, 26, BESIDE_IT];
    c.glyph(glyph, r, 20, "Bright");
    c.hit(r, BUTTON_RADIUS, { Lobby: { Volume: by } });
  }
  const y = top + PORTRAIT - BESIDE_IT;
  const r: Rect = [x, y, wide, BESIDE_IT];
  c.fill(r, BUTTON_RADIUS, HI);
  c.line([x + 14, y, 100, BESIDE_IT], "Mute", 13.5, "Bright");
  c.switch(end - 44, y + 11, quiet ? 1 : 0);
  c.hit(r, BUTTON_RADIUS, { Lobby: "Quiet" });
}
/** Someone's picture and name, a ring round it while they speak, and a mark if
 *  their microphone is off or they are not heard here. All but we have a
 *  page. */
function row(c: Canvas, s: State, member: Member, host: boolean, [x, y, w, h]: Rect): void {
  const picture: Pair = [x + 3, y + (h - PICTURE) / 2];
  tags.face(c, picture, PICTURE, s.portraits.get(member.id));
  if (s.levels.has(member.id)) tags.ring(c, picture, PICTURE);
  if (member.id !== (s.own ?? 0)) c.hit([x, y, w, h], 10, { Lobby: { Who: member.id } });
  const from = PICTURE + 14;
  let end = w - 2;
  if (s.gain(member.id) === 0) {
    end -= 20;
    c.glyph("Silent", [x + end, y, 18, h], 17, "Dim");
  }
  if (member.muted) {
    end -= 20;
    c.glyph("MicOff", [x + end, y, 18, h], 17, "Dim");
  }
  if (host) {
    end -= 36;
    c.line([x + end, y, 34, h], "Host", 12, "Dim");
  }
  c.line([x + from, y, end - from - 4, h], member.name, 14, "Bright");
}
/** Where a seat's eyes are, or where someone stands without a room. All of it is
 *  as large as it is for whoever has our avatar's eyes. */
function stand(room: [World, Matrix] | null, d: Desktop, seat: number, beside: number): Matrix {
  if (room && seat < plan(room[0]).seats.length) return Pose(room[1]).then(seatFrame(room[0], seat));
  const { small } = d.shell.theater.build;
  const there: Matrix = [[1, 0, 0, beside * BESIDE], [0, 1, 0, FLOOR * (1 - small)], [0, 0, 1, 0]];
  return Pose(d.layout.ground()).then(Pose(there).times(1 / small));
}
/** The room and its place, while there is one. */
export function place(d: Desktop): [World, Matrix] | null {
  const room = d.shell.theater.world(d.now, d.layout.stands());
  return room && room.amount > 0.5 ? [room.world, room.frame] : null;
}
/** Where our own seat has us. */
export function own(d: Desktop): Matrix {
  return stand(place(d), d, d.shell.theater.seat[0].seat, 0);
}
/** Where our head is, from our seat. */
export function eyes(d: Desktop): Matrix | null {
  const { head } = d.shell;
  return head && Pose(Pose(head).within(own(d))).squared();
}
/** How we are, from our seat, as someone would be who is as tall as people are:
 *  so it fits an avatar of any size. */
export function body(d: Desktop): tags.Body {
  const { theater, hands, curls, bare } = d.shell;
  const from = own(d);
  const head = eyes(d);
  const at = head ? Pose(head).origin() : ([0, 0, 0] as Point);
  const to = theater.human(at);
  const { small } = theater.build;
  const holds = theater.menu && !bare;
  const human = (m: Matrix | null) =>
    m && (m.map(([a, b, c, v], i) => [a, b, c, to[i]! + (v - at[i]!) / small]) as Matrix);
  const within = (m: Matrix | null) => m && Pose(Pose(m).within(from)).squared();
  return {
    head: human(head),
    hands: [human(within(hands[0])), human(within(hands[1]))],
    // The controllers are in their hands as they are, or nobody sees them.
    curls: curls.map((c) => (holds || bare ? c : gesture(c))) as Curls,
    stands: theater.stood(),
    left: theater.seat[0].left,
    jumps: theater.jumps(),
    holds,
    camera: within(camera.shown(d)),
  };
}
/** Everyone else and where they sit, while in theater. */
export function others(d: Desktop): [tags.Person, Matrix][] {
  const { own, members, people } = d.shell.lobby;
  if (!people.length || d.shell.theater.amount(d.now) < 0.5) return [];
  const room = place(d);
  const me = members.findIndex((p) => p.id === own);
  return people.flatMap((person): [tags.Person, Matrix][] => {
    const i = members.findIndex((p) => p.id === person.id);
    return i < 0 ? [] : [[person, stand(room, d, members[i]!.seat, i - Math.max(me, 0))]];
  });
}
/** Where their heads are. */
export function heads(d: Desktop): [tags.Person, Matrix][] {
  return others(d).flatMap(([p, at]): [tags.Person, Matrix][] => {
    const eyes = p.eyes();
    return eyes ? [[p, Pose(Pose(at).then(eyes)).squared()]] : [];
  });
}
/** Where their cameras are. */
export function cameras(d: Desktop): [tags.Person, Matrix][] {
  return others(d).flatMap(([p, at]): [tags.Person, Matrix][] =>
    p.body.camera ? [[p, Pose(Pose(at).then(p.body.camera)).squared()]] : [],
  );
}
/** Everyone else who stands, in the frame of the room. */
export function swimmers(d: Desktop, frame: Matrix): Swimmer[] {
  const { theater: t, lobby } = d.shell;
  return others(d).flatMap(([p, at]) => {
    const [head, eyes] = [p.body.head, p.eyes()];
    if (!p.body.stands || !head || !eyes) return [];
    const within = (m: Matrix) => Pose(Pose(Pose(at).then(m)).within(frame)).origin();
    const [from, to] = [within(head), within(eyes)];
    const build = p.dressing.figure()?.build() ?? { small: 1, sits: null };
    const { small } = build;
    const item = lobby.members.find((m) => m.id === p.id)?.item ?? null;
    // Their hands are as far from their eyes as they are large.
    const hand = (m: Matrix) => within(m).map((v, i) => to[i]! + (v - from[i]!) * small) as Point;
    const ring = t.ring(item) ? waistOf(build) * small : null;
    return [{ id: 1 + p.id, eyes: to, small, ring, hands: p.body.hands.map((h) => h && hand(h)) }];
  });
}
/** What of the room everyone has on, where it is. The first is our own, if we have
 *  any. */
export function worn(d: Desktop): Prop[] {
  const { theater: t, lobby, head } = d.shell;
  const at = place(d);
  if (!at) return [];
  const [world, frame] = at;
  const { ground } = plan(world);
  const lies = (item: number | null | undefined, eyes: Matrix, build: Build): Prop[] => {
    if (item == null || item >= itemsOf(world).length) return [];
    const there = Pose(Pose(eyes).within(frame)).origin();
    const ring = Pose(wornAt(ground, there, waistOf(build) * build.small, t.tide(d.now))).sized(build.small);
    return [{ world, item, pose: Pose(frame).then(ring) }];
  };
  const own = head ? lies(t.item(), head, t.build) : [];
  const theirs = others(d).flatMap(([p, at]) => {
    const eyes = p.eyes();
    const build = p.dressing.figure()?.build() ?? { small: 1, sits: null };
    return eyes ? lies(lobby.members.find((m) => m.id === p.id)?.item, Pose(at).then(eyes), build) : [];
  });
  return [...own, ...theirs];
}
/** All of them, where they are. */
export function people(d: Desktop): Person[] {
  return others(d).flatMap(([p, pose]) => {
    const worn = p.dressing.seen;
    return p.body.head && worn.length ? [{ worn, pose }] : [];
  });
}
