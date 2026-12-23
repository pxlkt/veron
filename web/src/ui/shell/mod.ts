//! src/ui/shell/mod.rs: what the surfaces share: which panel is open, pointer
//! routing, and the per-frame update.
import { type Curls, RELAXED } from "../../avatar/figure.ts";
import { type Matrix, type Pair, type Point, Pose, clamp, toRadians, wrap } from "../geom.ts";
import { Glide, PANEL, QUICK, Tween } from "../anim.ts";
import * as chrome from "../chrome.ts";
import { ENVIRONMENTS, type Environment } from "../environment.ts";
import type { Splash } from "../splash.ts";
import { OUTPUT } from "../geom.ts";
import { Facing, type Layout } from "../layout.ts";
import { type Desktop, type Router, type Sample, type Spec, touch } from "../mod.ts";
import { PAGE_VIEW } from "../../contract.ts";
import type { Registry } from "../registry.ts";
import * as activity from "./activity.ts";
import * as camera from "./camera.ts";
import { UNIT } from "./canvas.ts";
import * as dressing from "./dressing.ts";
import * as grab from "./grab.ts";
import * as lobby from "./lobby.ts";
import * as me from "./me.ts";
import * as notifications from "./notifications.ts";
import * as now from "./now.ts";
import { Pins } from "./pins.ts";
import {
  type CallAction,
  type MediaAction,
  type Message,
  NOTHING,
  QUIET,
  type Request,
} from "./services.ts";
import * as share from "./share.ts";
import * as splash from "./splash.ts";
import * as steps from "./steps.ts";
import * as tags from "./tags.ts";
import * as taskbar from "./taskbar.ts";
import * as theater from "./theater.ts";

/** How far the surroundings darken around an open panel. */
const DIM_SKY = 0.48;
const DIM_WINDOWS = 0.55;
/** A panel rises this far as it opens. */
const PANEL_RISE = 0.06;
/** Panels float just behind the taskbar and this far above its top edge. */
const PANEL_BEHIND = 0.035;
const PANEL_GAP = 0.045;
/** A page has room for this many mockup pixels. Panels are a little over its
 *  middle, and the taskbar's place is this far below that of the desktop's. */
export const PAGE: Pair = [900, 640];
const RAISED = 0.045;
const MIDDLE = taskbar.TOP + 0.2;
/** Radians a second that the stick turns by, and how soon it does. */
const TURNS = 2.2;
const SPINS = 12;
/** The stick turns past the first of these to the side, and is at rest below
 *  the other. */
const PUSH = [0.5, 0.3] as const;
/** Holding the face button this long brings the desktop round. */
const FACE_HOLD = 0.5;
/** After a longer wait than this, in seconds, what moves goes on as from
 *  here. */
const LONGEST = 0.05;

/** Those of `Panel::ALL` in Rust that a guest has a use for come with a
 *  drawing. */
const PANELS = [
  "Launcher",
  "Keyboard",
  "Notifications",
  "Control",
  "Theater",
  "Share",
  "Leave",
  "Activity",
  "Dressing",
] as const;
export type Panel = (typeof PANELS)[number];
export type Btn =
  | { Open: Panel }
  /** Anywhere bare on the taskbar, or on a panel. */
  | "Grip"
  | { Surface: Panel }
  /** An icon on the taskbar. */
  | { Entry: number }
  | "Recenter"
  | { Answer: [number, boolean] }
  | { Tab: theater.Tab }
  /** Have theater's picker show this. */
  | { Side: theater.Side }
  | { Scene: theater.Scene }
  /** A seat of the room, by its place in the room's plan. */
  | { Seat: number }
  /** Take this along of what lies in the room, or put it back. */
  | { Item: number }
  | { TimeOfDay: theater.TimeOfDay }
  | { Size: number }
  /** Have what is on the screen louder or quieter. */
  | { Volume: number }
  | "Curve"
  | "Lights"
  | "Glow"
  /** For the player with this id. */
  | { Media: [number, MediaAction] }
  | { Call: CallAction }
  /** Show more of this, from the now bar. */
  | { Activity: activity.Part }
  | "Cinema"
  | "Exit"
  | { Lobby: lobby.Act }
  | { Camera: camera.Act }
  /** In the Dressing Room. */
  | { Dress: dressing.Act }
  | { Close: number }
  /** This small window and theater's screen trade places. */
  | { Swap: number }
  /** It goes into its icon on the taskbar. */
  | { Minimize: number }
  /** Show this window to the app that asks for one, or none. */
  | { Pick: share.What }
  | "Decline"
  /** Stop showing a window to an app, by the number of its request. */
  | { Unshare: number };
