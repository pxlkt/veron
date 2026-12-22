//! src/ui/shell/canvas.rs: a display list in mockup pixels. A button
//! registers exactly the rectangle it paints, and one scale turns every panel
//! into meters. Items look as Rust's do in JSON, which `bun run parity`
//! compares.
import type { Rect } from "../../contract.ts";
import * as chrome from "../chrome.ts";
import { type Environment, type World, nameOf, thumbnail } from "../environment.ts";
import { type Matrix, type Pair, Pose, clamp } from "../geom.ts";
import { type Glyph, draw as drawGlyph } from "../glyph.ts";
import { type Picture, gallery } from "../icons.ts";
import type { Region, Spec } from "../mod.ts";
import * as pango from "../pango.ts";
import type { Btn } from "./mod.ts";
import * as talk from "./talk.ts";
export type { Rect } from "../../contract.ts";
export type Context = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;
export type Color = [number, number, number, number];

/** Meters per mockup pixel, for every shell surface. */
export const UNIT = 0.0014;
/** Corner radius of text buttons, and of icons and previews. */
export const BUTTON_RADIUS = 12;
export const GLASS: Color = [12 / 255, 9 / 255, 18 / 255, 0.42];
export const HI: Color = [1, 1, 1, 0.09];
export const WHITE: Color = [1, 1, 1, 1];
/** Text, and text that matters less. */
export const BRIGHT: Color = [1, 1, 1, 0.94];
export const DIM: Color = [1, 1, 1, 0.58];
/** A tile that is switched on. */
export const ON: Color = [1, 1, 1, 0.22];
export const DARK = [0.08, 0.05, 0.11] as const;
/** The size of a button's glyph for each pixel its text would have. */
const GLYPH = 1.55;
export type Weight = "Medium" | "Light" | "Bold";
export type Ink = "Bright" | "Dim" | "Dark" | { Alpha: number } | { Color: Color };
export type Align = "Start" | "Center" | "End";
/** What a button shows. */
export type Mark = { Text: string } | { Glyph: Glyph };
export type Seg =
  | { Move: Pair }
  | { Line: Pair }
  | { Curve: [Pair, Pair, Pair] }
  | "Close";
export type Fit = "Fill" | "Corner" | "Center";
export interface Text {
  rect: Rect;
  text: string;
  px: number;
  ink: Ink;
  align: Align;
  weight: Weight;
}
export type Item =
  | { Box: [Rect, number, Color] }
  | { Text: Text }
  | { Icon: [Rect, string, number] }
  /** The pill of a window: its app and its title. */
  | { Pill: [Rect, string, string] }
  /** The pill of one that can only be closed: its title, and how lit that is. */
  | { Lone: [Rect, string, number] }
  | { Preview: [Rect, string] }
  /** Corner radius, picture, opacity. */
  | { Art: [Rect, number, string, number, Fit] }
  /** Corner radius, line width, color. */
  | { Outline: [Rect, number, number, Color] }
  | { Path: [Seg[], number, Color] }
  | { Shape: [Seg[], Color] }
  | { Glyph: [Glyph, Rect, number, Ink] }
  /** The part of a page this far down it that its place has room for. */
  | { Page: [Rect, talk.Page, number] }
  /** What follows is drawn only inside this rectangle, or everywhere. */
  | { Clip: Rect | null };

