//! The page: runs the interface with the renderer and gives them a film. All
//! that a press does goes through `click` of src/ui/shell/mod.ts.
import mono from "../../../assets/gsc.woff2?url";
import italic from "../../../assets/gsc-italic.woff2?url";
import flex from "../../../assets/gsf.woff2?url";
import { Ambience } from "./ambience.ts";
import { Avatar } from "../avatar/mod.ts";
import { Album } from "../avatar/photo.ts";
import type { Frame } from "../contract.ts";
import { createRenderer } from "../render/index.ts";
import { Clock } from "../ui/environment.ts";
import { type Pair, clamp, hit } from "../ui/geom.ts";
import * as icons from "../ui/icons.ts";
import { HOME, HOME_RISE, around } from "../ui/layout.ts";
import { Router, type Sample, prepare, touch } from "../ui/mod.ts";
import * as pango from "../ui/pango.ts";
import { Registry, placement } from "../ui/registry.ts";
import * as dressing from "../ui/shell/dressing.ts";
import { finder } from "../ui/shell/camera.ts";
import * as grab from "../ui/shell/grab.ts";
import { body, people, worn } from "../ui/shell/lobby.ts";
import * as shell from "../ui/shell/mod.ts";
import * as splash from "../ui/shell/splash.ts";
import * as theater from "../ui/shell/theater.ts";
import { APP, Clip, type Film, Pattern, act, player } from "./film.ts";
import { type Hands, Headset, Page, Steps } from "./hands.ts";
import { Lobby } from "./lobby.ts";
import { Stream } from "./stream.ts";
import * as wardrobe from "./wardrobe.ts";
import { ABOUT, type About, codeIn, link } from "./wire.ts";
import "./style.css";

/** The film's window opens within this many pixels. */
const WINDOW: Pair = [1280, 720];
/** Where the name they last joined with is kept. */
const NAME = "name";
const VOLUME = "volume";
/** After a longer wait than this, in seconds, a frame goes on as from here. */
const LONGEST = 0.1;
/** Radians that each pixel of the wheel turns us by in the Dressing Room. */
const ROLL = 0.005;
/** Meters that each takes the camera nearer by while it is held. */
const PULL = 0.001;
/** Photos are this large. */
const PHOTO: Pair = [2560, 1440];

const find = <T extends Element>(what: string) => document.querySelector<T>(what)!;
const canvas = find<HTMLCanvasElement>("canvas");
const start = find<HTMLElement>("#start");
const file = find<HTMLInputElement>("#file");
const code = find<HTMLFormElement>("#code");
const words = [...code.querySelectorAll("input")];
const join = find<HTMLFormElement>("#join");
const name = find<HTMLInputElement>("#name");
const password = find<HTMLInputElement>("#password");
const menu = find<HTMLButtonElement>("#menu");
const said = find<HTMLOutputElement>("output");
const enter = find<HTMLButtonElement>("#enter");
const folder = find<HTMLInputElement>("#folder");

const renderer = createRenderer(canvas);
export const r = new Registry((r) => {
  for (const w of r.windows.values()) {
    w.transform = r.desktop.layout.room(around(0, HOME_RISE, HOME));
    [w.scale, w.opacity, w.curve, w.order] = [1, 1, 0, "Window"];
  }
});
const d = r.desktop;
const s = d.shell;
const router = new Router();
const page = new Page(canvas);
const steps = new Steps();
const clock = new Clock();
const ambience = new Ambience();
/** They are who they were the last time. */
const recalled = wardrobe.recall(s.dressing.closet);
/** The mouse is the room's while nothing on the page wants it. */
let aims = false;
let film: Film | null = null;
/** As large as the film's window may be. */
let room: Pair = WINDOW;
let lobby: Lobby | null = null;
/** Whether this page is a lobby's, and is only there for it. */
let about: About | null = null;
/** The film's window. */
let id: number | null = null;
let headset: Headset | null = null;
/** The view is another than it was, so the world comes round to it. */
let moved = false;
let last = 0;
/** What was last told of the film. */
let known = "";

