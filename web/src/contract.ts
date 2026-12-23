//! What the interface (src/ui) and the renderer (src/render) know of each
//! other. The app (src/app) runs one with the other: each frame it asks the
//! interface for a `Frame` and hands it to the renderer.
//!
//! Units and frames are the desktop's: meters, radians, seconds, -z ahead. A
//! `Matrix` is the first three rows of a pose, as in src/geom.rs.

import type { Look } from "./avatar/folder.ts";
import type { Splash } from "./ui/splash.ts";
import type { Model } from "./avatar/model.ts";

export type Row = [number, number, number, number];
export type Matrix = [Row, Row, Row];
/** x, y, width and height. */
export type Rect = [number, number, number, number];

export type World = "Cinema" | "Penthouse" | "Lake" | "WavePool";
export type Environment =
  | "Sclimmer" | "Undertow" | "Orrery" | "Lanterns" | "Black" | "Passthrough";

/** `Room` in src/environment.rs. */
export interface Room {
  world: World;
  /** The part of it the film is on in, by its place in the world's plan. */
  part: number;
  /** Day, sunset and night at 0, 1 and 2. */
  time: number;
  /** How much of the sky it has replaced. */
  amount: number;
  /** Where it stands. */
  frame: Matrix;
  /** How dark it has gone while the seat is changed. */
  blink: number;
  /** How much of all color has gone, once they fell out of it. */
  drained: number;
  /** The time that waves go by: src/ui/waves.ts. */
  tide: number;
}
/** `Glow` in src/ui/shell/theater.rs: where the screen's light lands on the
 *  panorama. */
export interface Glow {
  center: [number, number];
  extent: [number, number];
  amount: number;
}
/** `Sky` in src/environment.rs. */
export interface Sky {
  room: Room | null;
  environment: Environment;
  /** What it is fading from, while `fade` is below 1. */
  previous: Environment;
  fade: number;
  /** Brightness, for dimming and the house lights. */
  shade: number;
  glow: Glow | null;
  /** The environment's clock. */
  seconds: number;
  /** Where the environment stands. */
  frame: Matrix;
}
/** `Placement` in src/geom.rs, which is both drawn and pointed at. */
export interface Placement {
  pose: Matrix;
  size: [number, number];
  curve: number;
}
/** The film: whatever is on theater's screen. */
export interface Screen {
  /** Null while nothing plays. */
  picture: HTMLVideoElement | HTMLCanvasElement | VideoFrame | null;
  place: Placement;
  alpha: number;
}
/** What the laser lights on a surface, in fractions of it. */
export interface Highlight {
  rect: Rect;
  /** Corner radius, as a fraction of the surface's height. */
  radius: number;
  amount: number;
}
/** `Spec` in src/ui/mod.rs: one glass surface of the interface. */
export interface Surface {
  key: string;
  place: Placement;
  /** Its place is this many times as large as its picture. */
  scale?: number;
  alpha: number;
  /** Draws it into a 2D context whose canvas is `pixels(place.size)` large,
   *  before `scale`.
   *  Called again only when `revision` changes. */
  revision: string;
  draw(context: CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D): void;
  /** Surfaces on one plane, the higher over the lower. */
  order: number;
  /** Read over everything: it keeps its color where all else has lost it. */
  word?: boolean;
  highlight: Highlight | null;
  /** Nothing but what is drawn on it, without glass. */
  plain?: boolean;
}
/** A laser from a hand. It ends at `length`. */
export interface Beam {
  ray: Matrix;
  length: number;
}
/** How a part of a model looks. */
export interface Skin {
  look: Look;
  picture: ImageBitmap | null;
}
/** A model someone wears, as it is now. The renderer keeps what it makes of
 *  one for as long as it is drawn. */
export interface Wear {
  model: Model;
  /** Its parts' own, in their order. */
  skins: Skin[];
  /** By part, the indices of what is drawn of it, where some is left out. */
  left: (Uint32Array<ArrayBuffer> | null)[];
  /** By the model's bones, which are the lower arms. */
  near: boolean[];
  /** Three rows for each bone, from src/avatar/figure.ts. */
  bones: Float32Array;
  /** How much there is of each of the model's morphs. */
  morphs: number[];
}
/** `Person` in src/scene.rs: someone in their avatar, who stands or sits
 *  here. */
export interface Person {
  worn: Wear[];
  pose: Matrix;
}
/** Something of the room's that someone has on, and where. */
export interface Prop {
  world: World;
  /** By its place among the world's items. */
  item: number;
  pose: Matrix;
}
/** From where something is seen, and how far to the left, right, top and
 *  bottom for each meter ahead. */
export interface View {
  pose: Matrix;
  fov: [number, number, number, number];
}
/** We ourselves, on the panels that show us. */
export interface Mirror {
  person: Person;
  view: View;
  /** The picture's size in pixels. */
  size: [number, number];
  places: { place: Placement; alpha: number }[];
}
/** What our camera sees, and where that is shown. */
export interface Finder {
  view: View;
  /** Everyone in it, us too. */
  people: Person[];
  /** Brightness of the room in it. */
  shade: number;
  place: Placement;
  alpha: number;
}
export interface Frame {
  sky: Sky;
  screen: Screen | null;
  surfaces: Surface[];
  beams: Beam[];
  /** Everyone else in the room. */
  people?: Person[];
  /** What of the room they and we have on. */
  worn?: Prop[];
  /** How they stir the water of its pool. */
  splash?: Splash | null;
  /** What we see of ourselves. */
  own?: Person | null;
  /** The controllers, while they are seen. Our lower arms are then before the
   *  desktop too, round them. */
  controllers?: Person | null;
  mirror?: Mirror | null;
  finder?: Finder | null;
}
/** How far up the page shows, for each meter ahead. */
export const PAGE_VIEW = 0.72;
/** What src/render/index.ts exports as `createRenderer`. */
export interface Renderer {
  /** The room's mesh, its shaders and its baked light, ready before it is
   *  shown. Done twice, it costs nothing. */
  prepare(world: World): Promise<void>;
  /** Draws for the page, or for both eyes in a headset. `viewer` is where the
   *  head is on the page; the headset has its own. */
  render(frame: Frame, viewer: Matrix): void;
  resize(width: number, height: number, ratio: number): void;
  /** Someone on their own, with nothing round them, this many pixels wide and
   *  high. */
  photograph(person: Person, view: View, size: number): CanvasImageSource;
  /** What the camera of this frame sees, this many pixels wide and high. */
  film(frame: Frame, finder: Finder, size: [number, number]): OffscreenCanvas;
  /** The WebXR session to draw for, or null when it ends. */
  present(session: XRSession | null): Promise<void>;
  dispose(): void;
}