/** Whether two are the same button. */
export function same(a: Btn | null, b: Btn | null): boolean {
  if (typeof a === "string" || typeof b === "string" || !a || !b) return a === b;
  return JSON.stringify(a) === JSON.stringify(b);
}
/** Handles are held, not pressed, so they never light up. */
const lights = (b: Btn): boolean =>
  b !== "Grip" &&
  !(typeof b === "object" && ("Surface" in b || ("Camera" in b && b.Camera === "Body")));
/** Turning and facing the user move the world and everything in it; both
 *  ease. */
interface View {
  heading: Tween | null;
  center: Tween[] | null;
  /** Azimuth and tilt of the lean. */
  lean: [Tween, Tween] | null;
  /** How much the stick turns the user now, to the right, and how fast they
   *  turn from it. */
  turns: number;
  spin: number;
  /** The stick does something else until it rests. */
  latched: boolean;
  /** When the face button went down, until it has acted or come up. */
  facing: number | null;
}
export class Shell {
  /** Hears what the interface asks for. */
  services: ((request: Request) => void) | null = null;
  /** Theater is all there is: X brings its panel up without a taskbar. */
  guest = false;
  head: Matrix | null = null;
  /** How wide the page is for its height, if this is on one: there all that
   *  belongs to the taskbar is flat on it, wherever they look. */
  page: number | null = null;
  theater = new theater.Theater();
  open: Panel | null = null;
  panels = Object.fromEntries(PANELS.map((p) => [p, Tween.at()])) as Record<Panel, Tween>;
  /** 0 to 1 while a panel is open, and how much windows give way to it. */
  dim = 0;
  hush = 0;
  /** Where their hands are, unless there is only a pointer, how far the fingers
   *  of each are curled, and whether they hold no controllers. */
  hands: Sample["poses"] = [null, null];
  curls: Curls = [RELAXED, RELAXED];
  bare = false;
  /** On the page: the pointer has moved since it went down, and what is pressed
   *  only if it has not when it comes up. */
  dragged = false;
  later: Btn | null = null;
  view: View = { heading: null, center: null, lean: null, turns: 0, spin: 0, latched: false, facing: null };
  pressed = false;
  bar = new taskbar.State();
  now = new now.State();
  activity = new activity.State();
  share = new share.State();
  lobby = new lobby.State();
  /** What everyone stirs the water with, where there is a pool. */
  splash: Splash | null = null;
  /** How everyone walks, and what there is to hear of that. */
  steps = new steps.Steps();
  struck: splash.Struck[] = [];
  notifications = new notifications.Inbox();
  dressing = new dressing.State();
  camera = new camera.State();
  /** What a hand has hold of. */
  grab: grab.Grab | null = null;
  me = new me.State();
  /** How far the taskbar, with all that is attached to it, has been moved from
   *  its home in the world. */
  dock = new Glide();
  /** Whether avatars can be drawn. In tests, nobody is seen. */
  sees = false;
  pins = new Pins();
  /** What the panorama shows now: the desktop's or the theater's. */
  environment: Environment = ENVIRONMENTS[0]!;
  /** Brightness of the environment. */
  shade = 0;
  show(now: number, p: Panel | null): void {
    if (p === "Dressing" && this.open !== p) this.dressing.enter();
    if (p === "Theater" && this.open !== p) this.theater.side = "Scenes";
    this.open = p;
    this.lobby.who = null;
    for (const panel of PANELS) this.panels[panel].toggle(now, p === panel, PANEL, "Out");
  }
  /** Whether a panel has the pointer to itself: while it is open, the room
   *  behind it does not feel the lasers, wherever they are. */
  holds(): boolean {
    return this.open !== null;
  }
  progress(now: number, p: Panel): number {
    return this.panels[p].value(now);
  }
  /** How bright the surroundings are left by an open panel. */
  dimmed(): number {
    return 1 - DIM_SKY * this.dim;
  }
  /** Windows and their chrome keep this much of their opacity. */
  veil(): number {
    return 1 - this.hush;
  }
  send(request: Request): void {
    this.services?.(request);
  }
  /** Straight ahead of the taskbar's place, `y` above eye level when it is at
   *  home and leaning back by `tilt` degrees. Whatever stands here is attached
   *  to the taskbar. */
  anchor(d: Desktop, y: number, depth: number, tilt: number): Matrix {
    return this.stand(d, 0, y, depth, tilt);
  }
  /** As `anchor`, `yaw` round to the side. */
  stand(d: Desktop, yaw: number, y: number, depth: number, tilt: number): Matrix {
    if (this.page !== null) return this.flat(depth * Math.sin(yaw), y - MIDDLE);
    return d.layout.room(Pose(this.dock.at(d.now)).then(stance(yaw, y, depth, tilt)));
  }
  /** As far across and up from the middle of the page. */
  private flat(x: number, y: number): Matrix {
    const [wide, high] = PAGE.map((v) => (v * UNIT) / 2 / PAGE_VIEW) as Pair;
    const far = Math.max(wide / this.page!, high);
    return Pose(this.head!).translateLocal(x, y, -far);
  }
  /** Where a panel of `height` mockup pixels stands above the taskbar. */
  above(d: Desktop, p: Panel, height: number, tilt: number): Matrix {
    if (this.page !== null) return this.flat(0, RAISED - PANEL_RISE * (1 - this.progress(d.now, p)));
    const half = (height * UNIT * Math.cos(toRadians(tilt))) / 2;
    return this.anchor(
      d,
      taskbar.TOP + PANEL_GAP + half - PANEL_RISE * (1 - this.progress(d.now, p)),
      taskbar.DEPTH + PANEL_BEHIND,
      tilt,
    );
  }
  /** What the companion says. */
  told(message: Message): void {
    switch (message.event) {
      case "media":
        this.now.players = message.items.map((p) => ({ ...NOTHING, ...p }));
        break;
      case "call":
        this.now.call = { ...QUIET, ...message };
        break;
      case "threads":
        this.now.threads = { state: "", items: [], ...message };
        break;
      case "thread":
        this.activity.told(message);
        break;
      case "cinema":
        this.theater.cinema = { active: false, unavailable: null, ...message };
        break;
      case "share":
        this.share.ask(message);
        break;
      case "unshare":
        this.share.over(message.id);
    }
  }
}
/** A place on the upright cylinder round the world's middle, `y` above eye
 *  level, facing the middle and leaning back by `tilt` degrees. */