s.guest = true;
s.theater.volume = clamp(Math.round(Number(localStorage.getItem(VOLUME) ?? 100) / 10) || 0, 0, 10);
s.sees = true;
s.dressing.album = new Album((...shot) => renderer.photograph(...shot));
s.told({ event: "cinema", unavailable: "" });
s.services = (request) => {
  if ("media" in request && film) act(film, request.media.action);
  if ("volume" in request) {
    localStorage.setItem(VOLUME, `${request.volume}`);
    if (film) film.loud = request.volume / 100;
  }
  if ("avatar" in request) choose();
  if (!("lobby" in request)) return;
  if (request.lobby === "leave") lobby?.leave();
  else if (request.lobby === "join") void toCode();
  else if (request.lobby === "mic") lobby?.mute(!s.lobby.muted);
  else lobby?.sit(request.lobby.seat);
};
/** As large as goes in `room`. */
function fit([w, h]: Pair, room: Pair): Pair {
  const scale = Math.min(room[0] / w, room[1] / h);
  return [Math.round(w * scale), Math.round(h * scale)];
}
function show(next: Film): number {
  away();
  film = next;
  film.loud = s.theater.volume / 10;
  id = r.open(APP, film.title, fit(film.size, (room = WINDOW)));
  return id;
}
/** The film is over, and its window closes. */
function away(): void {
  film?.close();
  if (id !== null) r.remove(id);
  [film, id] = [null, null];
}
function play(next: Film): void {
  const id = show(next);
  next.playing = true;
  fullscreen(id);
}
/** Have them choose an avatar's folder. A finger counts as a press only once it
 *  is let go. */
function choose(): void {
  if (navigator.userActivation?.isActive !== false) folder.click();
  else window.addEventListener("pointerup", () => folder.click(), { once: true });
}
/** Go where one says which lobby to join. */
async function toCode(): Promise<void> {
  await headset?.session.end();
  theater.exit(r);
  words[0]!.focus();
}
/** Into the lobby this page is of. */
function enterLobby(): void {
  said.value = "";
  // A press lets it make sound.
  const context = new AudioContext({ sampleRate: 48000 });
  void context.resume();
  const next = new Lobby(d, context, name.value, password.value, {
    welcome: () => {
      lobby = next;
      // Nobody has to be asked whether they mean it.
      theater.answer(r, show(next.film), true);
    },
    over: (why) => {
      void context.close();
      said.value = why;
      waiting(false);
      if (lobby !== next) return;
      lobby = null;
      page.reset();
      // Why it is over, and the way back in, are on the page.
      void headset?.session.end();
      theater.exit(r);
      away();
    },
  });
}
function waiting(on: boolean): void {
  find<HTMLButtonElement>("#join button").disabled = on;
}
function fullscreen(id: number): void {
  r.emit({ Requested: [id, "Fullscreen", true] });
}
/** The page's pointer let go of the room, and turned nothing. */
const released = (now: Sample, before: Sample) =>
  before.clicks[1] && !now.clicks[1] && !page.dragged && !page.still;
