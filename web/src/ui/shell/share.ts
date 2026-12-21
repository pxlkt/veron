//! src/ui/shell/share.rs: showing windows to other apps, such as to a call in
//! Discord.
import type { Placement } from "../../contract.ts";
import * as chrome from "../chrome.ts";
import { type Matrix, type Pair, Pose, clamp } from "../geom.ts";
import type { Desktop, Spec } from "../mod.ts";
import type { Registry, Window } from "../registry.ts";
import { Canvas, GLASS, HI, type Rect, UNIT, place } from "./canvas.ts";
import type { Shell } from "./mod.ts";
import * as taskbar from "./taskbar.ts";

/** The picture of a window, and the card round it. */
const PICTURE: Pair = [208, 130];
const EDGE = 6;
const LABEL = 30;
const CARD: Pair = [PICTURE[0] + 2 * EDGE, PICTURE[1] + EDGE + LABEL];
const RADIUS = 14;
const GAP = 8;
const HEADER = 50;
const PAD = 14;
/** More windows than fit in this many columns and rows make for smaller
 *  cards. */
const COLUMNS = 4;
const ROWS = 3;
/** The size of the panel that only asks. */
const QUESTION: Pair = [420, 122];
const TILT = 10;
/** The pictures stand this far in front of the panel, in meters. */
const FRONT = 0.004;

/** What an app can be shown: everything, as the user sees it, or a window. */
export type What = "view" | { window: number };
const there = (what: What, r: Registry): boolean =>
  what === "view" || r.windows.has(what.window);
/** The app whose icon it has, if any, and what to call it. */
export function label(what: What, r: Registry): [string | null, string] {
  const window = what === "view" ? undefined : r.windows.get(what.window);
  return window ? nameOf(window) : [null, "Entire view"];
}
/** A window's app, and what to call it. */
function nameOf(w: Window): [string, string] {
  const [app, title] = chrome.label(w);
  return [app, title || app];
}
/** An app wants to be shown something. */
export interface Ask {
  id: number;
  pid: number;
  /** What it was shown before and may be again without asking. */
  what: What | null;
  /** What it asks for: a screen, a window, or either. */
  view: boolean;
  windows: boolean;
}
interface Share {
  id: number;
  what: What;
  /** The app that is shown it. */
  to: string;
  /** The app has it. */
  live: boolean;
}
export class State {
  /** Those still to be answered. The panel is for the first. */
  asks: Ask[] = [];
  /** The panel is for this one. */
  offered: number | null = null;
  /** What the panel shows, on its way out too: who wants something, and what
   *  they may have. */
  panel = { to: "", view: false, windows: false };
  shares: Share[] = [];
  ask(ask: Ask): void {
    this.over(ask.id);
    this.asks.push(ask);
  }
  /** The app wants nothing more. */
  over(id: number): void {
    this.asks = this.asks.filter((a) => a.id !== id);
    this.shares = this.shares.filter((s) => s.id !== id);
  }
  /** What apps are shown right now. */
  shown(): Share[] {
    return this.shares.filter((s) => s.live);
  }
}
/** What to call the process that asks: the app of its window, or itself. */
function asker(r: Registry, pid: number): string {
  const window = [...r.windows.values()].find((w) => w.pid === pid);
  return (window && chrome.label(window)[0].trim()) || "an app";
}
/** Ask the user, take back what is left unanswered, and end what shows a
 *  window that is gone. */
export function update(r: Registry): void {
  const now = r.desktop.now;
  const s = r.desktop.shell;
  // What an app was shown before it is shown again.
  const again = s.share.asks.find((a) => a.what && there(a.what, r));
  if (again) begin(r, again.id, again.what!);
  const gone = s.share.shares.filter((s) => !there(s.what, r));
  const first = s.share.asks[0];
  const offer = first && {
    to: asker(r, first.pid),
    view: first.view,
    windows: first.windows || !first.view,
  };
  for (const { id } of gone) stop(s, id);
  if (s.share.offered !== null && s.share.offered === first?.id && s.open !== "Share") {
    // Put away without picking.
    const { id } = s.share.asks.shift()!;
    s.share.offered = null;
    s.send({ unshared: id });
  } else if (s.share.offered !== (first?.id ?? null)) {
    s.share.offered = first?.id ?? null;
    if (offer) {
      s.share.panel = offer;
      // The panel stands above the taskbar, in theater too.
      s.theater.menu ||= s.theater.active();
      s.show(now, "Share");
      const at = s.anchor(r.desktop, taskbar.TOP, taskbar.DEPTH, TILT);
      r.desktop.cues.push(["open", 1, at]);
    } else if (s.open === "Share") s.show(now, null);
  }
}
function begin(r: Registry, id: number, what: What): void {
  const share = r.desktop.shell.share;
  const i = share.asks.findIndex((a) => a.id === id);
  if (i < 0) return;
  const { pid } = share.asks.splice(i, 1)[0]!;
  share.shares.push({ id, what, to: asker(r, pid), live: false });
}
/** The user has picked this. */
export function pick(r: Registry, what: What): void {
  const { offered } = r.desktop.shell.share;
  if (offered !== null && there(what, r)) begin(r, offered, what);
}
/** The app is shown it no longer. */
export function stop(s: Shell, id: number): void {
  s.share.over(id);
  s.send({ unshared: id });
}
/** The app has it. */
export function ready(r: Registry, id: number): void {
  const s = r.desktop.shell;
  const share = s.share.shares.find((s) => s.id === id);
  if (!share) return;
  share.live = true;
  s.send({ shared: { id, what: share.what } });
}
/** The windows to pick from: theater's screen, then those in sight, then
 *  those that are minimized. */
