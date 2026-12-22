//! How veron sets text, which is Pango's part there: which letters stand
//! where, in the same font at the same shape. The browser draws them one by
//! one, as its own layout would put them elsewhere.
import type { Rect } from "../contract.ts";
import { type Pair, PIXELS_PER_METER } from "./geom.ts";
import { type Align, type Context, UNIT, type Weight } from "./shell/canvas.ts";

export const FONT = "Google Sans Flex";
export const CODE_FONT = "Google Sans Code";
/** Load the fonts from where the page has them. Nothing may be set before. */
export async function load(flex: string, code: string, italic: string): Promise<void> {
  const faces = [
    new FontFace(FONT, `url(${flex})`, { weight: "1 1000" }),
    new FontFace(CODE_FONT, `url(${code})`, { weight: "300 800" }),
    new FontFace(CODE_FONT, `url(${italic})`, { weight: "300 800", style: "italic" }),
  ];
  for (const face of faces) document.fonts.add(await face.load());
}
/** Device pixels in a mockup pixel, across and down. They are a little apart
 *  where a surface comes to a broken number of them. */
const scale = (c: Context): Pair => {
  const { a, d } = c.getTransform();
  return [a, d];
};
const usual = (): Pair => [UNIT * PIXELS_PER_METER, UNIT * PIXELS_PER_METER];
/** Points in a pixel: the shape of a letter goes by its size in points. */
const POINTS = 0.75;
const WEIGHTS: Record<Weight, number> = { Medium: 500, Light: 300, Bold: 700 };
const ELLIPSIS = "…";
/** Letters the font joins into one. */
const JOINED = /ff[bhijklt]|f[bfhijklt]|t[ft]/;

/** A font, how large its letters are, and for which size they are shaped. */
export interface Face {
  family: string;
  weight: number;
  italic: boolean;
  size: number;
  shape: number;
}
const flex = (size: number, weight: number, [, down]: Pair): Face => ({
  family: FONT,
  weight,
  italic: false,
  size,
  shape: size * down * POINTS,
});
/** The browser shapes letters for the size it is given, so it is given that
 *  one, and what it says and draws is scaled. */
const css = (f: Face): string =>
  `${f.italic ? "italic " : ""}${f.weight} ${f.shape}px "${f.family}"`;
/** Letters that are one, and where they stand. */
interface Cluster {
  text: string;
  /** Where it is in its text. */
  at: number;
  wide: number;
}
let ruler: CanvasRenderingContext2D | undefined;
function measuring(face: Face): CanvasRenderingContext2D {
  ruler ??= document.createElement("canvas").getContext("2d")!;
  ruler.textRendering = "geometricPrecision";
  ruler.font = css(face);
  return ruler;
}
const letters = new Intl.Segmenter("en", { granularity: "grapheme" });
/** The letters of `text` and how far each reaches, kerning included. */
function clusters(text: string, face: Face): Cluster[] {
  const out: Cluster[] = [];
  const joins = face.family === FONT;
  for (const part of joins ? text.split(new RegExp(`(${JOINED.source})`)) : [text]) {
    const parts = joins && JOINED.test(part) ? [part] : [...letters.segment(part)].map((v) => v.segment);
    for (const text of parts) {
      const last = out.at(-1);
      out.push({ text, at: last ? last.at + last.text.length : 0, wide: 0 });
    }
  }
  const c = measuring(face);
  const alone = new Map<string, number>();
  const width = (text: string) => {
    let wide = alone.get(text);
    if (wide === undefined) alone.set(text, (wide = c.measureText(text).width));
    return wide;
  };
  for (const [i, one] of out.entries()) {
    const next = out[i + 1]?.text;
    const wide = next === undefined ? width(one.text) : width(one.text + next) - width(next);
    one.wide = (wide * face.size) / face.shape;
  }
  return out;
}
/** How far the font reaches above and below its line for each pixel of its
 *  size. */
