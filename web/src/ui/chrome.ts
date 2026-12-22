//! src/chrome.rs, as far as theater goes by it.
import { draw as drawGlyph } from "./glyph.ts";
import { gallery } from "./icons.ts";
import * as pango from "./pango.ts";
import type { Window } from "./registry.ts";
import type { Context, Rect } from "./shell/canvas.ts";

export const PILL_GAP = 0.055;
/** The pill's artwork is this large; its buttons are circles of this diameter
 *  on its center line. */
export const PILL = [180, 22] as const;
const BUTTON = 18;
const BUTTONS = [
  ["Minimize", 129],
  ["Theater", 148],
  ["Close", 167],
] as const;
/** The pill of a window in theater, on a surface of theirs. */
export function pillIn(c: Context, [x, y, w, h]: Rect, [app, title]: [string, string]): void {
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
  for (const [control, x] of BUTTONS)
    drawGlyph(control === "Theater" ? "Seat" : control, c, x, PILL[1] / 2, 12);
}
/** Its buttons, on a surface this wide: where each is and what it does. */
export function pillButtons(wide: number): [(typeof BUTTONS)[number][0], Rect][] {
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