function offered(r: Registry): number[] {
  const { screen } = r.desktop.shell.theater;
  const rank = (w: Window) => (screen === w.id ? 0 : w.minimized ? 2 : 1);
  return [...r.windows.values()]
    .sort((a, b) => rank(a) - rank(b) || a.id - b.id)
    .map((w) => w.id);
}
/** How the cards stand on the panel. */
class Grid {
  private columns: number;
  /** How large everything on a card is. */
  scale: number;
  /** The panel's size, and where the cards begin. */
  size: Pair;
  private left: number;
  constructor(count: number) {
    count = Math.max(count, 1);
    let columns = Math.min(count, COLUMNS);
    // As many more to a row as it takes, all smaller.
    while (
      columns >= COLUMNS &&
      Math.ceil(count / columns) > Math.floor((ROWS * columns) / COLUMNS)
    )
      columns += 1;
    const rows = Math.ceil(count / columns);
    const across = (n: number, card: number) => n * (card + GAP) - GAP;
    this.columns = columns;
    this.scale = Math.min(across(COLUMNS, CARD[0]) / across(columns, CARD[0]), 1);
    const width = across(columns, CARD[0]) * this.scale;
    // A single window still leaves room for the title.
    const room = Math.max(width, across(2, CARD[0]));
    this.size = [room + 2 * PAD, HEADER + across(rows, CARD[1]) * this.scale + PAD];
    this.left = PAD + (room - width) / 2;
  }
  card(i: number): Rect {
    const at = (n: number, card: number) => n * (card + GAP) * this.scale;
    return [
      this.left + at(i % this.columns, CARD[0]),
      HEADER + at(Math.floor(i / this.columns), CARD[1]),
      CARD[0] * this.scale,
      CARD[1] * this.scale,
    ];
  }
  pose(d: Desktop): Matrix {
    return d.shell.above(d, "Share", this.size[1], TILT);
  }
}
/** Whether the app may have the whole view. There is nothing to pick. */
function drawQuestion(d: Desktop, a: number): Spec {
  const [w, h] = QUESTION;
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], 22, GLASS);
  c.glyph("View", [PAD + 4, 14, 36, 36], 30, "Bright");
  const text = `Share your entire view with ${d.shell.share.panel.to}?`;
  c.line([PAD + 52, 14, w - 2 * PAD - 56, 36], text, 15, "Bright");
  const [y, wide] = [h - PAD - 38, (w - 2 * PAD - GAP) / 2];
  c.button([PAD, y, wide, 38], { Text: "Cancel" }, "Decline");
  c.primary([PAD + wide + GAP, y, wide, 38], { Text: "Share" }, { Pick: "view" });
  return c.finish("share", d.shell.above(d, "Share", h, TILT), a);
}
export function draw(r: Registry, a: number): Spec {
  const d = r.desktop;
  const offer = d.shell.share.panel;
  if (!offer.windows) return drawQuestion(d, a);
  const all = offered(r);
  const grid = new Grid(all.length);
  const [w, h] = grid.size;
  const c = new Canvas(w, h);
  c.fill([0, 0, w, h], 22, GLASS);
  const title = `Share a window with ${offer.to}`;
  c.glyph("Screen", [PAD + 2, 9, 32, 32], 24, "Bright");
  const view = offer.view ? 104 : 0;
  c.line([PAD + 42, 8, w - 172 - view, 34], title, 15, "Bright");
  c.button([w - PAD - 76, 9, 76, 32], { Text: "Cancel" }, "Decline");
  if (offer.view)
    c.button([w - PAD - 76 - view, 9, view - GAP, 32], { Text: "Entire view" }, { Pick: "view" });
  if (!all.length) c.text(grid.card(0), "No windows are open", 13);
  for (const [i, id] of all.entries()) {
    const k = grid.scale;
    const [x, y, w, h] = grid.card(i);
    c.fill([x, y, w, h], RADIUS * k, HI);
    c.hit([x, y, w, h], RADIUS * k, { Pick: { window: id } });
    const [app, title] = nameOf(r.windows.get(id)!);
    // Until there is a picture.
    const [px, py, pw, ph] = picture([x, y, w, h], k);
    const line = y + h - (LABEL + 1) * k;
    const icon = 44 * k;
    c.icon([px + (pw - icon) / 2, py + (ph - icon) / 2, icon, icon], app, 1);
    c.icon([x + 9 * k, line + 6 * k, 18 * k, 18 * k], app, 1);
    const text: Rect = [x + 33 * k, line, w - 42 * k, 30 * k];
    c.line(text, title, 12 * Math.max(k, 0.8), "Bright");
  }
  return c.finish("share", grid.pose(d), a);
}
/** Where on a card the window's picture goes. */
function picture([x, y]: Rect, scale: number): Rect {
  const edge = EDGE * scale;
  return [x + edge, y + edge, PICTURE[0] * scale, PICTURE[1] * scale];
}
/** The windows' live pictures on their cards. */
export function previews(r: Registry): [number, Placement, number][] {
  const d = r.desktop;
  const a = d.shell.progress(d.now, "Share");
  if (a <= 0 || !d.shell.share.panel.windows) return [];
  const all = offered(r);
  const grid = new Grid(all.length);
  const pose = grid.pose(d);
  return all.map((id, i) => {
    const [x, y, width, height] = picture(grid.card(i), grid.scale);
    const [gw, gh] = r.windows.get(id)!.geometry.map((v) => Math.max(v, 1)) as Pair;
    const fit = Math.min(width / gw, height / gh);
    const middle: Pair = [x + width / 2, y + height / 2];
    const at = Pose(place(pose, grid.size, middle)).translateLocal(0, 0, FRONT);
    const size: Pair = [gw * fit * UNIT, gh * fit * UNIT];
    return [id, { pose: at, size, curve: 0 }, clamp(a, 0, 1)];
  });
}
