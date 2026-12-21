//! src/ui/shell/now.rs: pills just below the taskbar, one for each thing
//! going on. Which of them a user wants is chosen on the control panel, which
//! guests do not have.
import { PANEL, QUICK, Tween } from "../anim.ts";
import * as chrome from "../chrome.ts";
import { type Pair, Pose } from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import type { Desktop, Spec } from "../mod.ts";
import type { Registry } from "../registry.ts";
import type { Part } from "./activity.ts";
import {
  Canvas,
  type Color,
  GLASS,
  HI,
  type Ink,
  type Rect,
  UNIT,
  WHITE,
} from "./canvas.ts";
import type { Btn } from "./mod.ts";
import {
  type Call,
  type CallAction,
  type Cinema,
  type MediaAction,
  type Person,
  type Player,
  QUIET,
  type Status,
  type Thread,
  type Threads,
} from "./services.ts";
import * as share from "./share.ts";
import * as taskbar from "./taskbar.ts";

/** Surfaces of the pills start with this. */
const KEY = "now.";
export const CALL = "now.call";
export const THREADS = "now.threads";
export const playerKey = (id: number): string => `${KEY}player.${id}`;
const HEIGHT = 44;
const RADIUS = HEIGHT / 2;
const GAP = 8;
/** It continues the taskbar's slope this far below its edge. */
const BELOW = 8;
/** Room at either end of a pill, and the round pictures and buttons in it. */
const END = 7;
const PICTURE = 30;
const BUTTON = 32;
const STEP = BUTTON + 4;
/** Faces overlap a little. More people than fit are a number. */
const FACE_STEP = 34;
const FACES = 4;
/** The bar is at most this wide, and what does not fit in one row goes in the
 *  next. Pills that fit in none are left out. */
const WIDEST = 960;
const ROWS = 2;
const ROW_STEP = HEIGHT + GAP;
/** A thread's line in T3 Code's list, its title, and where its status is. */
const LINE = 26;
const TITLE = 170;
const STATUS = 16 + TITLE + 12;
const RED: Color = [0.93, 0.26, 0.27, 0.85];
const RED_GLASS: Color = [0.93, 0.26, 0.27, 0.42];

type View =
  /** What is on the theater screen, with its controls if it plays. */
  | { Screen: { app: string; title: string; player: Player | undefined; cinema: Cinema } }
  /** What an app is shown. */
  | { Share: { id: number; icon: string | null; title: string; to: string } }
  | { Call: Call }
  | { Threads: Threads }
  | { Player: Player };
/** Tells the pills apart, from one frame to the next. */
function keyOf(view: View): string {
  if ("Screen" in view) return `${KEY}screen`;
  if ("Share" in view) return `${KEY}share.${view.Share.id}`;
  if ("Call" in view) return CALL;
  if ("Threads" in view) return THREADS;
  return playerKey(view.Player.id);
}
interface Pill {
  view: View;
  show: Tween;
  /** Its middle, along its row, and which row that is. */
  x: Tween;
  row: Tween;
}
export class State {
  players: Player[] = [];
  call: Call = QUIET;
  threads: Threads = { state: "", items: [] };
  pills: Pill[] = [];
  /** Where the middle of this pill is headed, in pixels right of and below
   *  the taskbar's middle, while it is there. */
  place(key: string): Pair | null {
    const pill = this.pills.find((p) => p.show.target() > 0 && keyOf(p.view) === key);
    if (!pill) return null;
    const half = drawView(pill.view).size[1] / 2;
    const down = taskbar.HEIGHT / 2 + BELOW + half + ROW_STEP * pill.row.target();
    return [pill.x.target(), down];
  }
}
/** What is going on, in the order the pills stand. */
function goingOn(r: Registry): View[] {
  const s = r.desktop.shell;
  const out: View[] = [];
  const screen = s.theater.active() ? s.theater.screen : null;
  const w = screen === null ? undefined : r.windows.get(screen);
  if (w) {
    const [app, title] = chrome.label(w);
    const player = s.now.players.find((p) => p.screen);
    out.push({ Screen: { app, title, player, cinema: { ...s.theater.cinema } } });
  }
  for (const { id, what, to } of s.share.shown()) {
    const [icon, title] = share.label(what, r);
    out.push({ Share: { id, icon, title, to } });
  }
  const { call, threads, players } = s.now;
  if (call.state === "live") out.push({ Call: call });
  if (threads.state === "live" && threads.items.length) out.push({ Threads: threads });
  const others = players.filter((p) => !p.screen || screen === null);
  out.push(...others.map((p) => ({ Player: p })));
  return out;
}
/** Each pill's row and middle, or nothing where there is no more room. A
 *  pill stands in the first row that has room for it, and T3 Code's, which is
 *  as tall as its threads are many, to the right of the rows. */