/** A press on the film itself, which is its window's. */
function press(sample: Sample, before: Sample): void {
  const hand = router.hand();
  const ray = sample.poses[hand];
  // It counts once let go, or it might have been to look round.
  const down = headset ? sample.clicks[hand] && !before.clicks[hand] : released(sample, before);
  if (!ray || !down || s.pressed) return;
  if (aims && !page.locked() && !headset) page.lock();
  if (lobby) return;
  if (!film || id === null || !r.reachable(id)) return;
  const at = hit(placement(r.windows.get(id)!), ray)?.[0] ?? Infinity;
  if (at >= (touch(d.frame, ray)?.distance ?? Infinity)) return;
  if (s.theater.active()) act(film, "toggle");
  else fullscreen(id);
}
function obey(): void {
  for (const command of r.commands.splice(0)) {
    if ("Size" in command && film) {
      const [, ...size] = command.Size;
      room = size;
    }
  }
  // A lobby's host may show something of another shape.
  if (film && id !== null) r.resize(id, fit(film.size, room));
}
/** The room is as its host has it, and we sit where they say. */
function attend(room: theater.Hosted, now: number): void {
  // On the page they sit straight.
  const head = headset ? shell.aside(d) : ([0, 0, 0] as [number, number, number]);
  s.theater.follow(now, room, head);
  const seat = s.lobby.members.find((p) => p.id === s.lobby.own)?.seat;
  if (seat === undefined || seat === s.theater.seat[0].seat) return;
  s.theater.click(now, { Seat: seat }, head);
}
function tell(): void {
  const items = film && !lobby ? [player(film, s.theater.active())] : [];
  const now = JSON.stringify(items);
  if (now !== known) s.told({ event: "media", items });
  known = now;
}
/** The wheel: down the Dressing Room's list, or us round. */
function roll([x, y]: Pair): void {
  if (y) grab.push(d, -y * PULL);
  if (s.open !== "Dressing") return;
  if (y) s.dressing.down(d.now, y);
  if (x) s.dressing.turn(x * ROLL);
}
/** A finger or the mouse, across a panel: along with its list, or round with who
 *  is in the mirror. */
function drag([x, y]: Pair): void {
  if (s.open !== "Dressing") return;
  const [wide, high] = shell.PAGE;
  const scale = Math.max(wide / innerWidth, high / innerHeight);
  if (Math.abs(y) > Math.abs(x)) s.dressing.down(d.now, -y * scale);
  else if (x) s.dressing.turn(x * ROLL);
}
/** Hands without controllers have no X: the left one pinches where there is
 *  nothing instead, while there is nothing to press. */
let called = false;
function calls(sample: Sample, before: Sample): Sample {
  const [ray] = sample.poses;
  const [pinch, was] = [sample.clicks[0], before.clicks[0] || called];
  const free = s.theater.watching() && s.open === null && ray && !touch(d.frame, ray);
  const now = pinch && !was && free;
  called = pinch && (called || !!now);
  if (!called) return sample;
  return { ...sample, taskbar: !!now, clicks: [false, sample.clicks[1]] };
}
/** Have the mouse turn the head in theater, but not while there is something to
 *  press. */
