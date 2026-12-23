//! Films the rooms with the browser's own renderer, frame by frame, for render.ts.
//! What there is to see is in shots.ts.
import flex from "../../assets/gsf.woff2?url";
import mono from "../../assets/gsc.woff2?url";
import italic from "../../assets/gsc-italic.woff2?url";
import { controllersOf } from "../../web/src/avatar/dressed.ts";
import { type Stance, RELAXED } from "../../web/src/avatar/figure.ts";
import type { Matrix, Person as Seen, Surface } from "../../web/src/contract.ts";
import { plan, screenPose, seatFrame } from "../../web/src/ui/environment.ts";
import { type Pair, type Point, Pose, aimed } from "../../web/src/ui/geom.ts";
import { under } from "../../web/src/ui/walk.ts";
import * as pango from "../../web/src/ui/pango.ts";
import { UNIT } from "../../web/src/ui/shell/canvas.ts";
import { type Body, NOBODY, Person, sizeAt, tag } from "../../web/src/ui/shell/tags.ts";
import { type Guest, type Keys, SHOTS, type Shot, camera, value } from "./shots.ts";

/** The renderer goes by the time a frame was drawn at, which is the film's here. */
let clock = 0;
performance.now = () => clock * 1000;
const { createRenderer } = await import("../../web/src/render/index.ts");

const canvas = document.querySelector("canvas")!;
const renderer = createRenderer(canvas);
const screen = new OffscreenCanvas(1280, 720) as unknown as HTMLCanvasElement;
const light = screen.getContext("2d") as CanvasRenderingContext2D;
await pango.load(flex, mono, italic);
const held = await controllersOf();

/** How a guest is at `t`, from the eyes of their seat or from where they stand. */
function body(g: Guest, i: number, t: number): Body {
  const wave = (speed: number, much: number) => Math.sin(t * speed + i * 2.4) * much;
  const [yaw, rise] = g.look ? [value(g.look[0], t), value(g.look[1], t)] : [0, 0];
  const hop = g.hops ? Math.abs(Math.sin(t * 5 + i)) * 0.12 * value(g.hops, t) : 0;
  const head = aimed(
    [wave(0.5, 0.012), hop + wave(0.8, 0.008), wave(0.37, 0.01)],
    yaw + wave(0.6, 0.05) + wave(0.23, 0.05),
    rise + wave(0.9, 0.03),
  );
  const up = g.waves ? value(g.waves, t) : 0;
  const hand = (side: number): Matrix | null => {
    if (up <= 0.02 || (side < 0 && !g.hops)) return null;
    const swing = Math.sin(t * 8 + i) * 0.16 * up;
    const at: Point = [side * 0.34 + swing, -0.5 + 0.72 * up + hop, -0.24];
    return aimed(at, -swing, 1.2);
  };
  return { ...NOBODY, head, hands: [hand(-1), hand(1)], curls: [RELAXED, [0, 0, 0, 0, 0]], stands: !!g.at };
}
/** The controllers of whoever sees this, as they hold them in front of them:
 *  apart, and together as they knock. */
function hands(knocks: Keys, t: number): Seen {
  const near = value(knocks, t);
  const run = Math.max(t - knocks.at(-1)![0], 0);
  for (const [i, side] of [-1, 1].entries()) {
    // They are never quite still, and what they play goes through them.
    const [x, y] = [Math.sin(t * 1.1 + i * 2) * 0.004, Math.sin(t * 1.7 + i * 3) * 0.004];
    const press = Math.max(Math.sin(run * 6 + i), 0) * 0.008;
    const at: Point = [side * (0.135 - 0.1 * near) + x, -0.045 + 0.015 * near + y - press, -0.52];
    const pose = aimed(at, side * (0.12 + 0.35 * near), 0.55 + press * 6);
    // Models face the other way.
    for (let k = 0; k < 12; k++) held.bones[i * 12 + k] = pose[Math.trunc(k / 4)]![k % 4]! * (k % 2 ? 1 : -1);
  }
  return { worn: [held], pose: LEVEL };
}
interface Here {
  guest: Guest;
  person: Person;
  pose: Matrix;
  stance: Stance;
}
/** How high the eyes of someone as tall as people are are over the floor. */
const TALL = 1.6;
let here: Here[] = [];
let shot: Shot;
let before = 0;

