//! src/input.rs, as far as the interface goes by it.
import { clamp } from "./geom.ts";

/** Nothing scrolls below `SCROLL_REST`; past it the speed rises with the
 *  square of the deflection up to `SCROLL_TOP` pixels a second. */
export const SCROLL_REST = 0.15;
const SCROLL_TOP = 600;
/** How fast the stick at `v` scrolls, in pixels a second. */
function scrollSpeed(v: number): number {
  const push = clamp((Math.abs(v) - SCROLL_REST) / (1 - SCROLL_REST), 0, 1);
  return Math.sign(v) * SCROLL_TOP * push * push;
}
/** Scrolling has weight: its speed follows the stick's within about this many
 *  seconds, and glides out as long when the stick is let go. */
const SCROLL_EASE = 0.12;
/** Slower than this many pixels a second, a glide is over. */
const SCROLL_STOP = 8;
export class Glide {
  private speed = 0;
  /** How far to scroll in the next `dt` seconds with the stick at `v`, or null
   *  where nothing moves. */
  step(v: number, dt: number): number | null {
    const to = scrollSpeed(v);
    const left = Math.exp(-dt / SCROLL_EASE);
    const by = to * dt + (this.speed - to) * SCROLL_EASE * (1 - left);
    this.speed = to + (this.speed - to) * left;
    if (to === 0 && Math.abs(this.speed) < SCROLL_STOP) {
      this.speed = 0;
      return null;
    }
    return by;
  }
}