const reaches = new Map<string, Pair>();
function reach(family: string): Pair {
  let known = reaches.get(family);
  if (!known) {
    const size = 1000;
    const face = { family, weight: 400, italic: false, size, shape: size };
    const m = measuring(face).measureText("x");
    known = [m.fontBoundingBoxAscent / size, m.fontBoundingBoxDescent / size];
    reaches.set(family, known);
  }
  return known;
}
/** A line of text set in its place, from the place's top left corner. */
export interface Line {
  face: Face;
  /** The letters and where they begin. */
  glyphs: [string, number][];
  baseline: number;
}
const lines = new Map<string, Line>();
/** `lay` in src/ui/shell/canvas.rs. */
export function layLine(
  text: string,
  [width, height]: Pair,
  px: number,
  align: Align,
  weight: Weight,
  scale = usual(),
): Line {
  const key = JSON.stringify([text, width, height, px, align, weight, scale]);
  const known = lines.get(key);
  if (known) return known;
  const face = flex(px, WEIGHTS[weight], scale);
  // Letters keep to whole pixels of the surface.
  const whole = (text: string) =>
    clusters(text, face).map((v) => ({ ...v, wide: Math.round(v.wide * scale[1]) / scale[1] }));
  const length = (all: Cluster[]) => all.reduce((sum, v) => sum + v.wide, 0);
  let set = whole(text.replace(/[\r\n\u2028\u2029]+/g, " "));
  if (length(set) > width) {
    const dots = whole(ELLIPSIS);
    let left = length(set) + length(dots);
    while (set.length && left > width) {
      left -= (align === "End" ? set.shift() : set.pop())!.wide;
    }
    set = align === "End" ? [...dots, ...set] : [...set, ...dots];
  }
  const spare = width - length(set);
  let x = align === "Start" ? 0 : align === "End" ? spare : spare / 2;
  const glyphs = set.map(({ text, wide }): [string, number] => {
    x += wide;
    return [text, x - wide];
  });
  const [above, below] = reach(FONT).map((v) => Math.ceil(v * px)) as Pair;
  const line = { face, glyphs, baseline: (height - above - below) / 2 + above };
  if (lines.size > 2000) lines.clear();
  lines.set(key, line);
  return line;
}
/** `pangocairo::show_layout` in Rust, for a line. */
export function showLine(
  c: Context,
  [x, y, w, h]: Rect,
  text: string,
  px: number,
  align: Align,
  weight: Weight,
): void {
  const line = layLine(text, [w, h], px, align, weight, scale(c));
  for (const [text, at] of line.glyphs) show(c, text, line.face, x + at, y + line.baseline);
}
/** `show_text` in Rust: the regular font from here on. */
export function showText(c: Context, text: string, px: number, x: number, y: number): void {
  show(c, text, flex(px, 400, scale(c)), x, y);
}
function show(c: Context, text: string, face: Face, x: number, y: number): void {
  if (!text.trim()) return;
  c.save();
  c.textRendering = "geometricPrecision";
  c.font = css(face);
  const scale = face.size / face.shape;
  // The browser lifts level text to whole pixels, and Cairo does not. This is
  // not level, by less than there is to see.
  c.transform(scale, 1e-3, 0, scale, x, y);
  c.fillText(text, 0, 0);
  c.restore();
}

