//! src/lobby/wire.rs: what a lobby's host and guests say to each other.
//! Text messages are JSON. Binary ones start with their kind.
import { type Curls, RELAXED } from "../avatar/figure.ts";
import type { Look } from "../avatar/mod.ts";
import { type Matrix, type Point, Pose, cross } from "../ui/geom.ts";
import type { Caption, Member } from "../ui/shell/lobby.ts";
import type { Body } from "../ui/shell/tags.ts";
import type { Hosted } from "../ui/shell/theater.ts";

/** Where the WebSocket is, and what tells a page that a lobby serves it. */
export const PATH = "/lobby";
export const ABOUT = "/lobby/about";
/** How a room sounds is there, by its name and as a WAV file. */
export const ACOUSTICS = "/lobby/acoustics/";
/** The files of avatars are there, each by the SHA-256 of what is in it. */
export const AVATAR = "/lobby/avatar/";

export interface About {
  host: string;
  password: boolean;
}
export type ToGuest =
  | { welcome: number }
  | { refused: "password" | "full" }
  | { lobby: { room: Hosted; members: Member[] } }
  | { caption: Caption }
  /** The host has sent us an avatar, with this on. */
  | { gift: Look };
export type FromGuest =
  | { join: { name: string; password: string } }
  | { seat: number }
  | { muted: boolean }
  | { look: Look }
  /** What of the room they have on, by its place among its items. */
  | { item: number | null }
  /** The last picture they are done with, by its stamp. The host hears it a
   *  few times a second, and sees how far behind they are. */
  | { seen: number }
  /** They cannot show the next picture unless it stands on its own. */
  | "lost";

const [CONFIG, PICTURE, SOUND, BODIES, VOICE] = [1, 2, 3, 4, 5];
/** 20 ms of what someone says, as Opus: when, 10 ms each by a clock of theirs
 *  that has only `TIMES`, and how much of it was held back, 20 ms each. */
export type Said = { time: number; held: number; opus: Uint8Array<ArrayBuffer> };
export const TIMES = 1 << 12;
export type Media =
  /** How the pictures that follow are encoded: an avcC box's contents. */
  | { config: Uint8Array<ArrayBuffer>; size: [number, number] }
  /** Stamps are microseconds on the host's clock. */
  | { picture: Uint8Array<ArrayBuffer>; whole: boolean; stamp: number }
  | { sound: Uint8Array<ArrayBuffer>; stamp: number }
  | { bodies: Map<number, Body> }
  | { voice: Said; id: number };
/** Up, back and where it is, in singles: the third axis follows. */
const PART = 9 * 4;
/** A hand has a byte for each finger after that. */
const FINGERS = 5;
/** After the bits of the parts, those of what they do. */
const DOES = { stands: 1 << 3, left: 1 << 4, jumps: 1 << 5, holds: 1 << 6 } as const;
/** The bit that says their camera follows, after everything else. */
const CAMERA = 1 << 7;