const rgba = ([r, g, b, a]: Color): string => `rgb(${r * 255} ${g * 255} ${b * 255} / ${a})`;
function inked(ink: Ink): string {
  if (ink === "Bright") return rgba(BRIGHT);
  if (ink === "Dim") return rgba(DIM);
  if (ink === "Dark") return rgba([...DARK, 1]);
  return rgba("Alpha" in ink ? [1, 1, 1, ink.Alpha] : ink.Color);
}
function trace(c: Context, path: Seg[]): void {
  c.beginPath();
  for (const seg of path) {
    if (seg === "Close") c.closePath();
    else if ("Move" in seg) c.moveTo(...seg.Move);
    else if ("Line" in seg) c.lineTo(...seg.Line);
    else c.bezierCurveTo(...seg.Curve[0], ...seg.Curve[1], ...seg.Curve[2]);
  }
}
/** The pose of a point on a surface of `size`, both in mockup pixels. */
export function place(pose: Matrix, size: Pair, [x, y]: Pair): Matrix {
  return Pose(pose).translateLocal((x - size[0] / 2) * UNIT, (size[1] / 2 - y) * UNIT, 0);
}
export class Canvas {
  size: Pair;
  items: Item[] = [];
  private regions: Region[] = [];
  constructor(w: number, h: number) {
    this.size = [w, h];
  }
  /** Draw what follows only inside `r`, or everywhere again. */
  clip(r: Rect | null): void {
    this.items.push({ Clip: r });
  }
  fill(r: Rect, radius: number, color: Color): void {
    this.items.push({ Box: [r, radius, color] });
  }
  /** Centered label. */
  text(rect: Rect, text: string, px: number): void {
    this.label(rect, text, px, "Bright");
  }
  /** Centered label in any ink. */
  label(rect: Rect, text: string, px: number, ink: Ink): void {
    this.items.push({ Text: { rect, text, px, ink, align: "Center", weight: "Medium" } });
  }
  /** A large, bold, centered word. */
  shout(rect: Rect, text: string, px: number, ink: Ink): void {
    this.items.push({ Text: { rect, text, px, ink, align: "Center", weight: "Bold" } });
  }
  /** A large, light, centered numeral. */
  numeral(rect: Rect, text: string, px: number): void {
    this.items.push({ Text: { rect, text, px, ink: "Bright", align: "Center", weight: "Light" } });
  }
  /** Left-aligned, ellipsized line. */
  line(rect: Rect, text: string, px: number, ink: Ink): void {
    this.items.push({ Text: { rect, text, px, ink, align: "Start", weight: "Medium" } });
  }
  /** A line that keeps its end in view as it grows. */
  tail(rect: Rect, text: string, px: number, ink: Ink): void {
    this.items.push({ Text: { rect, text, px, ink, align: "End", weight: "Medium" } });
  }
  icon(r: Rect, app: string, alpha: number): void {
    this.items.push({ Icon: [r, app, alpha] });
  }
  /** A window's pill, without what its buttons do. */
  pill(r: Rect, [app, title]: [string, string]): void {
    this.items.push({ Pill: [r, app, title] });
  }
  /** The pill of a window that can only be closed. */
  lone(r: Rect, title: string, lit: number): void {
    this.items.push({ Lone: [r, title, lit] });
  }
  /** A picture file, filling `r`. Returns whether it has loaded; until then
   *  nothing is drawn. */
  art(r: Rect, radius: number, path: string, alpha: number): boolean {
    const loaded = gallery.art(path) !== null;
    if (loaded) this.items.push({ Art: [r, radius, path, alpha, "Fill"] });
    return loaded;
  }
  /** Centered in `r`, its grid `size` pixels across. */
  glyph(glyph: Glyph, r: Rect, size: number, ink: Ink): void {
    this.items.push({ Glyph: [glyph, r, size, ink] });
  }
  /** Centered in `r`: a glyph's grid is larger than text of the same weight,
   *  as some of it is margin. */
  mark(r: Rect, mark: Mark, px: number, ink: Ink): void {
    if ("Text" in mark) this.label(r, mark.Text, px, ink);
    else this.glyph(mark.Glyph, r, px * GLYPH, ink);
  }
  /** The part of `page` from `down` it that `r` has room for. */
  page(r: Rect, page: talk.Page, down: number): void {
    this.items.push({ Page: [r, page, down] });
  }
  /** The white ring around a selected card. */
  ring(r: Rect): void {
    this.outline(r, BUTTON_RADIUS, 2, WHITE);
  }
  outline(r: Rect, radius: number, width: number, color: Color): void {
    this.items.push({ Outline: [r, radius, width, color] });
  }
  stroke(path: Seg[], width: number, color: Color): void {
    this.items.push({ Path: [path, width, color] });
  }
  /** A target with the shape it is drawn with: `radius` is the corner radius
   *  of what is painted there, so hover and press light that shape. */
  hit([x, y, w, h]: Rect, radius: number, action: Btn): void {
    const [a, b] = this.size;
    this.regions.push({ rect: [x / a, y / b, w / a, h / b], radius: radius / b, action });
  }
  button(r: Rect, mark: Mark, action: Btn): void {
    this.fill(r, BUTTON_RADIUS, HI);
    this.mark(r, mark, 13, "Bright");
    this.hit(r, BUTTON_RADIUS, action);
  }
  /** The primary choice: white with dark ink. */
  primary(r: Rect, mark: Mark, action: Btn): void {
    this.fill(r, BUTTON_RADIUS, WHITE);
    this.mark(r, mark, 13, "Dark");
    this.hit(r, BUTTON_RADIUS, action);
  }
  /** A 30×18 switch whose knob sits at `on`, 0 to 1. */
  switch(x: number, y: number, on: number): void {
    const mix = (from: number, to: number) => from + (to - from) * on;
    const track: Color = [1, 1, 1, mix(HI[3] * 2, 1)];
    this.fill([x, y, 30, 18], 9, track);
    this.fill([x + 2 + 12 * on, y + 2, 14, 14], 7, [
      mix(1, DARK[0]),
      mix(1, DARK[1]),
      mix(1, DARK[2]),
      1,
    ]);
  }
  shape(corners: Pair[], color: Color): void {
    this.solid(
      corners.map((to) => ({ Line: to })),
      color,
    );
  }
  /** A filled outline. */
  solid(path: Seg[], color: Color): void {
    this.items.push({ Shape: [path, color] });
  }
  preview(r: Rect, e: Environment): void {
    if (thumbnail(e)) this.items.push({ Preview: [r, nameOf(e)] });
    else {
      this.fill(r, BUTTON_RADIUS, HI);
      this.glyph("Eye", r, 26, "Bright");
    }
  }
  roomPreview(r: Rect, room: World): void {
    this.items.push({ Preview: [r, nameOf(room)] });
  }
  finish(key: string, pose: Matrix, alpha: number): Spec {
    const { items } = this;
    return {
      highlight: null,
      key,
      owner: null,
      pose,
      size: [this.size[0] * UNIT, this.size[1] * UNIT],
      scale: 1,
      order: "Shell",
      alpha: clamp(alpha, 0, 1),
      regions: this.regions,
      solid: true,
      items,
      // Drawn again as its pictures come in.
      revision: `${gallery.loaded} ${JSON.stringify(items)}`,
      draw: (c) => this.raster(c),
    };
  }
  raster(c: Context): void {
    const { width, height } = c.canvas;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, width, height);
    c.scale(width / this.size[0], height / this.size[1]);
    const round = ([x, y, w, h]: Rect, radius: number) => chrome.round(c, x, y, w, h, radius);
    const within = ([x, y, w, h]: Rect) => {
      c.beginPath();
      c.rect(x, y, w, h);
      c.clip();
    };
    /** Centered in its place where the shapes differ, and filled in, as the
     *  edge of a clip is not smooth. */
    const cover = (
      r: Rect,
      radius: number,
      { image, size: [iw, ih] }: Picture,
      a: number,
      fit: Fit,
    ) => {
      const [x, y, w, h] = r;
      const [wide, tall] = [w / iw, h / ih];
      const scale = fit === "Fill" ? Math.max(wide, tall) : Math.min(wide, tall);
      const [dx, dy] = [w - iw * scale, h - ih * scale];
      const at = fit === "Corner" ? [x, y + dy] : [x + dx / 2, y + dy / 2];
      c.globalAlpha = a;
      c.imageSmoothingQuality = "high";
      const paint = c.createPattern(image, "no-repeat")!;
      paint.setTransform(new DOMMatrix([scale, 0, 0, scale, at[0]!, at[1]!]));
      round(r, radius);
      c.fillStyle = paint;
      c.fill();
    };
    let clip: Rect | null = null;
    for (const item of this.items) {
      c.save();
      if (clip) within(clip);
      if ("Clip" in item) clip = item.Clip;
      else if ("Page" in item) {
        const [r, page, down] = item.Page;
        within(r);
        talk.draw(page, c, r, down);
      } else if ("Glyph" in item) {
        const [glyph, [x, y, w, h], size, ink] = item.Glyph;
        c.fillStyle = inked(ink);
        drawGlyph(glyph, c, x + w / 2, y + h / 2, size);
      } else if ("Pill" in item) {
        const [r, app, title] = item.Pill;
        chrome.pillIn(c, r, [app, title]);
      } else if ("Lone" in item) chrome.loneIn(c, ...item.Lone);
      else if ("Box" in item) {
        const [r, radius, color] = item.Box;
        round(r, radius);
        c.fillStyle = rgba(color);
        c.fill();
      } else if ("Outline" in item) {
        const [r, radius, width, color] = item.Outline;
        round(r, radius);
        c.strokeStyle = rgba(color);
        c.lineWidth = width;
        c.stroke();
      } else if ("Shape" in item) {
        const [path, color] = item.Shape;
        trace(c, path);
        c.fillStyle = rgba(color);
        c.fill();
      } else if ("Path" in item) {
        const [path, width, color] = item.Path;
        trace(c, path);
        c.lineJoin = c.lineCap = "round";
        c.strokeStyle = rgba(color);
        c.lineWidth = width;
        c.stroke();
      } else if ("Text" in item) {
        const { rect, text, px, ink, align, weight } = item.Text;
        c.fillStyle = inked(ink);
        pango.showLine(c, rect, text, px, align, weight);
      } else if ("Art" in item) {
        const [r, radius, path, alpha, fit] = item.Art;
        const picture = gallery.art(path);
        if (picture) cover(r, radius, picture, alpha, fit);
      } else if ("Preview" in item) {
        const [r, name] = item.Preview;
        const picture = gallery.preview(name);
        if (picture) cover(r, BUTTON_RADIUS, picture, 1, "Fill");
      } else {
        const [r, app, alpha] = item.Icon;
        const picture = gallery.icon(app);
        if (picture) cover(r, BUTTON_RADIUS, picture, alpha, "Fill");
        else {
          // No icon: a tinted tile with the app's initial.
          const [x, y, w, h] = r;
          c.fillStyle = rgba([0.23, 0.24, 0.41, alpha]);
          round(r, BUTTON_RADIUS);
          c.fill();
          c.fillStyle = rgba([1, 1, 1, alpha]);
          const initial = ([...app][0] ?? "?").toUpperCase();
          pango.showText(c, initial, h * 0.55, x + w * 0.27, y + h * 0.72);
        }
      }
      c.restore();
    }
  }
}
