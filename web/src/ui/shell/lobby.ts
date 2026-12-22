//! src/ui/shell/lobby.rs, of which a browser has the guest's side: the way
//! into a lobby, and once they are in one who is there.
import { type Matrix, type Pair, Pose } from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import type { Desktop } from "../mod.ts";
import { BUTTON_RADIUS, type Canvas, GLASS, HI, type Ink, type Rect, WHITE } from "./canvas.ts";
import type { World } from "../environment.ts";
import { plan, seatFrame } from "../environment.ts";
import type { Person } from "../../contract.ts";
import type { Avatar, Fetch, Look } from "../../avatar/mod.ts";
import type * as dressing from "./dressing.ts";
import * as tags from "./tags.ts";

/** The card. */
export const CARD = 340;
export const HEIGHT = 312;
const EDGE = 14;
const INNER = CARD - 2 * EDGE;
/** The card's last buttons, and how far up they begin. */
const LAST = 40;
const FOOT = HEIGHT - EDGE - LAST;
/** People stand below each other, and in two columns if they are more than
 *  there are rows. That is room for all that a lobby holds. */
const ROWS = 6;
const ROW = 33;
const PICTURE = 25;
/** Without a room, everyone stands this far beside the next, with a floor this
 *  far below their eyes. */
const BESIDE = 0.9;
const FLOOR = 1.45;

export type Act = { Type: "Code" } | "Leave" | "Mic";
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
  /** In someone else's lobby, whose host decides about the room. */
  guest(): boolean {
    return this.own !== null;
  }
  update(d: Desktop, since: number): void {
    const { now, shell } = d;
    const before = this.people;
    this.people = this.members.flatMap(({ id, name, muted, seat, look }) => {
      const body = id === this.own ? undefined : this.bodies.get(id);
      if (!body) return [];
      const person = before.find((p) => p.id === id) ?? new tags.Person(id, body);
      person.call(name, muted);
      if (shell.sees && this.fetch) person.wear(look, this.fetch);
      const stance = shell.theater.stance(seat, body.head, body.stands) ?? { Standing: { floor: FLOOR } };
      person.update(now, since, body, stance, this.levels.get(id) ?? null);
      return [person];
    });
    for (const { id, text } of this.said.splice(0)) this.people.find((p) => p.id === id)?.say(now, text);
    this.portray(shell.dressing);
  }
  /** Everyone has a picture of how they look now, or as they looked until there
   *  is one. Tworpians all look the same, and have the placeholder. */
  private portray({ closet, album }: dressing.State): void {
    const all = this.people.map((p): [number, [Avatar, string[]] | null] => [p.id, p.dressing.on()]);
    if (this.own !== null) all.push([this.own, [closet.avatar, closet.worn()]]);
    for (const id of this.portraits.keys())
      if (!this.members.some((p) => p.id === id)) this.portraits.delete(id);
    for (const [id, on] of all) {
      if (!on) continue;
      const [avatar, worn] = on;
      if (!Object.keys(avatar.parts).length) {
        this.portraits.delete(id);
        continue;
      }
      const shot = { Portrait: worn };
      album.want(avatar, shot);
      const picture = album.of(avatar, shot);
      if (picture) this.portraits.set(id, picture);
    }
  }
  /** Whether someone else sits there. */
  taken(seat: number): boolean {
    return this.members.some((p) => p.id !== (this.own ?? 0) && p.seat === seat);
  }
}
/** The card, `x` from the left. */
export function draw(c: Canvas, s: State, x: number): void {
  c.fill([x, 0, CARD, HEIGHT], 22, GLASS);
  const left = x + EDGE;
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
/** Someone's picture and name, a ring round it while they speak, and a mark if
 *  their microphone is off. */
function row(c: Canvas, s: State, member: Member, host: boolean, [x, y, w, h]: Rect): void {
  const picture: Pair = [x + 3, y + (h - PICTURE) / 2];
  tags.face(c, picture, PICTURE, s.portraits.get(member.id));
  if (s.levels.has(member.id)) tags.ring(c, picture, PICTURE);
  const from = PICTURE + 14;
  let end = w - 2;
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
/** Where a seat's eyes are, or where someone stands without a room. */
function stand(room: [World, Matrix] | null, d: Desktop, seat: number, beside: number): Matrix {
  if (room && seat < plan(room[0]).seats.length) return Pose(room[1]).then(seatFrame(room[0], seat));
  return Pose(d.layout.frame()).translateLocal(beside * BESIDE, 0, 0);
}
/** The room and its place, while there is one. */
function place(d: Desktop): [World, Matrix] | null {
  const room = d.shell.theater.world(d.now, d.layout.stands());
  return room && room.amount > 0.5 ? [room.world, room.frame] : null;
}
/** Where our own seat has us. */
export function own(d: Desktop): Matrix {
  return stand(place(d), d, d.shell.theater.seat[0].seat, 0);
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
    return eyes ? [[p, Pose(at).then(eyes)]] : [];
  });
}
/** All of them, where they are. */
export function people(d: Desktop): Person[] {
  return others(d).flatMap(([p, pose]) => {
    const worn = p.dressing.seen;
    return p.body.head && worn.length ? [{ worn, pose }] : [];
  });
}