export function read(message: ArrayBuffer): Media | null {
  const view = new DataView(message);
  const rest = (from: number) => new Uint8Array(message, from);
  const stamp = (at: number) => Number(view.getBigUint64(at, true));
  if (!message.byteLength) return null;
  switch (view.getUint8(0)) {
    case CONFIG:
      return { config: rest(5), size: [view.getUint16(1, true), view.getUint16(3, true)] };
    case PICTURE:
      return { picture: rest(10), whole: view.getUint8(1) === 1, stamp: stamp(2) };
    case SOUND:
      return { sound: rest(9), stamp: stamp(1) };
    case BODIES:
      return { bodies: bodies(view) };
    case VOICE: {
      const time = view.getUint16(3, true);
      const voice = { time: time % TIMES, held: Math.floor(time / TIMES), opus: rest(5) };
      return { voice, id: view.getUint16(1, true) };
    }
  }
  return null;
}
function bodies(view: DataView): Map<number, Body> {
  const all = new Map<number, Body>();
  let at = 1;
  while (at < view.byteLength) {
    const id = view.getUint16(at, true);
    const bits = view.getUint8(at + 2);
    at += 3;
    const curls: Curls = [RELAXED, RELAXED];
    const place = () => {
      const v = Array.from({ length: 9 }, (_, k) => view.getFloat32(at + k * 4, true));
      at += PART;
      const [up, back, origin] = [v.slice(0, 3), v.slice(3, 6), v.slice(6)] as [Point, Point, Point];
      const out = cross(up, back);
      return [0, 1, 2].map((k) => [out[k], up[k], back[k], origin[k]]) as Matrix;
    };
    const [head, left, right] = [0, 1, 2].map((i) => {
      if (!((bits >> i) & 1)) return null;
      const part = place();
      if (i > 0) {
        curls[i - 1] = Array.from({ length: FINGERS }, (_, k) => view.getUint8(at + k) / 255);
        at += FINGERS;
      }
      return part;
    });
    const does = Object.fromEntries(
      Object.entries(DOES).map(([what, bit]) => [what, !!(bits & bit)]),
    ) as Pick<Body, keyof typeof DOES>;
    const camera = bits & CAMERA ? place() : null;
    all.set(id, { head: head!, hands: [left!, right!], curls, camera, ...does });
  }
  return all;
}
export function body({ head, hands, curls, camera, ...rest }: Body): Uint8Array<ArrayBuffer> {
  const does = Object.entries(DOES).reduce(
    (bits, [what, bit]) => bits | (rest[what as keyof typeof DOES] ? bit : 0),
    0,
  );
  const parts = [head, ...hands];
  const sizes = parts.map((p, i) => (p ? PART + (i > 0 ? FINGERS : 0) : 0));
  const all = 2 + sizes.reduce((a, b) => a + b, 0);
  const view = new DataView(new ArrayBuffer(all + (camera ? PART : 0)));
  view.setUint8(0, BODIES!);
  view.setUint8(1, parts.reduce((bits, p, i) => bits | (p ? 1 << i : 0), does | (camera ? CAMERA : 0)));
  let at = 2;
  const place = (part: Matrix) => {
    for (const v of [1, 2, 3].flatMap((axis) => Pose(part).axis(axis))) {
      view.setFloat32(at, v, true);
      at += 4;
    }
  };
  for (const [i, part] of parts.entries()) {
    if (!part) continue;
    place(part);
    for (const v of i > 0 ? curls[i - 1]! : []) view.setUint8(at++, Math.round(v * 255));
  }
  if (camera) place(camera);
  return new Uint8Array(view.buffer);
}
/** What we say, on its way to the host. */
export function voice({ time, held, opus }: Said): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(3 + opus.length);
  out[0] = VOICE!;
  new DataView(out.buffer).setUint16(1, (time % TIMES) + Math.min(held, 15) * TIMES, true);
  out.set(opus, 3);
  return out;
}
/** What a tunnel is named with: this many words, with dashes between. */
export const WORDS = 4;
const DOMAIN = ".trycloudflare.com";
/** The code in what someone pasted or typed: a code, or a whole address. A lobby
 *  under a domain of the host's own has all of its name for a code. */
export function codeIn(text: string): string | null {
  const [host = ""] = text.trim().toLowerCase().replace(/^.*:\/\//, "").split(/[/?#]/);
  const code = host.endsWith(DOMAIN) ? host.slice(0, -DOMAIN.length) : host;
  const label = "[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?";
  const own = host.length <= 253 && new RegExp(`^(${label}\\.)+(?=[^.]*[a-z])${label}$`).test(host);
  return own || /^[a-z0-9-]{1,63}$/.test(code) ? code : null;
}
export const link = (code: string) => `https://${code}${code.includes(".") ? "" : DOMAIN}/`;