async function open(name: string): Promise<Pick<Shot, "seconds" | "film" | "on">> {
  shot = SHOTS[name]!;
  const { world } = shot;
  await renderer.prepare(world);
  here = shot.guests.map((guest, i) => {
    const person = new Person(i + 1, NOBODY);
    person.call(guest.name, false);
    person.wear({ parts: {}, worn: guest.worn, expression: null }, async () => new Uint8Array());
    const floor = guest.at ? under(plan(world).ground, guest.at)! : 0;
    const pose = guest.at
      ? aimed([guest.at[0], floor + TALL, guest.at[1]], guest.yaw ?? 0, 0)
      : seatFrame(world, guest.seat!);
    const stance: Stance = guest.at
      ? { Standing: { floor: TALL } }
      : { Seated: plan(world).seats[guest.seat!]!.rest };
    return { guest, person, pose, stance };
  });
  while (!here.every(({ person }) => person.dressing.figure())) await new Promise((r) => setTimeout(r, 50));
  before = 0;
  return { seconds: shot.seconds, film: shot.film, on: shot.on };
}
function people(t: number, since: number): void {
  for (const [i, { guest, person, stance }] of here.entries()) {
    const talks = guest.talks?.some(([a, b]) => t >= a && t < b);
    const level = talks ? 0.45 + 0.35 * Math.sin(t * 11 + i) * Math.sin(t * 4.3) : null;
    person.update(t, since, body(guest, i, t), stance, level);
  }
}
function tags(eye: Point, t: number): Surface[] {
  const alpha = shot.tags ? value(shot.tags, t) : 0;
  if (alpha <= 0) return [];
  return here.map(({ person, pose }) => {
    const head = Pose(Pose(pose).then(person.eyes()!)).origin();
    const size = sizeAt(Math.hypot(...head.map((v, i) => v - eye[i]!))) * 1.2;
    const c = tag(person, undefined, t);
    const at: Point = [head[0], head[1] + person.top() + 0.06 + (c.size[1] / 2) * UNIT * size, head[2]];
    const spec = c.finish(`tag.${person.id}`, Pose(aimed(at, 0, 0)).facing(eye, [0, 1, 0]), alpha);
    return {
      ...spec,
      scale: size,
      place: { pose: spec.pose, size: spec.size.map((v) => v * size) as Pair, curve: 0 },
      order: 0,
    };
  });
}
const LEVEL: Matrix = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]];
/** Draws `t` with this picture on the screen, and sends it off. */
async function take(t: number, picture: string, size: Pair, to: string): Promise<void> {
  const image = await createImageBitmap(await (await fetch(picture)).blob());
  light.drawImage(image, 0, 0, 1280, 720);
  image.close();
  // They have settled by the time the film begins, and so has the water.
  if (before === 0) for (let i = 0; i < 60; i++) people(t, 1 / 30);
  clock = 100 + t;
  people(t, Math.max(t - before, 1 / 60));
  before = t;
  const { eye, pose, fov } = camera(shot, t, size[0] / size[1]);
  const { world } = shot;
  const part = shot.part ? shot.part(t) : 0;
  const s = plan(world).parts[part]!.screen;
  renderer.resize(...size, 1);
  renderer.renderView(
    {
      sky: {
        room: {
          world,
          part,
          time: value(shot.time, t),
          amount: 1,
          frame: LEVEL,
          blink: 0,
          drained: 0,
        },
        environment: "Black",
        previous: "Black",
        fade: 1,
        shade: value(shot.shade, t),
        glow: { center: [0, 0], extent: [0.5, 0.3], amount: 0.55 },
        seconds: 40 + t,
        frame: LEVEL,
      },
      screen: s && {
        picture: screen,
        place: { pose: screenPose(s), size: [s.half[0] * 2, s.half[1] * 2], curve: 0 },
        alpha: 1,
      },
      surfaces: tags(eye, t),
      beams: [],
      controllers: shot.knocks && hands(shot.knocks, t),
      people: here.map(({ person, pose }) => ({ worn: person.dressing.seen, pose })),
    },
    pose,
    fov,
    true,
  );
  const sent = await fetch(to, { method: "POST", body: renderer.readPixels() as Uint8Array<ArrayBuffer> });
  if (!sent.ok) throw new Error(`${to}: ${sent.status}`);
}
const gl = renderer.gl;
const info = gl.getExtension("WEBGL_debug_renderer_info");
Object.assign(window, { studio: { open, take, gpu: info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL) } });