export function stance(yaw: number, y: number, depth: number, tilt: number): Matrix {
  const [s, c] = [Math.sin(yaw), Math.cos(yaw)];
  const [st, ct] = [Math.sin(toRadians(tilt)), Math.cos(toRadians(tilt))];
  return [
    [c, s * st, -s * ct, depth * s],
    [0, ct, st, y],
    [s, -c * st, c * ct, -depth * c],
  ];
}
export function update(r: Registry, time: number): void {
  const now_ = time / 1000;
  const d = r.desktop;
  const since = clamp(now_ - d.now, 0, LONGEST);
  d.now = now_;
  for (const event of r.events()) {
    if ("Mapped" in event) {
      const w = r.windows.get(event.Mapped);
      if (!w) continue;
      r.arrange();
      d.cues.push(["open", 1, w.transform]);
      r.command({ Focus: w.id });
    } else if ("Unmapped" in event) theater.unmapped(r, event.Unmapped);
    else {
      const [id, mode, on] = event.Requested;
      if (mode === "Fullscreen") theater.request(r, id, on);
      else {
        r.command({ Respond: [id, mode, on] });
        if (on) r.requestSize(id, ...OUTPUT);
      }
    }
  }
  const s = d.shell;
  look(s, d.layout, now_, since);
  s.me.measure(d);
  theater.update(r, since);
  dressing.update(d, since);
  camera.update(d, since);
  s.lobby.update(d, since);
  splash.update(d, since);
  steps.update(d, since);
  share.update(r);
  const open = [...r.windows.values()].map((w): [number, string] => [w.id, chrome.label(w)[0]]);
  open.sort((a, b) => a[0] - b[0]);
  d.highlights.update(now_);
  s.pins.refresh(now_, open);
  // What opens over the now bar is a small thing, as its pill is.
  s.dim = Math.max(
    0,
    ...PANELS.filter((p) => p !== "Activity").map((p) => s.progress(now_, p)),
  );
  s.hush = s.dim * DIM_WINDOWS;
  // Without a taskbar, the menu is whatever is open.
  if (s.guest && s.open === null) s.theater.menu = false;
  // The taskbar steps away in theater until X calls it back, and carries the
  // theater button while there.
  const inTheater = s.theater.active();
  s.bar.show.toggle(now_, !inTheater || s.theater.menu, PANEL, "Spring");
  s.bar.theater.toggle(now_, inTheater, QUICK, "Out");
  now.update(r);
  activity.update(d);
  s.environment = s.theater.amount(now_) > 0.5 ? s.theater.environment : d.environment;
  s.shade = s.dimmed() * s.theater.houseLights(now_);
  r.arrange();
}
/** Turn and move the world as far as it has come. */
function look({ view, head }: Shell, l: Layout, now: number, since: number): void {
  const { heading, center, lean } = view;
  if (heading) {
    l.heading = wrap(heading.value(now));
    if (heading.settled(now)) view.heading = null;
  }
  view.spin += (view.turns * TURNS - view.spin) * (1 - Math.exp(-since * SPINS));
  if (view.turns === 0 && Math.abs(view.spin) < 0.01) view.spin = 0;
  if (view.spin !== 0) {
    // The world turns the other way, round whoever looks at it.
    view.heading = null;
    l.turn(-view.spin * since, head && !center ? Pose(head).origin() : l.center);
  }
  if (center) {
    l.center = center.map((t) => t.value(now)) as Point;
    if (center.every((t) => t.settled(now))) view.center = null;
  }
  if (lean) {
    const [azimuth, tilt] = lean;
    l.lean = { azimuth: wrap(azimuth.value(now)), tilt: tilt.value(now) };
    if (azimuth.settled(now) && tilt.settled(now)) view.lean = null;
  }
}
export function surfaces(r: Registry): Spec[] {
  const d = r.desktop;
  const s = d.shell;
  const out: Spec[] = [];
  if (s.bar.show.value(d.now) > 0) {
    if (!s.guest) out.push(taskbar.draw(r));
    out.push(...now.draw(d));
  }
  for (const [p, draw] of [
    ["Theater", (a) => theater.draw(r, a)],
    ["Share", (a) => share.draw(r, a)],
    ["Leave", (a) => lobby.ask(d, a)],
    ["Activity", (a) => activity.draw(d, a)],
    ["Dressing", (a) => dressing.draw(d, a)],
  ] as [Panel, (a: number) => Spec][]) {
    const a = s.progress(d.now, p);
    if (a <= 0) continue;
    const spec = draw(a);
    // Beneath its buttons, the whole panel is a handle.
    spec.regions.unshift({ rect: [0, 0, 1, 1], radius: 0, action: { Surface: p } });
    // On its way out it is no longer in the way.
    if (s.open !== p) {
      spec.regions = [];
      spec.solid = false;
    }
    out.push(spec);
  }
  const toast = notifications.toast(d);
  if (toast) out.push(toast);
  theater.extras(r, out);
  tags.draw(d, out);
  const window = camera.draw(d);
  if (window) out.push(window);
  // Glass lights one region: the brightest lit target on the surface.
  const lit = d.highlights.lit(d.now);
  for (const spec of out) {
    for (const [b, amount] of lit) {
      const region = spec.regions.find((region) => same(region.action, b));
      if (!region) continue;
      spec.highlight = { rect: region.rect, radius: region.radius, amount };
      break;
    }
  }
  out.push(...camera.extras(d));
  return out;
}
export function click(r: Registry, b: Btn): void {
  const now = r.desktop.now;
  const [focused, head] = [r.focused(), aside(r.desktop)];
  r.desktop.highlights.press(b, now);
  const s = r.desktop.shell;
  if (b === "Recenter") recenter(r.desktop);
  else if (b === "Exit") {
    if (s.lobby.guest()) s.show(now, "Leave");
    else theater.exit(r);
  }
  else if (b === "Curve" || b === "Lights" || b === "Glow")
    s.theater.click(now, b, head);
  else if (b === "Cinema") {
    if (s.theater.cinema.unavailable === null) s.send({ cinema: !s.theater.cinema.active });
  } else if (b === "Decline") s.show(now, null);
  else if (b === "Grip") return;
  else if ("Open" in b) s.show(now, s.open === b.Open ? null : b.Open);
  else if ("Entry" in b) {
    const entry = s.pins.entries[b.Entry];
    if (!entry) return;
    const press = taskbar.pressOf(entry, focused, (id) => r.windows.get(id)?.minimized ?? false);
    const ids = "Show" in press ? press.Show : press.Minimize;
    // In theater its windows come down beside the screen, or go from there.
    // What is on the screen stays on it.
    if (s.theater.active()) {
      if ("Show" in press || !theater.putAway(r, ids)) theater.pull(r, ids);
    }
    else if ("Show" in press) {
      for (const id of ids) r.minimize(id, false);
      r.command({ Focus: ids[0]! });
    } else for (const id of ids) r.minimize(id, true);
  } else if ("Answer" in b) theater.answer(r, ...b.Answer);
  else if ("Lobby" in b) {
    const act = b.Lobby;
    if (act === "Leave") s.send({ lobby: "leave" });
    // Without a taskbar, the panel is the way on.
    else if (act === "Stay") s.show(now, s.guest ? "Theater" : null);
    else if (act === "Exit") {
      s.send({ lobby: "leave" });
      theater.exit(r);
    }
    else if (act === "Mic") s.send({ lobby: "mic" });
    else if (typeof act === "object" && "Type" in act) s.send({ lobby: "join" });
    else s.lobby.click(act);
  }
  else if ("Camera" in b) camera.click(r.desktop, b.Camera);
  else if ("Dress" in b) dressing.click(r.desktop, b.Dress);
  // Together they sit in a room.
  else if ("Scene" in b && "Ambient" in b.Scene && s.lobby.guest()) return;
  // The host has the seats, and says whether this one is free.
  // Back into their own, the host need not be asked.
  else if ("Seat" in b && s.lobby.guest() && b.Seat !== s.theater.seat[0].seat)
    s.send({ lobby: { seat: b.Seat } });
  else if ("Side" in b || "Tab" in b || "Scene" in b || "TimeOfDay" in b || "Seat" in b || "Item" in b || "Size" in b || "Volume" in b)
    s.theater.click(now, b, head);
  else if ("Media" in b) s.send({ media: { id: b.Media[0], action: b.Media[1] } });
  else if ("Call" in b) s.send({ call: b.Call });
  else if ("Activity" in b) activity.press(s, now, b.Activity);
  else if ("Pick" in b) share.pick(r, b.Pick);
  else if ("Unshare" in b) share.stop(s, b.Unshare);
  else if ("Close" in b) r.command({ Close: b.Close });
  else if ("Swap" in b) theater.swap(r, b.Swap);
  else if ("Minimize" in b) theater.putAway(r, [b.Minimize]);
}
/** What the clocks go by: Unix time, and whether they count to 12, as the
 *  user's language does. */
