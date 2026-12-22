//! What the interface (src/ui) and the renderer (src/render) know of each
//! other. The app (src/app) runs one with the other: each frame it asks the
//! interface for a `Frame` and hands it to the renderer.
//!
//! Units and frames are the desktop's: meters, radians, seconds, -z ahead. A
//! `Matrix` is the first three rows of a pose, as in src/geom.rs.

export type Row = [number, number, number, number];
export type Matrix = [Row, Row, Row];
/** x, y, width and height. */
export type Rect = [number, number, number, number];

export type World = "Cinema" | "Deck" | "Living" | "Bedroom" | "Lake";
export type Environment =
  | "Sclimmer" | "Undertow" | "Orrery" | "Lanterns" | "Black" | "Passthrough";

/** `Room` in src/environment.rs. */
export interface Room {
  world: World;
  /** Day, sunset and night at 0, 1 and 2. */
  time: number;
  /** How much of the sky it has replaced. */
  amount: number;
  /** Where it stands. */
  frame: Matrix;
  /** How dark it has gone while the seat is changed. */
  blink: number;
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
  highlight: Highlight | null;
}
/** A laser from a hand. It ends at `length`. */
export interface Beam {
  ray: Matrix;
  length: number;
}
export interface Frame {
  sky: Sky;
  screen: Screen | null;
  surfaces: Surface[];
  beams: Beam[];
  /** Everyone else in the room: where each part of src/render/people.ts
   *  stands. */
  people?: Matrix[][];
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
  /** The WebXR session to draw for, or null when it ends. */
  present(session: XRSession | null): Promise<void>;
  dispose(): void;
}
