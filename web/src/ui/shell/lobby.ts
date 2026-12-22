//! src/ui/shell/lobby.rs, of which a browser has the guest's side: a button
//! beside theater's panel, and once they are in a lobby its card.
import { PANEL, Tween } from "../anim.ts";
import { type Matrix, type Pair, Pose, clamp } from "../geom.ts";
import type { Desktop } from "../mod.ts";
import { type Canvas, GLASS } from "./canvas.ts";
import type { World } from "../environment.ts";
import { plan, seatFrame } from "../environment.ts";

/** The card, the button in its place while it is closed, and how tall both
 *  are. */
export const CARD = 340;
export const BUTTON = 52;
export const HEIGHT = 312;
const EDGE = 14;
const INNER = CARD - 2 * EDGE;
/** Rows of people there is room for, in two columns. */
const ROWS = 9;
const ROW = 20;
/** Without a room, everyone stands this far beside the next. */
const BESIDE = 0.9;

export type Act = "Card" | "Leave";
/** Someone in a lobby. The first is its host. */
export interface Member {
  id: number;
  name: string;
  /** By its place in the room's plan. */
  seat: number;
}
export class State {
  /** Which of the players we are, while in a lobby. */
  own: number | null = null;
  players: Member[] = [];
  /** How much of the card is out. */
  out = Tween.at();
  /** In someone else's lobby, whose host decides about the room. */
  guest(): boolean {
    return this.own !== null;
  }
  update(now: number): void {
    this.out.toggle(now, this.guest(), PANEL, "Out");
  }
  /** Whether someone else sits there. */
  taken(seat: number): boolean {
    return this.players.some((p) => p.id !== (this.own ?? 0) && p.seat === seat);
  }
}
/** The button at `x`, or what has come out of the card. Says how wide it
 *  is. */
export function width(s: State, now: number): number {
  const out = clamp(s.out.value(now), 0, 1);
  return out > FULL ? CARD : BUTTON + (CARD - BUTTON) * out;
}
/** The last few pixels take it as long as all before them. */
const FULL = 0.98;
export function draw(c: Canvas, s: State, x: number, now: number): void {
  const out = clamp(s.out.value(now), 0, 1);
  c.fill([x, 0, width(s, now), HEIGHT], 22, GLASS);
  if (out > FULL) card(c, s, x);
  else if (out < 0.5) {
    c.glyph("Group", [x, 0, BUTTON, HEIGHT], 27, { Alpha: 0.94 * (1 - 2 * out) });
    c.hit([x, 0, width(s, now), HEIGHT], 22, { Lobby: "Card" });
  }
}
function card(c: Canvas, s: State, x: number): void {
  const left = x + EDGE;
  c.line([left + 2, 12, 200, 26], "Multiplayer", 16, "Bright");
  if (!s.guest()) return;
  players(c, s.players, [left, 50]);
  c.button([left, HEIGHT - EDGE - 40, INNER, 40], { Text: "Leave" }, { Lobby: "Leave" });
}
/** Everyone, the host first, one column after the other. */
function players(c: Canvas, all: Member[], [left, top]: Pair): void {
  c.line([left + 2, top, 200, 16], `${all.length} watching`, 12, "Dim");
  // The last place says how many more there are, if there are.
  const shown = all.length > 2 * ROWS ? 2 * ROWS - 1 : all.length;
  const half = INNER / 2;
  const at = (i: number): Pair => [
    left + 2 + Math.floor(i / ROWS) * half,
    top + 19 + (i % ROWS) * ROW,
  ];
  for (const [i, { name }] of all.slice(0, shown).entries()) {
    const wide = i === 0 ? half - 48 : half - 10;
    const [x, y] = at(i);
    c.line([x, y, wide, ROW], name, 13.5, "Bright");
    if (i === 0) c.line([x + half - 42, y, 34, ROW], "Host", 11.5, "Dim");
  }
  if (all.length > shown)
    c.line([...at(shown), half - 10, ROW], `${all.length - shown} more`, 13.5, "Dim");
}
/** Where a seat's eyes are, or where someone stands without a room. */
export function stand(room: [World, Matrix] | null, d: Desktop, seat: number, beside: number): Matrix {
  if (room && seat < plan(room[0]).seats.length) return Pose(room[1]).then(seatFrame(room[0], seat));
  return Pose(d.layout.frame()).translateLocal(beside * BESIDE, 0, 0);
}
/** The room and its place, while there is one. */
export function place(d: Desktop): [World, Matrix] | null {
  const room = d.shell.theater.world(d.now, d.layout.stands());
  return room && room.amount > 0.5 ? [room.world, room.frame] : null;
}
