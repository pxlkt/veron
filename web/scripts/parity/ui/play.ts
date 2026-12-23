//! Plays the steps of src/ui/shell/web.rs in the client.
import tworpian from "../../../../assets/avatars/tworpian/avatar.json";
import { read } from "../../../src/avatar/folder.ts";
import { Avatar, PLAIN } from "../../../src/avatar/mod.ts";
import type { Matrix, Pair } from "../../../src/ui/geom.ts";
import { type Desktop, IDLE, Router, type Sample, touch } from "../../../src/ui/mod.ts";
import { Registry } from "../../../src/ui/registry.ts";
import type { Message } from "../../../src/ui/shell/services.ts";
import * as camera from "../../../src/ui/shell/camera.ts";
import * as shell from "../../../src/ui/shell/mod.ts";
import * as share from "../../../src/ui/shell/share.ts";
import { worn } from "../../../src/ui/shell/lobby.ts";
import { NOBODY } from "../../../src/ui/shell/tags.ts";
import * as theater from "../../../src/ui/shell/theater.ts";

type Step =
  | { At: number }
  | { Press: shell.Btn }
  | { Hover: shell.Btn | null }
  | { Tell: Message }
  | "Menu"
  | { Head: Matrix }
  | { Turn: number }
  | { Walk: Pair }
  | { Run: Pair }
  | "Tap"
  | "Jump"
  | { Point: [Matrix | null, Matrix | null] }
  | { Fly: [[Pair, Pair], boolean] }
  | { Grip: [Matrix, boolean] }
  | { Wardrobe: unknown }
  | { Stick: Pair }
  | { Open: [string, string, Pair] }
  | { Resize: [number, Pair] }
  | { Shut: number }
  | { Fullscreen: [number, boolean] }
  | { Live: number }
  | { Lobby: [number | null, [string, number][]] }
  | { Others: [[number, Matrix][], [number, number][]] }
  | { Films: [number, Matrix] }
  | { Say: [number, string] }
  | { Mute: number }
  | { Look: string | null };
