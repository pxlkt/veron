//! src/ui/shell/taskbar.rs: a bar that leans back, a little below everything.
//! Its panels are attached to it.
import { Tween } from "../anim.ts";
import { type Matrix, type Pair } from "../geom.ts";
import type { Desktop, Spec } from "../mod.ts";
import type { Registry } from "../registry.ts";
import { Canvas, GLASS, HI, type Rect, UNIT, place } from "./canvas.ts";
import { type Panel, type Shell, clockTime, localDate, stance } from "./mod.ts";
import type { Entry } from "./pins.ts";

export const KEY = "taskbar";
export const DEPTH = 1;
const TILT = 34;
/** Center of the bar relative to the center point. */
const Y = -0.83;
export const HEIGHT = 64;
/** Top edge, for panels that stand above it. */
export const TOP = Y + (HEIGHT * UNIT) / 2;
/** It slides down this far while hidden in theater. */
const SLIDE = 0.075;
const SLOT: Rect = [0, 6, 52, 52];
/** The launcher's square and the bar both round their corners this much. */
const RADIUS = 22;
/** Lit slots, the clock and their hover share this corner. */
const SLOT_RADIUS = 16;
/** App icons start here, one every `PITCH`, and the tools follow them. */
const ICONS = 82;
export const PITCH = 56;
const ICON = 38;
/** Without any, this is said there instead. */
const HINT = "Open apps or drag them here to pin them";
const HINT_WIDE = 262;
const TOOLS_GAP = 50;
const TOOLS = 296;
export class State {
  show = Tween.at();
  /** Room made for the theater button while in theater. */
  theater = Tween.at();
}
/** What a click on an app's icon does. */
export type Press = { Show: number[] } | { Minimize: number[] };
/** `Press::of` in Rust. */
export function pressOf(
  { windows }: Entry,
  focused: number | null,
  minimized: (id: number) => boolean,
): Press {
  if (focused !== null && windows.includes(focused) && !minimized(focused))
    return { Minimize: windows };
  // The window to focus: the one with focus, else one coming back, else the
  // first.
  const first =
    windows.find((id) => id === focused) ?? windows.find(minimized) ?? windows[0]!;
  return { Show: [first, ...windows.filter((id) => id !== first)] };
}
/** Where the icon of the app that this window is of stands, and how wide it
 *  is. */
export function iconOf(d: Desktop, id: number): [Matrix, number] | null {
  const { pins } = d.shell;
  const entry = pins.entries.find((e) => e.windows.includes(id));
  const slot = entry && pins.slots.find((s) => s.key === entry.key);
  if (!slot) return null;
  const center: Pair = [ICONS + slot.x.value(d.now) + SLOT[2] / 2, HEIGHT / 2];
  return [place(pose(d), size(d.shell, d.now, pins.span.value(d.now)), center), ICON * UNIT];
}
/** Where it stands in the world's frame until it is moved. */
export const home = (): Matrix => stance(0, Y, DEPTH, TILT);
export function pose(d: Desktop): Matrix {
  const a = d.shell.bar.show.value(d.now);
  return d.shell.anchor(d, Y - SLIDE * (1 - a), DEPTH, TILT);
}
function slotRect(x: number): Rect {
  return [x, SLOT[1], SLOT[2], SLOT[3]];
}
/** How wide the strip is with this many icons. It has room for what is said on
 *  an empty one. */
export const strip = (count: number): number => (count === 0 ? HINT_WIDE : count * PITCH);
/** The bar's size around an icon strip of `span` pixels. */
function size(s: Shell, now: number, span: number): Pair {
  const theater = PITCH * s.bar.theater.value(now);
  return [ICONS + span + TOOLS_GAP + theater + TOOLS, HEIGHT];
}
export function draw(r: Registry): Spec {
  const d = r.desktop;
  const s = d.shell;
  const pins = s.pins;
  const extra = PITCH * s.bar.theater.value(d.now);
  const span = pins.span.value(d.now);
  const [w] = size(s, d.now, span);
  const c = new Canvas(w, HEIGHT);
  const launcher: Rect = [0, 0, HEIGHT, HEIGHT];
  // Whatever is not a button is a handle, the gap between the launcher and
  // the bar too. A handle is never lit.
  c.hit([0, 0, w, HEIGHT], 0, "Grip");
  c.fill(launcher, RADIUS, GLASS);
  c.hit(launcher, RADIUS, { Open: "Launcher" });
  c.glyph("Apps", launcher, 38, "Bright");
  c.fill([74, 0, w - 74, HEIGHT], RADIUS, GLASS);
  for (const slot of pins.slots) {
    const [x, a] = [ICONS + slot.x.value(d.now), slot.show.value(d.now)];
    // Icons arrive and leave by growing and shrinking in place.
    const icon = ICON * (0.5 + 0.5 * a);
    const inset = (SLOT[2] - icon) / 2;
    c.icon([x + inset, SLOT[1] + inset, icon, icon], slot.icon, a);
    const i = pins.entries.findIndex((e) => e.key === slot.key);
    if (i >= 0 && slot.show.target() > 0) {
      c.hit(slotRect(x), SLOT_RADIUS, { Entry: i });
      if (pins.entries[i]!.windows.length) c.fill([x + 19, 56, 14, 3], 1.5, [1, 1, 1, a]);
    }
  }
  const bare = pins.bare.value(d.now);
  if (bare > 0) c.line([ICONS + 6, 0, HINT_WIDE, HEIGHT], HINT, 13, { Alpha: bare * 0.58 });
  let x = ICONS + span + TOOLS_GAP;
  // The button appears once there is room for it.
  if (extra > SLOT[2]) {
    tool(c, s, x, "Theater");
    c.glyph("Theater", slotRect(x), 28, "Bright");
  }
  x += extra;
  x += 40;
  tool(c, s, x, "Keyboard");
  c.glyph("Keyboard", slotRect(x), 30, "Bright");
  x += 60;
  tool(c, s, x, "Notifications");
  c.glyph("Bell", slotRect(x), 29, "Bright");
  const clock: Rect = [w - 134, 6, 104, 52];
  if (s.open === "Control") c.fill(clock, SLOT_RADIUS, HI);
  c.text([w - 128, 11, 98, 23], clockTime(), 19);
  c.line([w - 110, 36, 80, 16], localDate(), 12, "Dim");
  c.hit(clock, SLOT_RADIUS, { Open: "Control" });
  c.glyph("Drag", [w - 30, 0, 26, HEIGHT], 24, { Alpha: 0.4 });
  return c.finish(KEY, pose(d), s.bar.show.value(d.now));
}
/** A panel button, lit while its panel is open. */
function tool(c: Canvas, s: Shell, x: number, p: Panel): void {
  if (s.open === p) c.fill(slotRect(x), SLOT_RADIUS, HI);
  c.hit(slotRect(x), SLOT_RADIUS, { Open: p });
}
