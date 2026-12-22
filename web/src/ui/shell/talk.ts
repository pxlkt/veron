//! src/ui/shell/talk.rs: what a thread in T3 Code says, laid out the way T3
//! does.
import * as chrome from "../chrome.ts";
import type { Pair } from "../geom.ts";
import { gallery } from "../icons.ts";
import { type Alignment, type Event, type Tag, parse } from "../markdown.ts";
import * as pango from "../pango.ts";
import {
  BRIGHT,
  BUTTON_RADIUS,
  type Color,
  type Context,
  DIM,
  HI,
  type Rect,
} from "./canvas.ts";

const SIZE = 14;
const LEADING = 1.625;
/** Between paragraphs, lists, quotes and code. */
const SPACE = 10.4;
const GUTTER = 20;
const BUBBLE_PAD = 12;
const BUBBLE_RADIUS = 16;
/** A bubble is at most this much of the lane. */
const BUBBLE_MOST = 0.8;
/** Room below a message: one of the user's, or one of the agent's. */
const AFTER = [16, 8] as const;
/** Room a chip has beside its text. */
const CHIP_PAD = 5;
const PICTURE_MOST = 320;

/** One message of a thread. */
export interface Message {
  mine: boolean;
  text: string;
}
interface Style {
  bold: boolean;
  italic: boolean;
  strike: boolean;
  code: boolean;
  link: boolean;
  /** The name of a file, on a chip like code. */
  file: boolean;
}
const PLAIN: Style = {
  bold: false,
  italic: false,
  strike: false,
  code: false,
  link: false,
  file: false,
};
type Span = Style & { range: Pair };
const STYLES = Object.keys(PLAIN) as (keyof Style)[];
const alike = (a: Style, b: Style) => STYLES.every((k) => a[k] === b[k]);
const chip = (s: Style) => s.code || s.file;
class Rich {
  text = "";
  spans: Span[] = [];
  pictures: string[] = [];
  static plain(text: string): Rich {
    const rich = new Rich();
    rich.text = text;
    return rich;
  }
  push(text: string, style: Style): void {
    // A name may come in pieces. It is one chip all the same.
    const last = this.spans.at(-1);
    if (chip(style) && last && last.range[1] === this.text.length && alike(last, style)) {
      const at = last.range[1] - PAD.length;
      this.text = this.text.slice(0, at) + text + this.text.slice(at);
      last.range = [last.range[0], last.range[1] + text.length];
      return;
    }
    const from = this.text.length;
    // A chip's ends are blanks that hold on to what is in it.
    const end = chip(style) ? PAD : "";
    this.text += end + text + end;
    if (!alike(style, PLAIN)) this.spans.push({ ...style, range: [from, this.text.length] });
  }
}
/** Stands where a chip has its padding, as wide as that. */
const PAD = "\u{a0}";
/** A run of text as wide as it may get. */
export interface Words {
  text: string;
  spans: Span[];
  at: Pair;
  width: number;
  size: number;
  leading: number;
  weight: number;
  color: Color;
  /** Set in the code font, all of it. */
  mono: boolean;
  /** Which side of its width it keeps to. */
  align: Alignment;
}
type What = { Words: Words } | { Box: [Rect, number, Color] };
interface Piece {
  top: number;
  bottom: number;
  what: What;
}
/** A page never changes, so its number is all a drawing's revision needs. */
export class Page {
  private static count = 0;
  private stamp = Page.count++;
  constructor(
    public pieces: Piece[],
    /** Picture files in it, and where. */
    public pictures: [Rect, string][],
    public height: number,
  ) {}
  toJSON(): string {
    return `page ${this.stamp}`;
  }
}
/** The text laid out, for measuring and drawing alike. */
function lay(words: Words): ReturnType<typeof pango.lay> {
  const runs: pango.Run[] = [];
  const ends = [0, words.text.length, ...words.spans.flatMap((s) => s.range)];
  for (const s of words.spans.filter(chip))
    ends.push(s.range[0] + PAD.length, s.range[1] - PAD.length);
  const at = [...new Set(ends)].sort((a, b) => a - b);
  for (const [i, to] of at.slice(1).entries()) {
    const from = at[i]!;
    const style = words.spans.find((s) => from >= s.range[0] && to <= s.range[1]) ?? PLAIN;
    const blank =
      "range" in style &&
      chip(style) &&
      (from === (style as Span).range[0] || to === (style as Span).range[1]);
    const code = words.mono || style.code;
    const size = words.size * (style.code ? 0.85 : 1);
    runs.push({
      text: words.text.slice(from, to),
      face: {
        family: code ? pango.CODE_FONT : pango.FONT,
        weight: style.bold ? 700 : words.weight,
        italic: style.italic,
        size,
        shape: words.size,
      },
      // As high as capitals, so that its line grows evenly about the text.
      blank: blank ? [CHIP_PAD, words.size * 0.7] : undefined,
      underline: style.link && !style.code,
      strike: style.strike,
    });
  }
  const align = words.align === "None" ? "Left" : words.align;
  return pango.lay({ text: words.text, runs, width: words.width, line: words.size * words.leading, align });
}
/** `Page::draw` in Rust: what is in sight in `view`, whose top is `from` down
 *  the page. */
