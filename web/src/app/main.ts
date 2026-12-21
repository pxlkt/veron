//! The page: runs the interface with the renderer and gives them a film. All
//! that a press does goes through `click` of src/ui/shell/mod.ts.
import code from "../../../assets/gsc.woff2?url";
import italic from "../../../assets/gsc-italic.woff2?url";
import flex from "../../../assets/gsf.woff2?url";
import type { Frame } from "../contract.ts";
import { createRenderer } from "../render/index.ts";
import { Clock } from "../ui/environment.ts";
import { type Matrix, type Pair, hit } from "../ui/geom.ts";
import * as icons from "../ui/icons.ts";
import { HOME, HOME_RISE, around } from "../ui/layout.ts";
import { Router, type Sample, prepare, touch } from "../ui/mod.ts";
import * as pango from "../ui/pango.ts";
import { Registry, placement } from "../ui/registry.ts";
import * as shell from "../ui/shell/mod.ts";
import { APP, Clip, type Film, Pattern, act, player } from "./film.ts";
import { type Hands, Headset, Page } from "./hands.ts";
import "./style.css";

/** The film's window opens within this many pixels. */
const WINDOW: Pair = [1280, 720];
/** After a longer wait than this, in seconds, a frame goes on as from here. */
const LONGEST = 0.1;

const find = <T extends Element>(what: string) => document.querySelector<T>(what)!;
const canvas = find<HTMLCanvasElement>("canvas");
const start = find<HTMLElement>("#start");
const file = find<HTMLInputElement>("input");
const said = find<HTMLOutputElement>("output");
const enter = find<HTMLButtonElement>("#enter");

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
const clock = new Clock();
let film: Film | null = null;
/** The film's window. */
let id: number | null = null;
let headset: Headset | null = null;
/** The view is another than it was, so the world comes round to it. */
let moved = false;
let last = 0;
/** What was last told of the film. */
let known = "";

s.guest = true;
s.told({ event: "cinema", unavailable: "" });
s.services = (request) => {
  if ("media" in request && film) act(film, request.media.action);
};
/** As large as goes in `room`. */
function fit([w, h]: Pair, room: Pair): Pair {
  const scale = Math.min(room[0] / w, room[1] / h);
  return [Math.round(w * scale), Math.round(h * scale)];
}
function show(next: Film): void {
  film?.close();
  if (id !== null) r.remove(id);
  film = next;
  id = r.open(APP, film.title, fit(film.size, WINDOW));
  film.playing = true;
  fullscreen(id);
}
function fullscreen(id: number): void {
  r.emit({ Requested: [id, "Fullscreen", true] });
}
/** A press on the film itself, which is its window's. */
function press(sample: Sample, before: Sample): void {
  const hand = router.hand();
  const ray = sample.poses[hand];
  if (!ray || !sample.clicks[hand] || before.clicks[hand] || s.pressed) return;
  if (!film || id === null || !r.reachable(id)) return;
  const at = hit(placement(r.windows.get(id)!), ray)?.[0] ?? Infinity;
  if (at >= (touch(d.frame, ray)?.distance ?? Infinity)) return;
  if (s.theater.active()) act(film, "toggle");
  else fullscreen(id);
}
function obey(): void {
  for (const command of r.commands.splice(0)) {
    if ("Size" in command && film) {
      const [id, ...room] = command.Size;
      r.resize(id, fit(film.size, room));
    }
  }
}
function tell(): void {
  const items = film ? [player(film, s.theater.active())] : [];
  const now = JSON.stringify(items);
  if (now !== known) s.told({ event: "media", items });
  known = now;
}
function step(time: number, { head, sample }: Hands): void {
  if (head) s.head = head;
  if (moved && head) {
    moved = false;
    shell.click(r, "Recenter");
  }
  const before = router.last;
  router.deliver(r, sample);
  press(sample, before);
  tell();
  shell.update(r, time);
  obey();
  prepare(r);
  for (const [cue, hand] of d.cues.splice(0)) headset?.feel(cue, hand);
  start.hidden = s.theater.active() || s.theater.prompt !== null;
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
      place: { pose: spec.pose, size: spec.size, curve: 0 },
      // All of them are the shell's.
      order: 0,
    })),
    // On the page they would start in the eye.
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
  const hands = headset && xr ? headset.read(xr) : page.read(time / 1000, dt);
  step(time, hands);
  page.look(d.now, s.theater.active() && s.theater.menu);
  renderer.render(frame(), s.head as Matrix);
}
async function present(): Promise<void> {
  const session = await navigator.xr!.requestSession("immersive-vr", {
    requiredFeatures: ["local-floor"],
    optionalFeatures: ["layers"],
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
    show(await Clip.open(chosen));
  } catch (error) {
    console.error(error);
    said.value = `${chosen.name} does not play here`;
  }
});
find("#pattern").addEventListener("click", () => show(new Pattern()));
enter.addEventListener("click", () => void present().catch(console.error));
window.addEventListener("keydown", (e) => {
  if (e.code === "Space" && !e.repeat && e.target === document.body && film) act(film, "toggle");
});
window.addEventListener("resize", resize);

const previews = import.meta.glob<string>("../../generated/ui/previews/*.png", {
  eager: true,
  query: "?url",
  import: "default",
});
const name = (path: string) => path.slice(path.lastIndexOf("/") + 1, -".png".length);
icons.use(
  new icons.Files({}, Object.fromEntries(Object.entries(previews).map(([p, at]) => [name(p), at]))),
);
resize();
enter.hidden = !(await navigator.xr?.isSessionSupported("immersive-vr").catch(() => false));
await Promise.all([pango.load(flex, code, italic), renderer.prepare(s.theater.room)]);
start.hidden = false;
requestAnimationFrame(tick);
