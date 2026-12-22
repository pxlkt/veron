//! src/chrome.rs, as far as theater goes by it.
import { draw as drawGlyph } from "./glyph.ts";
import { gallery } from "./icons.ts";
import * as pango from "./pango.ts";
import { type Matrix, type Pair, Pose, clamp } from "./geom.ts";
import type { Window } from "./registry.ts";
import type { Context, Rect } from "./shell/canvas.ts";

export const PILL_GAP = 0.055;
/** Chrome stands this far in front of its window. */
const LIFT = 0.002;
/** The pill's artwork is this large; its buttons are circles of this diameter
 *  on its center line. */
export const PILL = [180, 22] as const;
const BUTTON = 18;
const BUTTONS = [
  ["Minimize", 129],
  ["Theater", 148],
  ["Close", 167],
] as const;
type Button = (typeof BUTTONS)[number];
/** The size of the pill of a window this wide. */
export function pillSize(width: number): Pair {
  const scale = clamp(width / 0.58, 0.5, 1);
  return [0.54 * scale, 0.066 * scale];
}
/** Where the pill of a window hangs, given the window's place and size. */
export function pillPose(window: Matrix, [, h]: Pair): Matrix {
  return Pose(window).translateLocal(0, -h / 2 - PILL_GAP, LIFT);
}
/** Steps fine enough to fade smoothly, coarse enough that a settled light does
 *  not redraw. */
export const step = (v: number): number => Math.round(v * 64) / 64;
/** The pill of a window in theater, on a surface of theirs. */
export function pillIn(c: Context, r: Rect, label: [string, string]): void {
  pill(c, r, label, BUTTONS, 0);
}
/** The pill of a window that can only be closed, its button lit by `lit`. */
export function loneIn(c: Context, r: Rect, title: string, lit: number): void {
  pill(c, r, ["", title], [BUTTONS[2]], lit);
}
function pill(
  c: Context,
  [x, y, w, h]: Rect,
  [app, title]: [string, string],
  buttons: readonly Button[],
  lit: number,
): void {
  c.translate(x, y);
  c.scale(w / PILL[0], h / PILL[1]);
  round(c, 0.25, 0.25, PILL[0] - 0.5, PILL[1] - 0.5, PILL[1] / 2);
  const glass = c.createLinearGradient(0, 0, 0, PILL[1]);
  glass.addColorStop(0, "rgb(38.25 30.6 48.45 / 0.78)");
  glass.addColorStop(1, "rgb(15.3 10.2 25.5 / 0.8)");
  c.fillStyle = glass;
  c.fill();
  c.strokeStyle = "rgb(255 255 255 / 0.28)";
  c.lineWidth = 0.5;
  c.stroke();
  c.fillStyle = "rgb(255 255 255 / 0.94)";
  const icon = gallery.icon(app);
  if (icon) {
    c.imageSmoothingQuality = "high";
    c.drawImage(icon.image, 7, 4.5, 13, 13);
  } else drawGlyph("Window", c, 14, 11, 16);
  pango.showLine(c, [26, 0, 90, PILL[1]], title || app, 10.5, "Start", "Medium");
  for (const [, x] of lit > 0 ? buttons : []) {
    // Hover and press light the round button itself.
    c.beginPath();
    c.arc(x, PILL[1] / 2, BUTTON / 2, 0, 2 * Math.PI);
    c.fillStyle = `rgb(255 255 255 / ${lit})`;
    c.fill();
  }
  c.fillStyle = "rgb(255 255 255 / 0.94)";
  for (const [control, x] of buttons)
    drawGlyph(control === "Theater" ? "Seat" : control, c, x, PILL[1] / 2, 12);
}
/** Where the lone button is on a surface this wide, and its corner radius. */
export function closeButton(wide: number): [Rect, number] {
  const [, , [, r]] = pillButtons(wide) as [unknown, unknown, [Button[0], Rect]];
  return [r, r[3] / 2];
}
/** Its buttons, on a surface this wide: where each is and what it does. */
export function pillButtons(wide: number): [Button[0], Rect][] {
  const by = wide / PILL[0];
  return BUTTONS.map(([control, x]) => {
    const [left, top] = [(x - BUTTON / 2) * by, (PILL[1] / 2 - BUTTON / 2) * by];
    return [control, [left, top, BUTTON * by, BUTTON * by]];
  });
}
/** A window's app, and its title. */
export function label(w: Window): [string, string] {
  return [w.app, w.title];
}
export function round(c: Context, x: number, y: number, w: number, h: number, r: number): void {
  r = Math.min(r, w / 2, h / 2);
  c.beginPath();
  for (const [i, [a, b]] of (
    [
      [x + w - r, y + r],
      [x + w - r, y + h - r],
      [x + r, y + h - r],
      [x + r, y + r],
    ] as const
  ).entries()) {
    const t = (i * Math.PI) / 2;
    c.arc(a, b, r, t - Math.PI / 2, t);
  }
  c.closePath();
}
