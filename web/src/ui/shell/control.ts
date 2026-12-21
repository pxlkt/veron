//! src/ui/shell/control.rs: the tiles theater's panel shares with the control
//! panel, which guests do not have.
import type { Pair } from "../geom.ts";
import type { Btn } from "./mod.ts";
import { type Canvas, HI, ON, type Rect } from "./canvas.ts";

export const TILE: Pair = [145, 82];
const TILE_RADIUS = 16;
/** A tile with a title, a value line and, for toggles, a switch at `on`. */
export function tile(
  c: Canvas,
  [x, y]: Pair,
  label: string,
  value: string,
  on: number | null,
  b: Btn,
): void {
  const r: Rect = [x, y, TILE[0], TILE[1]];
  c.fill(r, TILE_RADIUS, HI);
  if (on !== null) {
    c.fill(r, TILE_RADIUS, [1, 1, 1, (ON[3] - HI[3]) * on]);
    c.switch(x + TILE[0] - 41, y + 11, on);
  }
  c.line([x + 12, y + 34, 129, 21], label, 13, "Bright");
  c.line([x + 12, y + 54, 129, 18], value, 11, "Dim");
  c.hit(r, TILE_RADIUS, b);
}
/** A tile `width` wide that steps a value with chevrons at its ends. */
export function step(
  c: Canvas,
  [x, y]: Pair,
  width: number,
  label: string,
  value: string,
  b: (by: number) => Btn,
): void {
  c.fill([x, y, width, TILE[1]], TILE_RADIUS, HI);
  c.line([x + 12, y + 9, width - 24, 24], label, 13, "Bright");
  c.button([x + 7, y + 40, 34, 34], { Glyph: "Left" }, b(-1));
  c.text([x + 42, y + 40, width - 84, 34], value, 13);
  c.button([x + width - 41, y + 40, 34, 34], { Glyph: "Right" }, b(1));
}