function arrange(views: View[], sizes: Pair[]): ([number, number] | null)[] {
  const list = (i: number) => "Threads" in views[i]!;
  const side = sizes.reduce((sum, [w], i) => sum + (list(i) ? w + GAP : 0), 0);
  const ends: number[] = Array(ROWS).fill(0);
  const places = sizes.map(([w], i): [number, number] | null => {
    if (list(i)) return [0, 0];
    const row = ends.findIndex((end) => end + w + side <= WIDEST);
    if (row < 0) return null;
    const at = ends[row]! + w / 2;
    ends[row]! += w + GAP;
    return [row, at];
  });
  // The rows are centered on each other, and all of it on the taskbar.
  const span = Math.max(0, ...ends);
  const total = span + side - GAP;
  return places.map((place, i) => {
    if (!place) return null;
    const [row, at] = place;
    return list(i)
      ? [0, (total - side + GAP) / 2]
      : [row, at + (span - ends[row]! - total) / 2];
  });
}
/** Bring pills in for what has begun and send off those of what has ended. */
export function update(r: Registry): void {
  const views = goingOn(r);
  const sizes = views.map((v) => drawView(v).size);
  const places = arrange(views, sizes);
  const now = r.desktop.now;
  const state = r.desktop.shell.now;
  const old = state.pills;
  state.pills = [];
  for (const [i, view] of views.entries()) {
    const place = places[i];
    if (!place) continue;
    const [row, x] = place;
    const known = old.findIndex((p) => keyOf(p.view) === keyOf(view));
    const pill =
      known >= 0
        ? { ...old.splice(known, 1)[0]!, view }
        : { view, show: Tween.at(), x: Tween.at(x), row: Tween.at(row) };
    pill.show.toggle(now, true, PANEL, "Spring");
    pill.x.set(now, x, QUICK, "Out");
    pill.row.set(now, row, QUICK, "Out");
    state.pills.push(pill);
  }
  for (const pill of old) {
    pill.show.toggle(now, false, QUICK, "Out");
    if (pill.show.value(now) > 0) state.pills.push(pill);
  }
}
export function draw(d: Desktop): Spec[] {
  const s = d.shell;
  const bar = s.bar.show.value(d.now);
  const out: Spec[] = [];
  for (const pill of s.now.pills) {
    const [a, row] = [pill.show.value(d.now), pill.row.value(d.now)];
    // What shows more of it stands in its place.
    const over = s.activity.over(keyOf(pill.view));
    const more = over ? s.progress(d.now, "Activity") : 0;
    const alpha = bar * a * (1 - more);
    if (alpha <= 0) continue;
    const canvas = drawView(pill.view);
    const height = canvas.size[1];
    const down = taskbar.HEIGHT / 2 + BELOW * a + height / 2 + ROW_STEP * row;
    const pose = Pose(taskbar.pose(d)).translateLocal(
      pill.x.value(d.now) * UNIT,
      -down * UNIT,
      0,
    );
    const spec = canvas.finish(keyOf(pill.view), pose, alpha);
    // On its way out it is no longer in the way.
    const covered = over && s.open === "Activity";
    if (pill.show.target() === 0 || covered) {
      spec.regions = [];
      spec.solid = false;
    }
    out.push(spec);
  }
  return out;
}
/** An empty one. Whatever is not a button is a handle, as on the taskbar. */
function pill([w, h]: Pair): Canvas {
  const c = new Canvas(w, h);
  c.hit([0, 0, w, h], RADIUS, "Grip");
  c.fill([0, 0, w, h], RADIUS, GLASS);
  return c;
}
type Item = (c: Canvas) => void;
/** A pill being laid out from its left end. */
class Row {
  private items: Item[] = [];
  x = END;
  put(item: Item): void {
    this.items.push(item);
  }
  /** A round button, lit in `color`. */
  button(color: Color, b: Btn, glyph: Glyph, size: number): void {
    const r: Rect = [this.x, (HEIGHT - BUTTON) / 2, BUTTON, BUTTON];
    this.put((c) => {
      c.fill(r, BUTTON / 2, color);
      c.glyph(glyph, r, size, "Bright");
      c.hit(r, BUTTON / 2, b);
    });
    this.x += STEP;
  }
  /** A button with words. */
  words(width: number, color: Color, ink: Ink, label: string, b: Btn | null): void {
    const r: Rect = [this.x, (HEIGHT - BUTTON) / 2, width, BUTTON];
    this.put((c) => {
      c.fill(r, BUTTON / 2, color);
      c.label(r, label, 12.5, ink);
      if (b) c.hit(r, BUTTON / 2, b);
    });
    this.x += width + 4;
  }
  /** Two lines, and how far along it is under them. */
  lines(width: number, title: string, note: string, played: number | null): void {
    const [x, up] = [this.x, played !== null ? 3 : 0];
    this.put((c) => {
      c.line([x, 6 - up, width, 17], title, 13, "Bright");
      c.line([x, 23 - up, width, 15], note, 11, "Dim");
      if (played !== null) {
        c.fill([x, 37, width, 3], 1.5, HI);
        c.fill([x, 37, width * played, 3], 1.5, WHITE);
      }
    });
    this.x += width + 10;
  }
  icon(app: string): void {
    const r: Rect = [this.x + 2, (HEIGHT - PICTURE) / 2, PICTURE, PICTURE];
    this.put((c) => c.icon(r, app, 1));
    this.x += PICTURE + 12;
  }
  glyph(glyph: Glyph): void {
    const r: Rect = [this.x + 2, (HEIGHT - PICTURE) / 2, PICTURE, PICTURE];
    this.put((c) => c.glyph(glyph, r, PICTURE * 0.9, "Bright"));
    this.x += PICTURE + 12;
  }
  /** All there is so far, but for the pill's end, shows more of itself. */
  more(part: Part): void {
    const r: Rect = [END - 3, 4, this.x - END - 2, HEIGHT - 8];
    this.items.unshift((c) => c.hit(r, r[3] / 2, { Activity: part }));
  }
  finish(): Canvas {
    const width = this.x - 4 + END;
    const c = pill([width, HEIGHT]);
    for (const item of this.items) item(c);
    return c;
  }
}
/** The buttons a player has: a track back and on, or ten seconds. */
export function controls(p: Player): [Glyph, MediaAction][] {
  const toggle: [Glyph, MediaAction] = [p.playing ? "Pause" : "Play", "toggle"];
  if (p.skips) return [["Previous", "previous"], toggle, ["Next", "next"]];
  if (p.seeks) return [["Back10", "back"], toggle, ["Forward10", "forward"]];
  return [toggle];
}
function transport(row: Row, p: Player): void {
  for (const [glyph, action] of controls(p))
    row.button(HI, { Media: [p.id, action] }, glyph, 24);
}
export function clock(v: number): string {
  const [h, m, s] = [Math.floor(v / 3600), Math.floor(v / 60), v % 60];
  const two = (n: number) => `${n}`.padStart(2, "0");
  return h ? `${h}:${two(m % 60)}:${two(s)}` : `${m}:${two(s)}`;
}
export function played(p: Player): number | null {
  return p.length > 0 ? Math.min(p.position / p.length, 1) : null;
}
/** The pill. */
function drawView(view: View): Canvas {
  const row = new Row();
  if ("Screen" in view) {
    const { app, title, player, cinema } = view.Screen;
    row.icon(app);
    const [note, along] =
      player && player.length > 0
        ? [`${clock(player.position)} / ${clock(player.length)}`, played(player)]
        : [app, null];
    row.lines(124, title || app, note, along);
    if (player) {
      transport(row, player);
      if (player.volume) {
        for (const [glyph, action] of [
          ["Quieter", "quieter"],
          ["Louder", "louder"],
        ] as [Glyph, MediaAction][])
          row.button(HI, { Media: [player.id, action] }, glyph, 22);
      }
    }
    const [color, ink, press]: [Color, Ink, Btn | null] =
      // The processing chain cannot run on this machine.
      cinema.unavailable !== null
        ? [HI.map((v) => v * 0.5) as Color, "Dim", null]
        : cinema.active
          ? [WHITE, "Dark", "Cinema"]
          : [HI, "Bright", "Cinema"];
    row.words(104, color, ink, "Cinema sound", press);
    row.words(50, HI, "Bright", "Exit", "Exit");
  } else if ("Player" in view) {
    const p = view.Player;
    if (!p.art) row.icon(p.icon);
    else {
      const r: Rect = [row.x + 2, (HEIGHT - PICTURE) / 2, PICTURE, PICTURE];
      row.put((c) => {
        if (!c.art(r, 7, p.art, 1)) c.icon(r, p.icon, 1);
      });
      row.x += PICTURE + 12;
    }
    row.lines(116, p.title || p.app, p.artist || p.app, played(p));
    row.more({ Player: p.id });
    transport(row, p);
  } else if ("Share" in view) {
    const { id, icon, title, to } = view.Share;
    if (icon !== null) row.icon(icon);
    else row.glyph("View");
    row.lines(124, title, `Shared with ${to}`, null);
    row.words(50, RED, "Bright", "Stop", { Unshare: id });
  } else if ("Call" in view) drawCall(row, view.Call);
  else return list(view.Threads.items);
  return row.finish();
}
const AMBER: Color = [1, 0.727, 0, 1];
const BLUE: Color = [0.317, 0.635, 1, 1];
/** T3 Code's own word and dark theme color for a status, and its icon. */
export function dress(status: Status): [string, Glyph, Color] {
  switch (status) {
    case "approval":
      return ["Approval", "ThreadApproval", AMBER];
    case "input":
      return ["Input", "ThreadInput", [0.64, 0.702, 1, 1]];
    case "failed":
      return ["Failed", "ThreadFailed", [1, 0.392, 0.403, 1]];
    case "preparing":
      return ["Setting up", "ThreadWorking", BLUE];
    case "working":
      return ["Working", "ThreadWorking", BLUE];
    case "waiting":
      return ["Waiting", "ThreadWaiting", [0.639, 0.639, 0.639, 1]];
    case "woke":
      return ["Woke", "ThreadWoke", AMBER];
    case "done":
      return ["Done", "ThreadDone", [0, 0.832, 0.573, 1]];
  }
}
/** Threads one below the other, as in T3 Code's sidebar. */
function list(threads: Thread[]): Canvas {
  const size: Pair = [STATUS + 94, threads.length * LINE + HEIGHT - LINE];
  const c = pill(size);
  for (const [i, thread] of threads.entries()) {
    const y = (HEIGHT - LINE) / 2 + i * LINE;
    const [label, glyph, color] = dress(thread.status);
    c.hit([7, y, size[0] - 14, LINE], LINE / 2, { Activity: { Thread: i } });
    c.line([16, y, TITLE, LINE], thread.title, 13, "Bright");
    c.glyph(glyph, [STATUS, y, 16, LINE], 16, { Color: color });
    c.line([STATUS + 21, y, 64, LINE], label, 12, { Color: color });
  }
  return c;
}
/** Someone in a call, ringed while they talk. */
export function face(c: Canvas, r: Rect, person: Person): void {
  const [round, a] = [r[2] / 2, person.muted ? 0.45 : 1];
  c.fill(r, round, HI);
  if (!c.art(r, round, person.picture, a)) {
    const first = ([...person.name][0] ?? "?").toUpperCase();
    c.text(r, first, r[2] * 0.43);
  }
  if (person.speaking) c.outline(r, round, 2.5, WHITE);
}
/** Whoever talks is among the `most` that are shown. */
export function heard(people: Person[], most: number): Person[] {
  if (people.length <= most) return people;
  return people.toSorted((a, b) => +b.speaking - +a.speaking).slice(0, most - 1);
}
function drawCall(row: Row, call: Call): void {
  const people = heard(call.people, FACES);
  const more = call.people.length - people.length;
  for (const person of people) {
    const r: Rect = [row.x, (HEIGHT - PICTURE) / 2, PICTURE, PICTURE];
    row.put((c) => face(c, r, person));
    row.x += FACE_STEP;
  }
  if (more > 0) {
    const r: Rect = [row.x, (HEIGHT - PICTURE) / 2, PICTURE, PICTURE];
    row.put((c) => {
      c.fill(r, PICTURE / 2, HI);
      c.text(r, `+${more}`, 12);
    });
    row.x += FACE_STEP;
  }
  row.x += 6;
  const talking = call.people.filter((p) => p.speaking).map((p) => p.name);
  const note = talking.length ? talking.join(", ") : `${call.people.length} in call`;
  row.lines(96, call.name || "Call", note, null);
  row.more("Call");
  for (const [color, action, glyph, size] of callControls(call))
    row.button(color, { Call: action }, glyph, size);
}
/** The buttons a call has, how each is lit and how large its icon is. */
export function callControls(call: Call): [Color, CallAction, Glyph, number][] {
  const lit = (off: boolean) => (off ? RED_GLASS : HI);
  // Deafened, he is not heard either.
  const silent = call.muted || call.deafened;
  return [
    [lit(silent), "mute", silent ? "MicOff" : "Mic", 21],
    [lit(call.deafened), "deafen", call.deafened ? "HeadsetOff" : "Headset", 21],
    [RED, "leave", "HangUp", 24],
  ];
}