/** What there is to see, as Rust wrote it down. */
// biome-ignore lint: read from JSON, and compared as a whole
export type Look = any;
export interface Case {
  name: string;
  steps: Step[];
  looks: Look[];
}
export function* play(
  { steps, looks }: Case,
  twelve: boolean,
): Generator<{ when: string; rust: Look; here: Look }> {
  let stage: Look[] = [];
  const r = new Registry((r) => {
    for (const { id, ...to } of stage) {
      const w = r.windows.get(id);
      if (w) Object.assign(w, structuredClone(to));
    }
  });
  const d = r.desktop;
  // Waves go by the clock that is played.
  d.shell.theater.tides = 0;
  let [n, last] = [0, "the start"];
  for (const step of steps) {
    if (typeof step === "object" && "Look" in step) {
      const rust = looks[n++]!;
      stage = rust.stage;
      Object.assign(shell.time, { seconds: () => rust.seconds, twelve });
      r.arrange();
      const when = `${d.now.toFixed(2)} s, after ${last}`;
      yield { when, rust, here: look(r, rust) };
      d.cues = [];
      r.commands = [];
      continue;
    }
    if (typeof step !== "object" || !("At" in step || "Hover" in step))
      last = JSON.stringify(step).slice(0, 80);
    if (step === "Menu") {
      shell.shortcuts(new Router(), r, { ...IDLE, taskbar: true });
    } else if (step === "Tap" || step === "Jump") {
      const router = new Router();
      const pressed = { ...IDLE, face: step === "Tap", jump: step === "Jump" };
      shell.shortcuts(router, r, pressed);
      router.last = pressed;
      shell.shortcuts(router, r, IDLE);
    } else if ("At" in step) shell.update(r, step.At);
    else if ("Press" in step) shell.click(r, step.Press);
    else if ("Hover" in step) d.highlights.hover = step.Hover;
    else if ("Tell" in step) d.shell.told(step.Tell);
    else if ("Head" in step) d.shell.head = step.Head;
    else if ("Turn" in step)
      shell.shortcuts(new Router(), r, { ...IDLE, scroll: [step.Turn, 0] });
    else if ("Walk" in step) theater.stride(d, { ...IDLE, sticks: [step.Walk, [0, 0]] }, false);
    else if ("Run" in step)
      theater.stride(d, { ...IDLE, sticks: [step.Run, [0, 0]], run: true }, false);
    else if ("Point" in step) theater.stride(d, { ...IDLE, poses: step.Point }, false);
    else if ("Fly" in step) {
      const [sticks, trigger] = step.Fly;
      camera.fly(d, { ...IDLE, sticks, clicks: [false, trigger] });
    } else if ("Grip" in step) {
      const [ray, grips] = step.Grip;
      d.frame = shell.surfaces(r);
      const sample: Sample = { ...IDLE, poses: [null, ray], grips: [false, grips] };
      shell.route(new Router(), r, sample, [Infinity, Infinity]);
    } else if ("Wardrobe" in step) {
      const { closet } = d.shell.dressing;
      const wardrobe = step.Wardrobe;
      const folder = read(JSON.stringify({ ...tworpian, name: "Fox", wardrobe }));
      closet.avatars.push(Object.assign(Object.create(Avatar.tworpian), { key: "fox", folder }));
      closet.choose(1);
    } else if ("Stick" in step) {
      const [y, count] = step.Stick;
      for (let i = 1; i <= count; i++) d.shell.activity.stick(d.now + i * 0.02, y);
    } else if ("Open" in step) r.open(...step.Open);
    else if ("Resize" in step) r.resize(...step.Resize);
    else if ("Shut" in step) r.remove(step.Shut);
    else if ("Fullscreen" in step) {
      const [id, on] = step.Fullscreen;
      r.emit({ Requested: [id, "Fullscreen", on] });
    } else if ("Lobby" in step) {
      const [own, members] = step.Lobby;
      d.shell.lobby.own = own;
      d.shell.lobby.members = members.map(([name, seat], id) => ({
        id,
        name,
        seat,
        muted: false,
        look: PLAIN,
      }));
    } else if ("Others" in step) {
      const [heads, levels] = step.Others;
      d.shell.lobby.bodies = new Map(
        heads.map(([id, head]) => [id, { ...NOBODY, head }]),
      );
      d.shell.lobby.levels = new Map(levels);
    } else if ("Films" in step) {
      const [id, at] = step.Films;
      d.shell.lobby.bodies.get(id)!.camera = at;
    } else if ("Say" in step) {
      const [id, text] = step.Say;
      d.shell.lobby.said.push({ id, text });
    } else if ("Mute" in step) {
      d.shell.lobby.members[step.Mute]!.muted = true;
    } else share.ready(r, step.Live);
  }
}
/** How they stir the water, at a few places round them, and whether drops fly. */
function stirred({ shell: { splash, theater } }: Desktop): [boolean, number[]] | null {
  const { walk } = theater.seat[0];
  if (!splash || !walk) return null;
  const [x, , z] = walk.at;
  return [splash.count() > 0, [0, 1, 2, 3, 4].map((i) => splash.at([x + 0.4 * i, z + 0.2 * i]))];
}
function look(r: Registry, rust: Look): Look {
  const d = r.desktop;
  const s = d.shell;
  const frame = shell.surfaces(r);
  return {
    windows: [...r.windows.values()].map(({ id, transform, scale, curve, opacity, order }) => ({
      id,
      transform,
      scale,
      curve,
      opacity,
      order,
    })),
    surfaces: frame.map(({ revision: _, draw: _draw, plain = false, ...spec }) => ({ ...spec, plain })),
    touches: rust.touches.map(({ ray }: Look) => {
      const met = touch(frame, ray);
      return met && { key: met.spec.key, distance: met.distance, action: met.action };
    }),
    world: s.theater.world(d.now, d.layout.stands()),
    worn: worn(d).map(({ item, pose }) => [item, pose]),
    splash: stirred(d),
    steps: s.steps.taken,
    glowing: s.theater.glowing,
    amount: s.theater.amount(d.now),
    watching: s.theater.watching(),
    environment: s.environment,
    shade: s.shade,
    frame: d.layout.frame(),
    previews: share.previews(r),
    cues: d.cues,
    commands: r.commands,
  };
}
