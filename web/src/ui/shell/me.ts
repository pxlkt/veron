//! src/ui/shell/me.rs: we ourselves, as we see ourselves in a room: our avatar
//! without its head, whose hands are where ours are. It is as large as we are,
//! however small the avatar is to others. The controllers are drawn here too,
//! which SteamVR does for the desktop.
import type { Person, Wear } from "../../contract.ts";
import { Dressing, controllersOf } from "../../avatar/dressed.ts";
import type { Figure } from "../../avatar/figure.ts";
import { type Matrix, Pose } from "../geom.ts";
import type { Desktop } from "../mod.ts";
import * as lobby from "./lobby.ts";
import type { Body } from "./tags.ts";

export class State {
  private dressing = new Dressing();
  /** Where our eyes are from our seat's, while there is a room. */
  private eyes: Matrix | null = null;
  private controllers: Wear | null = null;
  constructor() {
    this.dressing.own = true;
  }
  /** Our own hands are seen, and so stand for the controllers. */
  private handed(): boolean {
    return this.eyes !== null && !!this.dressing.figure()?.rig.arms.some(Boolean);
  }
  update(d: Desktop, body: Body, since: number): void {
    const { shell } = d;
    if (!shell.theater.active()) {
      if (this.eyes || this.dressing.figure()) {
        this.dressing = new Dressing();
        this.dressing.own = true;
      }
      this.eyes = null;
      return;
    }
    this.eyes = lobby.place(d) ? body.head : null;
    const { closet } = shell.dressing;
    this.dressing.wear(closet.avatar, closet.worn(), 0);
    const stance = shell.theater.stance(shell.theater.seat[0].seat, body);
    if (!this.eyes || !stance) return;
    const { hands, curls, holds } = body;
    this.dressing.step(
      { head: this.eyes, hands, curls, holds, stance, mouth: [0, 0, 0], expression: null },
      since,
    );
  }
  /** All that we see of ourselves. */
  person(d: Desktop): Person | null {
    const figure = this.dressing.figure();
    if (!this.eyes || !figure) return null;
    return { worn: this.dressing.seen, pose: Pose(lobby.own(d)).then(sized(figure, this.eyes)) };
  }
  /** The controllers of these hands, unless ours are seen without them. */
  held(d: Desktop, hands: [Matrix | null, Matrix | null]): Person | null {
    if (!hands.some(Boolean) || (this.handed() && !d.shell.theater.menu)) return null;
    if (!this.controllers) {
      void controllersOf().then((wear) => (this.controllers = wear), console.error);
      return null;
    }
    const { bones } = this.controllers;
    for (const [i, hand] of hands.entries())
      for (let k = 0; k < 12; k++)
        // Models face the other way.
        bones[i * 12 + k] = (hand?.[Math.trunc(k / 4)]![k % 4] ?? 0) * (k % 2 ? 1 : -1);
    return { worn: [this.controllers], pose: LEVEL };
  }
}
const LEVEL: Matrix = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]];
/** From how `figure` is to whoever it is, whose eyes are at `eyes`. */
function sized(figure: Figure, eyes: Matrix): Matrix {
  const k = 1 / figure.small();
  const [to, from] = [Pose(eyes).origin(), Pose(figure.eyes()).origin()];
  const row = (i: number) => [0, 1, 2].map((j) => (i === j ? k : 0)).concat(to[i]! - from[i]! * k);
  return [row(0), row(1), row(2)] as Matrix;
}