export function draw(page: Page, c: Context, [x, y, , h]: Rect, from: number): void {
  c.translate(x, y - from);
  for (const { top, bottom, what } of page.pieces) {
    if (bottom < from || top > from + h) continue;
    const set = ([r, g, b, a]: Color) => {
      c.fillStyle = `rgb(${r * 255} ${g * 255} ${b * 255} / ${a})`;
    };
    if ("Box" in what) {
      const [r, radius, color] = what.Box;
      chrome.round(c, ...r, radius);
      set(color);
      c.fill();
    } else {
      const words = what.Words;
      const rows = lay(words);
      const [x, y] = words.at;
      set(HI);
      for (const { range } of words.spans.filter(chip)) {
        for (const [cx, cy, w, h] of pango.stretch(rows, ...range)) {
          // As tall as the text in it, not as its line.
          const tall = words.size * 1.36;
          chrome.round(c, x + cx, y + cy + (h - tall) / 2, w, tall, 4);
          c.fill();
        }
      }
      set(words.color);
      pango.showRows(c, rows, x, y);
    }
  }
}
/** How much room the text takes. `bun run parity` has no browser to ask, and
 *  goes by what Rust measured. */
export let measure = (words: Words): Pair => pango.extents(lay(words));
export function measureWith(other: typeof measure): void {
  measure = other;
}
/** Events, and a look at the next one. */
class Events {
  private i = 0;
  constructor(private all: Event[]) {}
  peek(): Event | undefined {
    return this.all[this.i];
  }
  next(): Event | undefined {
    return this.all[this.i++];
  }
}
/** Blocks one below the other, their margins falling together as in CSS. */
class Flow {
  pieces: Piece[] = [];
  pictures: [Rect, string][] = [];
  y = 0;
  private margin = 0;
  /** Nothing stands here yet, so the first margin is nothing. */
  private fresh = true;
  /** How far right anything reaches. */
  private right = 0;
  /** The user's own text, whose line breaks count. */
  private mine = false;
  private space(margin: number): void {
    if (!this.fresh) this.margin = Math.max(this.margin, margin);
  }
  /** The top of the next thing. */
  private top(): number {
    this.fresh = false;
    this.y += this.margin;
    this.margin = 0;
    return this.y;
  }
  private fill(r: Rect, radius: number, color: Color): void {
    this.right = Math.max(this.right, r[0] + r[2]);
    this.pieces.push({ top: r[1], bottom: r[1] + r[3], what: { Box: [r, radius, color] } });
  }
  /** Text at its place. Returns how much room it takes. */
  private set(words: Words): Pair {
    const [w, h] = measure(words);
    this.right = Math.max(this.right, words.at[0] + w + 1);
    this.pieces.push({ top: words.at[1], bottom: words.at[1] + h, what: { Words: words } });
    return [w, h];
  }
  private static body({ text, spans }: Rich, at: Pair, width: number): Words {
    return {
      text,
      spans,
      at,
      width,
      size: SIZE,
      leading: LEADING,
      weight: 400,
      color: BRIGHT,
      mono: false,
      align: "None",
    };
  }
  /** The text up to the end of its block, or to a block within it. */
  private inline(events: Events): Rich {
    const rich = new Rich();
    const style: Style[] = [PLAIN];
    let deep = 0;
    // Where what a picture is called begins.
    const names: number[] = [];
    for (;;) {
      const now = style.at(-1)!;
      const peek = events.peek();
      if (peek === undefined) return rich;
      if (typeof peek === "object" && "End" in peek && deep === 0) return rich;
      if (typeof peek === "object" && "Start" in peek) {
        const tag = peek.Start;
        const to = { ...now };
        if (tag === "Emphasis") to.italic = true;
        else if (tag === "Strong") to.bold = true;
        else if (tag === "Strikethrough") to.strike = true;
        else if (typeof tag === "object" && "Link" in tag) {
          to.link = tag.Link.includes("://");
          to.file = !to.link;
        } else if (typeof tag === "object" && "Image" in tag) {
          rich.pictures.push(tag.Image);
          names.push(rich.text.length);
        } else return rich;
        style.push(to);
        deep += 1;
      }
      const event = events.next()!;
      if (event === "SoftBreak") rich.push(this.mine ? "\n" : " ", now);
      else if (event === "HardBreak") rich.push("\n", now);
      else if (event === "Rule") continue;
      else if ("End" in event) {
        style.pop();
        deep -= 1;
        // The picture stands for what it is called.
        if (typeof event.End === "object" && "Image" in event.End) {
          const from = names.pop()!;
          rich.text = rich.text.slice(0, from);
          rich.spans = rich.spans.filter((s) => s.range[1] <= from);
        }
      } else if ("Text" in event) rich.push(event.Text, now);
      else if ("Code" in event) rich.push(event.Code, { ...now, code: true });
      // The user may well have typed it.
      else if ("InlineHtml" in event && this.mine) rich.push(event.InlineHtml, now);
    }
  }
  private paragraph(rich: Rich, x: number, width: number): void {
    if (rich.text.trim()) {
      const [, h] = this.set(Flow.body(rich, [x, this.top()], width));
      this.y += h;
    }
    for (const path of rich.pictures) this.picture(path, x, width);
  }
  /** A picture file on this machine, whole. */
  private picture(path: string, x: number, width: number): void {
    const size = path.startsWith("/") ? gallery.art(path)?.size : undefined;
    if (!size) return;
    const [w, h] = size;
    const scale = Math.min(width / w, PICTURE_MOST / h, 1);
    this.space(SPACE);
    const r: Rect = [x, this.top(), w * scale, h * scale];
    this.y += r[3];
    this.right = Math.max(this.right, x + r[2]);
    this.space(SPACE);
    this.pictures.push([r, path]);
  }
  /** Everything up to the end of what holds it, which is taken too. */
  private blocks(events: Events, x: number, width: number, lists: Pair): void {
    for (let event = events.peek(); event !== undefined; event = events.peek()) {
      if (event === "Rule") {
        events.next();
        this.space(SPACE);
        this.fill([x, this.top(), width, 1], 0, HI);
        this.y += 1;
        this.space(SPACE);
        continue;
      }
      if (typeof event === "object" && "End" in event) {
        events.next();
        return;
      }
      if (typeof event !== "object" || !("Start" in event)) {
        // An item's own text, without a paragraph.
        this.paragraph(this.inline(events), x, width);
        continue;
      }
      const tag: Tag = event.Start;
      if (tag === "Paragraph") {
        events.next();
        this.space(SPACE);
        this.paragraph(this.inline(events), x, width);
        events.next();
        this.space(SPACE);
      } else if (typeof tag === "object" && "Heading" in tag) {
        events.next();
        this.space(20);
        const rich = this.inline(events);
        events.next();
        const words = {
          ...Flow.body(rich, [x, this.top()], width),
          size: [20, 18, 16, 14, 14, 14][tag.Heading - 1]!,
          leading: 1.3,
          weight: 600,
        };
        this.y += this.set(words)[1];
        this.space(8);
      } else if (tag === "BlockQuote") {
        events.next();
        this.space(SPACE);
        const y = this.top();
        this.fresh = true;
        this.blocks(events, x + 14.8, width - 14.8, lists);
        this.margin = 0;
        this.fill([x, y, 2, this.y - y], 0, DIM);
        this.space(SPACE);
      } else if (typeof tag === "object" && "CodeBlock" in tag) {
        events.next();
        this.space(SPACE);
        this.code(events, tag.CodeBlock, x, width);
        this.space(SPACE);
      } else if (typeof tag === "object" && "List" in tag) {
        events.next();
        this.space(SPACE);
        this.list(events, tag.List, x, width, lists);
        this.space(SPACE);
      } else if (typeof tag === "object" && "Table" in tag) {
        events.next();
        this.space(SPACE);
        this.table(events, tag.Table, x, width);
        this.space(SPACE);
      } else {
        this.paragraph(this.inline(events), x, width);
      }
    }
  }
  private code(events: Events, kind: string | null, x: number, width: number): void {
    let text = "";
    for (let event = events.next(); event !== undefined; event = events.next()) {
      if (typeof event !== "object") continue;
      if ("End" in event) break;
      if ("Text" in event) text += event.Text;
    }
    const y = this.top();
    const language = kind?.trim().split(/\s+/)[0] ?? "";
    // The box goes under what is in it.
    const under = this.pieces.length;
    let inside = y + 12.8;
    if (language) {
      this.set({
        ...Flow.body(Rich.plain(language), [x + 14.4, y + 7], width - 28.8),
        size: 11,
        mono: true,
        color: DIM,
      });
      inside = y + 34;
    }
    const rich = Rich.plain(text.replace(/\n+$/, ""));
    const [, h] = this.set({
      ...Flow.body(rich, [x + 14.4, inside], width - 28.8),
      size: 13,
      leading: 1.375,
      mono: true,
    });
    this.y = inside + h + 12.8;
    this.fill([x, y, width, this.y - y], BUTTON_RADIUS, HI);
    this.pieces.splice(under, 0, this.pieces.pop()!);
  }
  /** `lists` says how many bulleted and numbered ones this is in. */
  private list(events: Events, first: number | null, x: number, width: number, lists: Pair): void {
    const [bulleted, numbered] = lists;
    let number = first;
    let begun = false;
    for (let event = events.next(); event !== undefined; event = events.next()) {
      if (!(typeof event === "object" && "Start" in event && event.Start === "Item")) return;
      if (begun) this.space(4);
      begun = true;
      const peek = events.peek();
      let marker: string;
      if (typeof peek === "object" && "TaskListMarker" in peek) {
        events.next();
        marker = peek.TaskListMarker ? "☑" : "☐";
      } else if (number === null) marker = ["•", "◦", "▪"][Math.min(bulleted, 2)]!;
      else if (this.mine || numbered === 0 || number > 26) marker = `${number}.`;
      else if (numbered === 1) marker = `${String.fromCharCode(96 + Math.max(number, 1))}.`;
      else marker = `${roman(number)}.`;
      const [at, of] = [this.pieces.length, this.pictures.length];
      const lists: Pair =
        number === null ? [bulleted + 1, numbered] : [bulleted, numbered + 1];
      // Wide numbers widen the gutter for their item, by their bytes in Rust.
      const gutter = Math.max(GUTTER, new TextEncoder().encode(marker).length * 7.5 + 5);
      this.blocks(events, x + gutter, width - gutter, lists);
      // It stands beside the item's first line.
      const y = this.pieces[at]?.top ?? this.pictures[of]?.[0][1];
      if (y !== undefined)
        this.set({ ...Flow.body(Rich.plain(marker), [x - 10, y], gutter + 4), align: "Right" });
      if (number !== null) number += 1;
    }
  }
  private table(events: Events, aligns: Alignment[], x: number, width: number): void {
    const PAD = 24;
    const rows: Rich[][] = [];
    for (let event = events.next(); event !== undefined; event = events.next()) {
      if (typeof event !== "object") continue;
      if ("Start" in event) {
        if (event.Start === "TableHead" || event.Start === "TableRow") rows.push([]);
        else if (event.Start === "TableCell") {
          const cell = this.inline(events);
          events.next();
          rows.at(-1)?.push(cell);
        }
      } else if ("End" in event && typeof event.End === "object" && "Table" in event.End) break;
    }
    const columns = Math.max(aligns.length, 1);
    const words = (rich: Rich, at: Pair, width: number, head: boolean, align: Alignment) => ({
      ...Flow.body(rich, at, width),
      weight: head ? 600 : 400,
      align,
    });
    // As wide as its longest cell would have a column, all of them stretched
    // or squeezed to the lane alike.
    let wide: number[] = Array(columns).fill(0);
    for (const [i, row] of rows.entries()) {
      for (const [k, cell] of row.slice(0, columns).entries()) {
        const one = words(cell, [0, 0], 384, i === 0, "None");
        wide[k] = Math.max(wide[k]!, measure(one)[0] + 2);
      }
    }
    const room = width - PAD * (columns - 1);
    const share = room / Math.max(wide.reduce((a, b) => a + b), 1);
    wide = wide.map((w) => Math.max(w * share, 24));
    this.y = this.top();
    for (const [i, row] of rows.entries()) {
      const pad = i === 0 ? 8.8 : 7.2;
      let [at, tall] = [x, 0];
      for (const [k, cell] of row.slice(0, columns).entries()) {
        const one = words(cell, [at, this.y + pad], wide[k]!, i === 0, aligns[k]!);
        tall = Math.max(tall, this.set(one)[1]);
        at += wide[k]! + PAD;
      }
      this.y += tall + 2 * pad;
      this.fill([x, this.y, width, 1], 0, HI);
      this.y += 1;
    }
  }
  private markdown(text: string, x: number, width: number): void {
    this.fresh = true;
    this.blocks(new Events(parse(text)), x, width, [0, 0]);
    [this.margin, this.fresh] = [0, false];
  }
  message(message: Message, width: number): void {
    this.mine = message.mine;
    if (!message.mine) {
      this.markdown(message.text, 0, width);
      this.y += AFTER[1];
      return;
    }
    const [from, of, top] = [this.pieces.length, this.pictures.length, this.y];
    this.y += BUBBLE_PAD;
    this.right = 0;
    this.markdown(message.text, 0, width * BUBBLE_MOST - 2 * BUBBLE_PAD);
    this.y += BUBBLE_PAD;
    // The bubble is as wide as that came to, on the right.
    const by = width - BUBBLE_PAD - this.right;
    for (const { what } of this.pieces.slice(from)) {
      if ("Words" in what) what.Words.at[0] += by;
      else what.Box[0][0] += by;
    }
    for (const [r] of this.pictures.slice(of)) r[0] += by;
    const left = by - BUBBLE_PAD;
    this.fill([left, top, width - left, this.y - top], BUBBLE_RADIUS, HI);
    this.pieces.splice(from, 0, this.pieces.pop()!);
    this.y += AFTER[0];
  }
}
function roman(n: number): string {
  let out = "";
  for (const [value, sign] of [[10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]] as const) {
    while (n >= value) {
      out += sign;
      n -= value;
    }
  }
  return out;
}
/** Set these messages in a lane `width` wide. */
export function set(messages: Message[], width: number): Page {
  const flow = new Flow();
  for (const message of messages) flow.message(message, width);
  return new Page(flow.pieces, flow.pictures, flow.y);
}
/** How far apart plain text's lines are, for each pixel of its size. */
export const SPACED = 1.35;
/** Bright text of one kind, broken into lines no wider than `width`, and how
 *  much room it takes. */
export function plain(text: string, size: number, width: number): [Page, Pair] {
  const words: Words = {
    text,
    spans: [],
    at: [0, 0],
    width,
    size,
    leading: SPACED,
    weight: 500,
    color: [1, 1, 1, 0.94],
    mono: false,
    align: "None",
  };
  const room = measure(words);
  return [new Page([{ top: 0, bottom: room[1], what: { Words: words } }], [], room[1]), room];
}
/** Sets one page after another. */
export class Setter {
  private wanted: [Message[], number] | null = null;
  /** Have these set. What was to be set is no longer wanted. */
  begin(messages: Message[], width: number): void {
    this.wanted = [messages, width];
  }
  /** The page, once. */
  done(): Page | null {
    if (!this.wanted) return null;
    const page = set(...this.wanted);
    this.wanted = null;
    return page;
  }
}
