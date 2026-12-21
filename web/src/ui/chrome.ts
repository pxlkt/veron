//! src/chrome.rs, as far as theater goes by it.
import type { Window } from "./registry.ts";
import type { Context } from "./shell/canvas.ts";

export const PILL_GAP = 0.055;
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