export const time = {
  seconds: () => Date.now() / 1000,
  twelve: new Intl.DateTimeFormat(undefined, { timeStyle: "short" }).resolvedOptions().hour12,
};
export function unixTime(): number {
  return time.seconds();
}
export function clockTime(): string {
  const now = new Date(time.seconds() * 1000);
  const [h, m] = [now.getHours(), `${now.getMinutes()}`.padStart(2, "0")];
  if (time.twelve) return `${h % 12 || 12}:${m} ${h < 12 ? "AM" : "PM"}`;
  return `${`${h}`.padStart(2, "0")}:${m}`;
}
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
/** `local_time("%a %e %b")` in Rust. */
export function localDate(): string {
  const now = new Date(time.seconds() * 1000);
  // GLib pads the day with a space as wide as a figure.
  const day = `${now.getDate()}`.padStart(2, "\u{2007}");
  return `${DAYS[now.getDay()]} ${day} ${MONTHS[now.getMonth()]}`;
}
/** Where the user's head is from the center point, or from where that is
 *  going. */
export function aside(d: Desktop): Point {
  const { view, head } = d.shell;
  if (!head) return [0, 0, 0];
  const center = view.center?.map((t) => t.target()) ?? d.layout.center;
  return Pose(head)
    .origin()
    .map((v, i) => v - center[i]!) as Point;
}
/** Face me: glide the world round to stand around the user: upright ahead of
 *  a level gaze, and leaning back for one lying back. */
