//! src/glyph.rs: the interface's icons. `bun run sync` has their SVGs.
import svgs from "../../generated/ui/glyphs.json";
import type { Context } from "./shell/canvas.ts";

export type Glyph = keyof typeof svgs;
interface Shape {
  /** Left, top and the grid's size. */
  view: [number, number, number];
  path: Path2D;
  /** The strokes' width, for icons that are lines. */
  stroke: number | null;
}
const shapes = new Map<Glyph, Shape>();
/** Draw it in the context's fill color, its grid `size` across and centered
 *  on a point. */
export function draw(glyph: Glyph, c: Context, x: number, y: number, size: number): void {
  let shape = shapes.get(glyph);
  if (!shape) shapes.set(glyph, (shape = read(svgs[glyph])));
  const { view, path, stroke } = shape;
  c.save();
  c.translate(x - size / 2, y - size / 2);
  c.scale(size / view[2], size / view[2]);
  c.translate(-view[0], -view[1]);
  if (stroke === null) c.fill(path);
  else {
    c.strokeStyle = c.fillStyle;
    c.lineWidth = stroke;
    c.lineCap = c.lineJoin = "round";
    c.stroke(path);
  }
  c.restore();
}
function read(svg: string): Shape {
  const [head = "", ...tags] = svg.split("<").slice(1);
  const [left = 0, top = 0, grid = 1] = attribute(head, "viewBox")!.split(/[ ,]+/).map(Number);
  const path = new Path2D();
  for (const tag of tags) {
    const number = (name: string) => Number(attribute(tag, name));
    switch (tag.split(/[ >]/)[0]) {
      case "path":
        path.addPath(new Path2D(attribute(tag, "d")!));
        break;
      case "circle": {
        const [x, y, r] = [number("cx"), number("cy"), number("r")];
        path.moveTo(x + r, y);
        path.arc(x, y, r, 0, Math.PI * 2);
        path.closePath();
        break;
      }
      case "line":
        path.moveTo(number("x1"), number("y1"));
        path.lineTo(number("x2"), number("y2"));
    }
  }
  const stroke = attribute(head, "stroke-width");
  return { view: [left, top, grid], path, stroke: stroke === null ? null : Number(stroke) };
}
function attribute(tag: string, name: string): string | null {
  return tag.match(new RegExp(` ${name}="([^"]*)"`))?.[1] ?? null;
}