/** Text of more than one line and style. */
export interface Words {
  text: string;
  runs: Run[];
  width: number;
  /** How high a line is, at least. */
  line: number;
  align: "Left" | "Center" | "Right";
}
/** A stretch of it in one style. */
export interface Run {
  text: string;
  face: Face;
  /** Room this wide and high in place of its text. */
  blank?: Pair;
  underline: boolean;
  strike: boolean;
}
interface Piece extends Cluster {
  run: Run;
  x: number;
}
interface Row {
  pieces: Piece[];
  top: number;
  height: number;
  baseline: number;
  left: number;
  width: number;
}
/** Whether a line may end between these two. */
function breaks(before: string, after: string): boolean {
  if (/\s$/.test(before) && before !== "\u{a0}") return !/^[^\S\u{a0}]/u.test(after);
  if (/^[\s\u{a0}]/u.test(after) || before === "\u{a0}") return false;
  if (/[-‐–]$/.test(before)) return /^\p{L}/u.test(after);
  if (before === "/") return /^\p{L}/u.test(after);
  if (before === "—" || after === "—") return true;
  const wide = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Extended_Pictographic}]/u;
  return (wide.test(before) || wide.test(after)) && !/^[\p{P}\p{M}]/u.test(after);
}
/** Set it in lines, broken between words or else within one. */
export function lay(words: Words): Row[] {
  const rows: Row[] = [];
  let top = 0;
  const end = (pieces: Piece[], run: Run) => {
    // Each style's line is as high, about its own letters.
    let [high, low] = [Infinity, -Infinity];
    for (const { face, blank } of new Set([run, ...pieces.map((p) => p.run)])) {
      const [above, below] = blank ? [blank[1], 0] : reach(face.family).map((v) => v * face.size);
      const from = -above! - (words.line - above! - below!) / 2;
      [high, low] = [Math.min(high, from), Math.max(low, from + words.line)];
    }
    let width = 0;
    for (const p of pieces) [p.x, width] = [width, width + p.wide];
    // A blank a line ends in takes no room.
    const last = pieces.at(-1);
    if (last && !last.run.blank && /^\s$/.test(last.text)) width -= last.wide;
    const spare = words.width - width;
    const left = words.align === "Right" ? spare : words.align === "Center" ? spare / 2 : 0;
    rows.push({ pieces, top, height: low - high, baseline: top - high, left, width });
    top += low - high;
  };
  let [line, wide]: [Piece[], number] = [[], 0];
  let at = 0;
  let current = words.runs[0]!;
  for (const run of words.runs) {
    current = run;
    const parts = run.blank
      ? [{ text: run.text, at: 0, wide: run.blank[0] }]
      : run.text.split(/(\n)/).flatMap((v, i, all) => {
          const from = all.slice(0, i).join("").length;
          if (v === "\n") return [{ text: v, at: from, wide: 0 }];
          return clusters(v, run.face).map((one) => ({ ...one, at: from + one.at }));
        });
    for (const part of parts) {
      if (part.text === "\n") {
        end(line, run);
        [line, wide] = [[], 0];
        continue;
      }
      const piece = { ...part, at: at + part.at, run, x: 0 };
      if (wide + piece.wide > words.width && line.length && !/^\s$/.test(piece.text)) {
        // Back to where it may end, or right here.
        const all = [...line, piece];
        let i = line.length;
        while (i > 0 && !breaks(all[i - 1]!.text, all[i]!.text)) i--;
        const next = i > 0 ? line.splice(i) : [];
        end(line, line[0]!.run);
        line = next;
        wide = line.reduce((sum, p) => sum + p.wide, 0);
      }
      line.push(piece);
      wide += piece.wide;
    }
    at += run.text.length;
  }
  end(line, current);
  return rows;
}
/** `pixel_extents` in Rust: how wide and high it comes to. */
export function extents(rows: Row[]): Pair {
  const left = Math.min(...rows.map((r) => r.left));
  const right = Math.max(...rows.map((r) => r.left + r.width));
  const last = rows.at(-1)!;
  return [Math.round(right) - Math.round(left), Math.round(last.top + last.height)];
}
/** `chips` in src/ui/shell/talk.rs: where a stretch of the text is, one
 *  rectangle to a line. */
export function stretch(rows: Row[], from: number, to: number): Rect[] {
  return rows.flatMap((r): Rect[] => {
    const within = r.pieces.filter((p) => p.at >= from && p.at < to);
    const [first, last] = [within[0], within.at(-1)];
    if (!first || !last) return [];
    return [[r.left + first.x, r.top, last.x + last.wide - first.x, r.height]];
  });
}
/** `pangocairo::show_layout` in Rust. */
export function showRows(c: Context, rows: Row[], x: number, y: number): void {
  for (const row of rows) {
    for (const p of row.pieces) {
      const [left, base] = [x + row.left + p.x, y + row.baseline];
      if (!p.run.blank) show(c, p.text, p.run.face, left, base);
      const { size } = p.run.face;
      if (p.run.underline) c.fillRect(left, base + size * 0.1, p.wide, size * 0.05);
      if (p.run.strike) c.fillRect(left, base - size * 0.3, p.wide, size * 0.05);
    }
  }
}