function aim(): void {
  // The camera's buttons want a pointer.
  const free = s.open === null && s.theater.prompt === null && !s.camera.open();
  const now = headset === null && s.theater.watching() && free;
  if (now === aims) return;
  aims = now;
  if (now) page.lock();
  else page.free();
}
function step(time: number, since: number, { head, sample, curls, hands, bare }: Hands): void {
  if (head) s.head = head;
  [s.hands, s.curls, s.bare] = [hands, curls, bare];
  s.dragged = page.dragged;
  s.page = headset ? null : innerWidth / innerHeight;
  if (moved && head) {
    moved = false;
    shell.click(r, "Recenter");
  }
  const before = router.last;
  if (bare) sample = calls(sample, before);
  router.deliver(r, sample);
  roll(page.wheel());
  drag(page.pull());
  press(sample, before);
  tell();
  if (lobby?.room) attend(lobby.room, time / 1000);
  else s.theater.plays = film?.playing ?? false;
  shell.update(r, time);
  // They left by the theater's own button.
  if (lobby && !s.theater.active()) lobby.leave();
  obey();
  const own = body(d);
  s.me.update(d, own, since);
  lobby?.update(time, own);
  ambience.tell(s.theater.ambience(d.now));
  for (const struck of splash.sound(d)) ambience.strike(struck);
  prepare(r);
  for (const [cue, hand] of d.cues.splice(0)) headset?.feel(cue, hand);
  const on = s.theater.active();
  start.hidden = about !== null || on || s.theater.prompt !== null;
  join.hidden = about === null || lobby !== null;
  menu.hidden = !on || headset !== null;
  s.dressing.adds = headset === null;
  aim();
  page.still = s.pressed;
  canvas.style.cursor = d.highlights.hover ? "pointer" : "";
}
function frame(): Frame {
  const w = id === null ? undefined : r.windows.get(id);
  const picture = film?.picture() ?? null;
  return {
    sky: clock.sky(d, picture !== null),
    screen: w && w.opacity > 0 ? { picture, place: placement(w), alpha: w.opacity } : null,
    surfaces: d.frame.map((spec) => ({
      ...spec,
      place: {
        pose: spec.pose,
        size: spec.size.map((v) => v * spec.scale) as Pair,
        curve: 0,
      },
      // All of them are the shell's.
      order: 0,
      word: spec.order === "Word",
    })),
    // On the page they would start in the eye.
    people: people(d),
    worn: worn(d),
    splash: s.splash,
    own: s.me.person(d),
    controllers: s.me.held(d, s.hands),
    mirror: dressing.mirror(d),
    finder: finder(d),
    beams: headset ? d.beams.flatMap((b) => (b ? [{ ray: b[0], length: b[1] }] : [])) : [],
  };
}
function tick(time: number, xr?: XRFrame): void {
  // The page's own frames stop while a headset has its.
  if (headset && !xr) return;
  if (headset) headset.session.requestAnimationFrame(tick);
  else requestAnimationFrame(tick);
  const dt = Math.min((time - last) / 1000, LONGEST);
  last = time;
  // What the sticks and the arrows are for now, if not to look round.
  const taken = s.open === "Dressing" || (s.camera.flies() && !s.holds());
  const hands = headset && xr ? headset.read(xr) : page.read(dt, s.theater.menu, taken);
  step(time, dt, hands);
  const { walk } = s.theater.seat[0];
  const speed = walk && !walk.jumps() && !s.theater.menu ? walk.speed() : 0;
  // Only the picture moves with it, not they themselves.
  const seen = frame();
  renderer.render(seen, headset ? s.head! : steps.move(s.head!, speed, dt));
  if (!s.camera.request) return;
  s.camera.request = false;
  if (seen.finder) void keep(renderer.film(seen, seen.finder, PHOTO)).catch(console.error);
}
/** A photo goes where downloads do, and to the clipboard if that may be. */
async function keep(photo: OffscreenCanvas): Promise<void> {
  const blob = await photo.convertToBlob({ type: "image/png" });
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  const [now, two] = [new Date(), (n: number) => `${n}`.padStart(2, "0")];
  const day = [now.getFullYear(), two(now.getMonth() + 1), two(now.getDate())].join("-");
  const at = [now.getHours(), now.getMinutes(), now.getSeconds()].map(two).join("-");
  link.download = `Photo ${day} ${at}.png`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  await navigator.clipboard?.write([new ClipboardItem({ "image/png": blob })]).catch(() => {});
}
async function present(): Promise<void> {
  const session = await navigator.xr!.requestSession("immersive-vr", {
    requiredFeatures: ["local-floor"],
    optionalFeatures: ["layers", "hand-tracking"],
  });
  session.addEventListener("end", () => {
    headset = null;
    moved = true;
    enter.hidden = false;
    page.reset();
    void renderer.present(null);
    requestAnimationFrame(tick);
  });
  try {
    headset = await Headset.of(session);
    moved = true;
    enter.hidden = true;
    // Before the renderer's, so that it draws what this frame says.
    session.requestAnimationFrame(tick);
    await renderer.present(session);
  } catch (error) {
    await session.end();
    throw error;
  }
}
function resize(): void {
  renderer.resize(innerWidth, innerHeight, devicePixelRatio);
}
find("#open").addEventListener("click", () => file.click());
file.addEventListener("change", async () => {
  const [chosen] = file.files ?? [];
  if (!chosen) return;
  // The same one may be chosen again.
  file.value = "";
  said.value = "";
  try {
    play(await Clip.open(chosen));
  } catch (error) {
    console.error(error);
    said.value = `${chosen.name} does not play here`;
  }
});
folder.addEventListener("change", async () => {
  const files = [...(folder.files ?? [])];
  folder.value = "";
  if (!files.length) return;
  said.value = "";
  try {
    await recalled;
    const avatar = await Avatar.open(files);
    const instead = dressing.add(d, avatar);
    // One that does not fit in the browser is still there until the page goes.
    wardrobe.keep(avatar, instead).catch(console.error);
    shell.call(d);
    s.show(d.now, "Dressing");
  } catch (error) {
    console.error(error);
    said.value = `Not an avatar: ${(error as Error).message}`;
  }
});
menu.addEventListener("click", () => {
  page.tap("KeyX");
  // The keys are the page's again.
  menu.blur();
});
/** One box for each word: space goes on to the next. A lobby under a domain of
 *  the host's own is typed in the first. */
