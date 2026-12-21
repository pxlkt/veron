//! src/ui/shell/activity.rs: what the now bar only hints at, in a larger
//! version of the pill it is on.
import { QUICK, Tween } from "../anim.ts";
import { type Pair, Pose, clamp } from "../geom.ts";
import type { Glyph } from "../glyph.ts";
import { Glide } from "../input.ts";
import type { Desktop, Spec } from "../mod.ts";
import { Canvas, type Color, GLASS, HI, type Ink, type Rect, UNIT, WHITE } from "./canvas.ts";
import { type Btn, type Shell, unixTime } from "./mod.ts";
import * as now from "./now.ts";
import {
  type Call,
  type MediaAction,
  NOTHING,
  type Player,
  QUIET,
  type Reading,
  type Status,
} from "./services.ts";
import { type Page, Setter } from "./talk.ts";
import * as taskbar from "./taskbar.ts";

/** How far in front of its pill it hovers, in pixels. */
const FRONT = 110;
/** It hangs at most this far below its pill's middle. A taller one goes up. */
const HANG = 124;
const PAD = 12;
const RADIUS = 22;
const HEADER = 36;
/** The lane messages are set in, the room beside it, and how much of them is
 *  in sight. */
const LANE = 340;
const MARGIN = 14;
const VIEW: Pair = [90, 380];
/** Below the messages of a thread that is working. */
const WORKING = 34;
const PEOPLE = 260;
const PERSON = 34;
const MOST = 6;
const PLAYER = 320;
const COVER = 84;
/** The cross in its corner, and the round buttons at its foot. */
const CROSS = 24;
const BUTTON = 40;

/** A part of the now bar that shows more when it is selected: a thread, by
 *  its place in the list, the call, or a player. */
