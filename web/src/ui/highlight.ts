//! src/ui/highlight.rs
import { QUICK, Tween, ease } from "./anim.ts";
import { type Btn, same } from "./shell/mod.ts";

const HOVER = 0.09;
export const HOVER_FADE = 0.2;
const PRESS = 0.16;
const PRESS_FADE = 0.24;
const HOLD = 0.2;
const HOLD_FADE = 0.12;

interface Light {
  lit: Btn;
  near: Tween;
  hover: Tween;
  held: Tween;
}
export class Highlights {
  /** What the pointer is over this frame. Routing sets it. */
  hover: Btn | null = null;
  /** What a laser is close to, for targets that only show when wanted. */
  near: Btn[] = [];
  /** What is held down this frame. Routing sets it. */
  held: Btn | null = null;
  private lights: Light[] = [];
  private pressed: [Btn, number] | null = null;
  /** Ease every target toward lit or unlit, shown or hidden, held or let go. */
  update(now: number): void {
    for (const lit of [this.hover, ...this.near, this.held]) {
      if (lit !== null && !this.lights.some((l) => same(l.lit, lit)))
        this.lights.push({ lit, near: Tween.at(), hover: Tween.at(), held: Tween.at() });
    }
    for (const l of this.lights) {
      const [hover, held] = [same(l.lit, this.hover), same(l.lit, this.held)];
      const near = hover || held || this.near.some((v) => same(v, l.lit));
      l.near.toggle(now, near, QUICK, "Out");
      l.hover.toggle(now, hover, HOVER_FADE, "Out");
      l.held.toggle(now, held, HOLD_FADE, "Out");
    }
    this.lights = this.lights.filter((l) =>
      [l.near, l.hover, l.held].some((t) => t.target() > 0 || t.value(now) > 0),
    );
  }
  press(lit: Btn, now: number): void {
    this.pressed = [lit, now];
  }
  /** When `lit` was last pressed. */
  pressedAt(lit: Btn): number | null {
    return this.pressed && same(this.pressed[0], lit) ? this.pressed[1] : null;
  }
  /** How far `lit` brightens now: its hover fade, a fading press flash and,
   *  while it is held, a steady glow. */
  amount(lit: Btn, now: number): number {
    const l = this.lights.find((l) => same(l.lit, lit));
    if (!l) return 0;
    const at = this.pressedAt(lit);
    const press = at === null ? 0 : PRESS * (1 - ease("Out", (now - at) / PRESS_FADE));
    return l.hover.value(now) * HOVER + l.held.value(now) * HOLD + press;
  }
  /** Every target that is lit at all, brightest first. */
  lit(now: number): [Btn, number][] {
    return this.lights
      .map((l): [Btn, number] => [l.lit, this.amount(l.lit, now)])
      .filter(([, a]) => a > 0)
      .sort((a, b) => b[1] - a[1]);
  }
}