const dotted = (text: string) => text.includes(".");
for (const [i, box] of words.entries()) {
  const to = (i: number) => words[Math.min(Math.max(i, 0), words.length - 1)]!.focus();
  box.addEventListener("keydown", (e) => {
    if (e.key === "Backspace" && !box.value) to(i - 1);
    else if (e.key === " " || (e.key === "-" && !dotted(box.value))) {
      if (box.value) to(i + 1);
    } else return;
    e.preventDefault();
  });
  box.addEventListener("input", () => {
    // Touch keyboards say what was typed only here.
    const [typed = "", ...more] = box.value.toLowerCase().split(dotted(box.value) ? " " : /[ -]/);
    box.value = typed;
    need();
    if (more.length && typed) to(i + 1);
  });
  box.addEventListener("paste", (e) => {
    const pasted = codeIn(e.clipboardData?.getData("text") ?? "");
    if (!pasted) return;
    const parts = dotted(pasted) ? [pasted] : pasted.split("-");
    if (parts.length < 2 && !dotted(pasted)) return;
    e.preventDefault();
    for (const [i, word] of words.entries())
      word.value = i < words.length - 1 ? (parts[i] ?? "") : parts.slice(i).join("-");
    need();
    to(dotted(pasted) ? 0 : parts.length);
  });
}
/** Codes have three words or four. */
function need(): void {
  const own = words.some((w) => dotted(w.value));
  for (const word of words.slice(1, 3)) word.required = !own;
}
code.addEventListener("submit", (e) => {
  e.preventDefault();
  const typed = codeIn(words.map((w) => w.value.trim()).filter(Boolean).join("-"));
  if (typed) location.assign(link(typed));
});
join.addEventListener("submit", (e) => {
  e.preventDefault();
  localStorage.setItem(NAME, name.value);
  waiting(true);
  void recalled.then(enterLobby);
});
find("#pattern").addEventListener("click", () => play(new Pattern()));
enter.addEventListener("click", () => void present().catch(console.error));
window.addEventListener("keydown", (e) => {
  if (e.code === "Space" && !e.repeat && e.target === document.body && film && !lobby && !s.theater.roams()) act(film, "toggle");
});
window.addEventListener("resize", resize);

const previews = import.meta.glob<string>("../../generated/ui/previews/*.png", {
  eager: true,
  query: "?url",
  import: "default",
});
const icon = (path: string) => path.slice(path.lastIndexOf("/") + 1, -".png".length);
icons.use(
  new icons.Files(
    {},
    Object.fromEntries(Object.entries(previews).map(([p, at]) => [icon(p), at])),
    (name) => s.dressing.album.picture(name),
  ),
);
resize();
/** Whose lobby this page is of, if it came from one. */
async function ask(): Promise<About | null> {
  const answer = await fetch(ABOUT).catch(() => null);
  if (!answer?.ok || !answer.headers.get("content-type")?.includes("json")) return null;
  return answer.json();
}
about = await ask();
if (about) {
  find("#join h1").textContent = `${about.host}’s lobby`;
  document.title = `${about.host}’s lobby`;
  name.value = localStorage.getItem(NAME) ?? "";
  password.hidden = !about.password;
  password.required = about.password;
  if (!(await Stream.supported())) {
    said.value = "This browser cannot show the film. Try Chrome or Edge.";
    waiting(true);
  }
}
enter.hidden = !(await navigator.xr?.isSessionSupported("immersive-vr").catch(() => false));
await Promise.all([pango.load(flex, mono, italic), renderer.prepare(s.theater.room)]);
requestAnimationFrame(tick);