export type Part = { Thread: number } | "Call" | { Player: number };
type Subject = { Thread: string } | "Call" | { Player: number };
/** The pill it is on. */
function pillOf(subject: Subject): string {
  if (subject === "Call") return now.CALL;
  return "Thread" in subject ? now.THREADS : now.playerKey(subject.Player);
}
/** The thread that is open. */
class Talk {
  told: Reading | null = null;
  setter = new Setter();
  page: Page | null = null;
  /** How far up from its end it is scrolled. */
  up = 0;
  constructor(
    public title: string,
    public status: Status,
  ) {}
  working(): number | null {
    return this.told?.since ?? null;
  }
  /** How tall all of it is. */
  private length(): number {
    return (this.page?.height ?? 0) + (this.working() !== null ? WORKING : 0);
  }
  view(): number {
    return clamp(this.length() + MARGIN, ...VIEW);
  }
  /** How much of it is out of sight. */
  over(): number {
    return Math.max(this.length() + MARGIN - this.view(), 0);
  }
  update(): void {
    const page = this.setter.done();
    if (!page) return;
    // Read further up, it stays where it is read as more is said.
    if (this.up > 0 && this.page) this.up += page.height - this.page.height;
    this.page = page;
    this.up = clamp(this.up, 0, this.over());
  }
}
export class State {
  subject: Subject | null = null;
  talk: Talk | null = null;
  /** The thread the companion was last asked to read. */
  read: string | null = null;
  /** What plays and who is in the call, as last seen, for the way out. */
  player: Player = NOTHING;
  call: Call = QUIET;
  /** Where its middle is, its pill's, in pixels right of and below the
   *  taskbar's middle. */
  at = [Tween.at(), Tween.at()] as const;
  private glide = new Glide();
  private last = 0;
  /** Whether it stands in the place of this pill. */
  over(pill: string): boolean {
    return this.subject !== null && pillOf(this.subject) === pill;
  }
  /** What the companion says of a thread. */
  told(reading: Reading): void {
    const { subject, talk } = this;
    const open =
      subject !== null &&
      typeof subject === "object" &&
      "Thread" in subject &&
      subject.Thread === reading.id;
    if (!talk || !open) return;
    if (JSON.stringify(talk.told?.items) !== JSON.stringify(reading.items))
      talk.setter.begin(reading.items, LANE);
    talk.told = reading;
  }
  /** The stick: up shows what was said before. */
  stick(now: number, v: number): void {
    const dt = clamp(now - this.last, 0, 0.1);
    this.last = now;
    const by = this.glide.step(v, dt);
    const talk = this.talk;
    // The glide counts down the page.
    if (by !== null && talk) talk.up = clamp(talk.up - by, 0, talk.over());
  }
}
/** Something on the now bar was selected. */
export function press(s: Shell, time: number, part: Part): void {
  let subject: Subject;
  let talk: Talk | null = null;
  if (typeof part === "object" && "Thread" in part) {
    const thread = s.now.threads.items[part.Thread];
    if (!thread) return;
    subject = { Thread: thread.id };
    talk = new Talk(thread.title, thread.status);
  } else subject = part;
  const open = s.open === "Activity";
  if (open && JSON.stringify(s.activity.subject) === JSON.stringify(subject))
    return s.show(time, null);
  const to = s.now.place(pillOf(subject));
  if (to) {
    for (const [i, at] of s.activity.at.entries()) {
      if (open) at.set(time, to[i]!, QUICK, "Out");
      else at.snap(to[i]!);
    }
  }
  s.activity.talk = talk;
  s.activity.subject = subject;
  s.show(time, "Activity");
}
/** Keep up with what it shows, and have the companion do so. */
export function update(d: Desktop): void {
  follow(d);
  const state = d.shell.activity;
  const { subject } = state;
  const read =
    subject && typeof subject === "object" && "Thread" in subject ? subject.Thread : null;
  if (state.read !== read) {
    state.read = read;
    d.shell.send({ thread: read });
  }
}
function follow(d: Desktop): void {
  const [time, s] = [d.now, d.shell];
  const state = s.activity;
  const { subject, talk } = state;
  if (subject === null) return;
  if (s.open !== "Activity") {
    if (s.progress(time, "Activity") <= 0) [state.subject, state.talk] = [null, null];
    return;
  }
  let there: boolean;
  if (subject === "Call") {
    there = s.now.call.state === "live";
    if (there) state.call = s.now.call;
  } else if ("Thread" in subject) {
    if (talk) {
      // One that is no longer listed stays open as it was.
      const thread = s.now.threads.items.find((t) => t.id === subject.Thread);
      if (thread) [talk.title, talk.status] = [thread.title, thread.status];
      talk.update();
    }
    there = s.now.threads.state === "live";
  } else {
    const player = s.now.players.find((p) => p.id === subject.Player);
    if (player) state.player = player;
    there = player !== undefined;
  }
  if (!there) return s.show(time, null);
  const to = s.now.place(pillOf(subject));
  if (to) for (const [i, at] of state.at.entries()) at.set(time, to[i]!, QUICK, "Out");
}
/** "3m 12s", as T3 Code counts it. */
function lasted(seconds: number): string {
  const [h, m, s] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60];
  const out: string[] = [];
  if (h) out.push(`${h}h`);
  if (m) out.push(`${m}m`);
  if (s || m || !h) out.push(`${s}s`);
  return out.join(" ");
}
function glass(size: Pair): Canvas {
  const c = new Canvas(...size);
  c.fill([0, 0, ...size], RADIUS, GLASS);
  return c;
}
function cross(c: Canvas, width: number): void {
  const r: Rect = [width - CROSS - 6, 6, CROSS, CROSS];
  c.glyph("Close", r, 16, "Dim");
  c.hit(r, CROSS / 2, "Decline");
}
/** Round buttons side by side in the middle, their top at `y`. */
function buttons(c: Canvas, width: number, y: number, all: [Color, Btn, Glyph, number][]): void {
  const step = BUTTON + 10;
  const left = (width - step * all.length + step - BUTTON) / 2;
  for (const [i, [color, b, glyph, size]] of all.entries()) {
    const r: Rect = [left + i * step, y, BUTTON, BUTTON];
    c.fill(r, BUTTON / 2, color);
    c.glyph(glyph, r, size, "Bright");
    c.hit(r, BUTTON / 2, b);
  }
}
function drawTalk(talk: Talk): Canvas {
  const [width, view] = [LANE + 2 * MARGIN, talk.view()];
  const c = glass([width, HEADER + view]);
  const [label, glyph, color] = now.dress(talk.status);
  const ink: Ink = { Color: color };
  c.line([MARGIN, 3, width - 128 - CROSS, 30], talk.title, 13, "Bright");
  const status = width - 100 - CROSS;
  c.glyph(glyph, [status, 3, 16, 30], 16, ink);
  c.line([status + 21, 3, 72, 30], label, 12, ink);
  c.fill([0, HEADER - 1, width, 1], 0, HI);
  cross(c, width);
  const sight: Rect = [0, HEADER, width, view - RADIUS / 2];
  const { page } = talk;
  if (!page) {
    if (!talk.told) c.label([0, HEADER, width, view], "Loading…", 13, "Dim");
    return c;
  }
  // Its end stands at the bottom, and a short one at the top.
  const down = talk.over() - talk.up - MARGIN / 2;
  c.page([MARGIN, sight[1], LANE, sight[3]], page, down);
  c.clip(sight);
  for (const [r, path] of page.pictures) {
    const y = sight[1] + r[1] - down;
    if (y < sight[1] + sight[3] && y + r[3] > sight[1])
      c.art([MARGIN + r[0], y, r[2], r[3]], 8, path, 1);
  }
  const since = talk.working();
  if (since !== null) {
    const y = sight[1] + page.height - down;
    const text = `Working for ${lasted(Math.floor(Math.max(unixTime() - since, 0)))}`;
    c.line([MARGIN, y, LANE, 24], text, 14, "Dim");
  }
  c.clip(null);
  return c;
}
function drawCall(call: Call): Canvas {
  const { people, name } = call;
  const shown = now.heard(people, MOST);
  const more = people.length - shown.length;
  const rows = shown.length + (more > 0 ? 1 : 0);
  const foot = HEADER + rows * PERSON + 8;
  const c = glass([PEOPLE, foot + BUTTON + PAD]);
  cross(c, PEOPLE);
  c.line([PAD + 2, 5, PEOPLE - 2 * PAD - CROSS, 30], name || "Call", 13, "Bright");
  for (const [i, person] of shown.entries()) {
    const y = HEADER + i * PERSON;
    now.face(c, [PAD, y + 3, 28, 28], person);
    const ink = person.muted ? "Dim" : "Bright";
    c.line([PAD + 38, y, PEOPLE - 92, PERSON], person.name, 13, ink);
    if (person.muted) c.glyph("MicOff", [PEOPLE - PAD - 24, y, 24, PERSON], 17, "Dim");
  }
  if (more > 0) {
    const y = HEADER + (rows - 1) * PERSON;
    c.line([PAD + 38, y, PEOPLE - 62, PERSON], `and ${more} more`, 12, "Dim");
  }
  const controls = now.callControls(call);
  buttons(
    c,
    PEOPLE,
    foot,
    controls.map(([color, action, glyph, size]) => [color, { Call: action }, glyph, size]),
  );
  return c;
}
function drawPlayer(p: Player): Canvas {
  const along = now.played(p);
  const times = along !== null ? 30 : 0;
  const c = glass([PLAYER, PAD + COVER + 8 + times + BUTTON + PAD]);
  cross(c, PLAYER);
  const cover: Rect = [PAD, PAD, COVER, COVER];
  if (!p.art || !c.art(cover, 12, p.art, 1)) {
    c.fill(cover, 12, HI);
    const icon = 44;
    const at = PAD + (COVER - icon) / 2;
    c.icon([at, at, icon, icon], p.icon, 1);
  }
  const [x, top] = [PAD + COVER + 12, PAD + COVER / 2 - 22];
  const wide = PLAYER - PAD - x;
  c.line([x, top, wide, 24], p.title || p.app, 15, "Bright");
  c.line([x, top + 24, wide, 20], p.artist || p.app, 12, "Dim");
  let y = PAD + COVER + 8;
  if (along !== null) {
    const wide = PLAYER - 2 * PAD;
    c.fill([PAD, y + 3, wide, 4], 2, HI);
    c.fill([PAD, y + 3, wide * along, 4], 2, WHITE);
    c.line([PAD, y + 10, 80, 16], now.clock(p.position), 11, "Dim");
    c.tail([PLAYER - PAD - 80, y + 10, 80, 16], now.clock(p.length), 11, "Dim");
    y += times;
  }
  const controls: [Glyph, MediaAction][] = now.controls(p);
  if (p.volume) {
    controls.unshift(["Quieter", "quieter"]);
    controls.push(["Louder", "louder"]);
  }
  buttons(
    c,
    PLAYER,
    y,
    controls.map(([glyph, action]) => [HI, { Media: [p.id, action] }, glyph, 24]),
  );
  return c;
}
export function draw(d: Desktop, a: number): Spec {
  const { subject, talk, player, call, at } = d.shell.activity;
  const c = talk
    ? drawTalk(talk)
    : subject && typeof subject === "object" && "Player" in subject
      ? drawPlayer(player)
      : drawCall(call);
  const [x, down] = [at[0].value(d.now), at[1].value(d.now)];
  const up = Math.max(c.size[1] / 2 - HANG, 0);
  // It comes up out of its pill.
  const pose = Pose(taskbar.pose(d)).translateLocal(
    x * UNIT,
    (up - down) * UNIT,
    FRONT * a * UNIT,
  );
  return c.finish("activity", pose, a);
}