function recenter(d: Desktop): void {
  const to = d.shell.head && Facing.toward(d.shell.head);
  if (!to) return;
  const [now, l] = [d.now, d.layout];
  const glide = (from: number, to: number) => {
    const t = Tween.at(from);
    t.set(now, to, PANEL, "InOut");
    return t;
  };
  const turn = (from: number, to: number) => glide(from, from + wrap(to - from));
  const { view } = d.shell;
  view.center = l.center.map((from, i) => glide(from, to.center[i]!));
  view.heading = turn(l.heading, to.heading);
  // An upright desktop has no lean axis to turn: it takes the new one.
  const azimuth =
    l.lean.tilt === 0 ? Tween.at(to.lean.azimuth) : turn(l.lean.azimuth, to.lean.azimuth);
  view.lean = [azimuth, glide(l.lean.tilt, to.lean.tilt)];
  d.shell.theater.face(now);
  grab.gather(d.shell, now);
}
/** The same at once, for whoever sits down: the way they face is ahead from then
 *  on, and all that stands round them turns as one. It leans as it did. */
export function turn(d: Desktop, to: Facing): void {
  const { layout: l } = d;
  const { view } = d.shell;
  const by = wrap(to.heading - l.heading);
  view.center = view.heading = view.lean = null;
  [l.center, l.heading] = [to.center, to.heading];
  l.lean.azimuth = wrap(l.lean.azimuth + by);
}
/** Have the taskbar, before whoever calls it and wherever they look. */
export function call(d: Desktop): void {
  const { shell: s, now, layout } = d;
  if (s.theater.menu) return;
  s.theater.menu = true;
  const to = s.head && Facing.toward(s.head);
  if (!to) return;
  grab.bring(s, now, Pose(to.frame()).within(layout.frame()));
}
/** Face buttons and the stick, which act wherever the lasers point. */
export function shortcuts(router: Router, r: Registry, sample: Sample): void {
  const d = r.desktop;
  const [now, s] = [d.now, d.shell];
  const { view } = s;
  // Y, held: face me. It acts once per hold. A tap sits down or stands up.
  if (sample.face && !router.last.face) view.facing = now;
  else if (!sample.face) {
    if (view.facing !== null && s.theater.roams())
      s.theater.sitOrStand(d, (b) => click(r, b));
    view.facing = null;
  }
  if (sample.jump && !router.last.jump && s.theater.roams())
    s.theater.jump(now, s.head, () => d.layout.stands());
  const [left] = sample.poses;
  if (view.facing !== null && now - view.facing >= FACE_HOLD) {
    view.facing = null;
    click(r, "Recenter");
    if (left) d.cues.push(["press", 0, left]);
  }
  const [x, y] = sample.scroll;
  // Lists go down as the stick does.
  const down = -y;
  if (Math.abs(x) < PUSH[1]) view.latched = false;
  // In the Dressing Room it scrolls what there is to wear, and turns who wears
  // it.
  if (s.open === "Dressing") {
    s.dressing.stick(now, [x, down]);
    view.latched ||= Math.abs(x) >= PUSH[1];
  }
  const up = s.open === "Activity" && Math.abs(y) > Math.abs(x);
  s.activity.stick(now, up ? down : 0);
  // A scroll that drifts sideways is not a turn.
  const begins = Math.abs(x) > PUSH[0] && Math.abs(x) > Math.abs(y);
  const turns = Math.abs(x) > PUSH[1] && !view.latched && (begins || view.turns !== 0);
  const far = clamp((Math.abs(x) - PUSH[1]) / (1 - PUSH[1]), 0, 1);
  view.turns = turns ? Math.sign(x) * far ** 1.5 : 0;
  if (sample.taskbar && !router.last.taskbar && s.theater.active()) {
    if (left) d.cues.push(["press", 0, left]);
    if (s.theater.menu) {
      s.theater.menu = false;
      s.show(now, null);
    } else {
      call(d);
      if (s.guest) s.show(now, "Theater");
    }
  }
}
/** Pointer input on shell surfaces. `clients` is how far each laser goes
 *  before it meets a window. */
