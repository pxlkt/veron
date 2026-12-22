//! src/layout.rs, as far as theater goes by it: where the desktop stands
//! round the user. Windows are not arranged here.
import type { User } from "./hold.ts";
import { CENTER, type Matrix, type Pair, type Point, Pose, aimed, clamp, wrap } from "./geom.ts";

/** A new window opens this far from the eyes, its middle this far below
 *  their level, as an angle. */
export const HOME = 1.5;
export const HOME_RISE = -0.17;
export interface Lean {
  azimuth: number;
  tilt: number;
}
/** Where the world stands. */
export class Facing {
  constructor(
    public center: Point,
    public heading: number,
    public lean: Lean,
  ) {}
  /** Where the world stands to face `head`, or null when the head gives no
   *  bearing. */
  static toward(head: Matrix): Facing | null {
    const way = gaze(head);
    if (!way) return null;
    const [azimuth, pitch] = way;
    const t = clamp((pitch - LEAN[0]) / (LEAN[1] - LEAN[0]), 0, 1);
    const tilt = (pitch - HOME_RISE) * t * t * (3 - 2 * t);
    return new Facing(Pose(head).origin(), azimuth, { azimuth, tilt });
  }
  /** The world's frame when it stands like this. */
  frame(): Matrix {
    const { azimuth, tilt } = this.lean;
    if (tilt === 0) return this.upright();
    return Pose(this.upright()).about(this.center, [Math.cos(azimuth), 0, Math.sin(azimuth)], tilt);
  }
  /** The same if it did not lean. */
  upright(): Matrix {
    const [s, c] = [Math.sin(this.heading), Math.cos(this.heading)];
    const [x, y, z] = this.center;
    return [
      [c, 0, -s, x],
      [0, 1, 0, y],
      [s, 0, c, z],
    ];
  }
}
const LEAN: Pair = [0.2, 0.4];
/** The bearing of a head's gaze and how far up it looks, or null when it gives
 *  no bearing. */
export function gaze(head: Matrix): Pair | null {
  const h = Pose(head);
  const forward = h.axis(2).map((v) => -v) as Point;
  const up = h.axis(1);
  const pitch = Math.asin(clamp(forward[1], -1, 1));
  const [s, c] = [Math.sin(pitch), Math.cos(pitch)];
  const [x, z] = [forward[0] * c - up[0] * s, forward[2] * c - up[2] * s];
  return Math.hypot(x, z) < 0.1 ? null : [Math.atan2(x, -z), pitch];
}
export class Layout {
  private sizes = new Map<number, Pair>();
  center: Point = CENTER;
  heading = 0;
  lean: Lean = { azimuth: 0, tilt: 0 };
  /** The client size the window was given its place with. */
  logicalSize(id: number): Pair | null {
    return this.sizes.get(id) ?? null;
  }
  setSize(id: number, size: Pair): void {
    this.sizes.set(id, size);
  }
  remove(id: number): void {
    this.sizes.delete(id);
  }
  /** Turn the world round someone's head: they see it go past, and are where
   *  they were in it. */
  turn(by: number, [x, , z]: Point): void {
    const [s, c] = [Math.sin(by), Math.cos(by)];
    const [a, y, b] = [this.center[0] - x, this.center[1], this.center[2] - z];
    this.center = [x + a * c - b * s, y, z + a * s + b * c];
    this.heading = wrap(this.heading + by);
  }
  frame(): Matrix {
    return this.stands().frame();
  }
  /** The same without the lean: environments, rooms and whoever is in them
   *  stand in it. */
  ground(): Matrix {
    return this.stands().upright();
  }
  stands(): Facing {
    return new Facing(this.center, this.heading, this.lean);
  }
  /** Who what is held is turned to, with their head there if that is known. */
  user(head: Matrix | null): User {
    const frame = this.frame();
    const at = head ?? Pose(frame).then(around(0, HOME_RISE, 0));
    return { eyes: Pose(at).origin(), up: Pose(frame).axis(1) };
  }
  /** Where a place in the world's frame is in the room. */
  room(at: Matrix): Matrix {
    return Pose(this.frame()).then(at);
  }
}
/** A place `depth` from the eyes in the world's frame, at bearing `yaw` and
 *  `rise` up from level, facing them. */
export function around(yaw: number, rise: number, depth: number): Matrix {
  const [s, c, sr, cr] = [Math.sin(yaw), Math.cos(yaw), Math.sin(rise), Math.cos(rise)];
  return aimed([s * cr * depth, sr * depth, -c * cr * depth], yaw, rise);
}