export function route(
  router: Router,
  r: Registry,
  sample: Sample,
  clients: [number, number],
): void {
  const d = r.desktop;
  const [now, s] = [d.now, d.shell];
  // Whatever is in the hand takes the pointer until it is let go.
  if (grab.hold(d, sample)) return;
  if (s.pressed) {
    s.pressed = sample.clicks.includes(true);
    if (s.pressed) return;
    if (s.later && !s.dragged) click(r, s.later);
    s.later = null;
    return;
  }
  const grip = [0, 1].find((i) => sample.grips[i] && !router.last.grips[i]);
  const hand = grip ?? router.hand();
  const ray = sample.poses[hand];
  if (!ray) return;
  // The first thing the laser meets has the pointer, whatever is behind.
  const met = touch(d.frame, ray);
  const down = sample.clicks[hand] && !router.last.clicks[hand];
  if (!met || met.distance >= clients[hand]!) {
    // A press beside a panel closes it, and does no more.
    if (down && s.open !== null) {
      s.show(now, null);
      s.pressed = true;
    }
    return;
  }
  const { action: b, spec } = met;
  // A surface with nothing to press there: it stops the laser, and what is
  // behind it is not pressed through it.
  if (!b) return;
  if (lights(b)) d.highlights.hover = b;
  // On the page it is held by what it is pressed with.
  const held = s.page !== null && !!down && same(b, { Camera: "Body" });
  const handle = grip !== undefined || held ? grab.handleOf(spec.key) : null;
  if (handle) {
    grab.take(d, handle, hand, ray, met.distance);
    s.pressed = held;
  }
  if (!down || handle) return;
  if (lights(b)) d.cues.push(["press", hand, spec.pose]);
  s.pressed = true;
  // What is worn is on a list that is dragged along, too.
  if (s.page !== null && typeof b === "object" && "Dress" in b) s.later = b;
  else click(r, b);
}
