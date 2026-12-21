//! Where the viewer's head is and what their hands do: the pointer and the
//! keys on the page, the controllers in a headset.
import { PAGE_VIEW, type Row } from "../contract.ts";
import haptics from "../../../assets/haptics.json";
import { PANEL, Tween } from "../ui/anim.ts";
import { CENTER, type Matrix, PI, type Pair, type Point, Pose, clamp } from "../ui/geom.ts";
import { IDLE, type Sample } from "../ui/mod.ts";
import type { Cue } from "../ui/shell/services.ts";

/** Radians a second that a key turns the head by. */
const LOOK = 1.6;
const STEEPEST = PI / 2 - 0.05;
/** The taskbar is below what the page shows, so the head goes down this far to
 *  it. */
const NOD = 0.42;
/** What each key turns, round and up. */
const KEYS: Record<string, Pair> = {
  KeyW: [0, 1],
  KeyA: [1, 0],
  KeyS: [0, -1],
  KeyD: [-1, 0],
};
export interface Hands {
  /** Null until it is known. */
  head: Matrix | null;
  sample: Sample;
}
/** At `at`, turned round by `yaw` and up by `pitch`. */
function looking(at: Point, yaw: number, pitch: number): Matrix {
  const [s, c, sp, cp] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
  return [
    [c, s * sp, s * cp, at[0]],
    [0, cp, -sp, at[1]],
    [-s, c * sp, c * cp, at[2]],
  ];
}
export class Page {
  private held = new Set<string>();
  private pointer: Pair | null = null;
  private down = false;
  private yaw = 0;
  private pitch = 0;
  private nod = Tween.at();
  constructor(private canvas: HTMLCanvasElement) {
    const at = (e: PointerEvent) => {
      this.pointer = [e.clientX, e.clientY];
    };
    canvas.addEventListener("pointermove", at);
    canvas.addEventListener("pointerdown", (e) => {
      at(e);
      if (e.button === 0) this.down = true;
    });
    addEventListener("pointerup", () => (this.down = false));
    addEventListener("pointercancel", () => (this.down = false));
    canvas.addEventListener("pointerleave", () => (this.pointer = null));
    window.addEventListener("keydown", (e) => {
      if (!e.ctrlKey && !e.metaKey && !e.altKey) this.held.add(e.code);
    });
    window.addEventListener("keyup", (e) => this.held.delete(e.code));
    window.addEventListener("blur", () => this.held.clear());
  }
  /** Ahead again. */
  reset(): void {
    [this.yaw, this.pitch, this.down] = [0, 0, false];
    this.held.clear();
  }
  /** Look at the taskbar, or ahead. */
  look(now: number, down: boolean): void {
    this.nod.toggle(now, down, PANEL, "InOut");
  }
  /** What they do at `now`, `dt` seconds on. */
  read(now: number, dt: number): Hands {
    for (const [key, [round, up]] of Object.entries(KEYS)) {
      if (!this.held.has(key)) continue;
      this.yaw += round * LOOK * dt;
      this.pitch = clamp(this.pitch + up * LOOK * dt, -STEEPEST, STEEPEST);
    }
    const head = looking(CENTER, this.yaw, this.pitch - NOD * this.nod.value(now));
    return {
      head,
      sample: {
        ...IDLE,
        poses: [null, this.pointer && this.through(head, this.pointer)],
        clicks: [false, this.down],
        taskbar: this.held.has("KeyX"),
        face: this.held.has("KeyY"),
      },
    };
  }
  /** The ray from the head through this place on the page. */
  private through(head: Matrix, [x, y]: Pair): Matrix {
    const { clientWidth: w, clientHeight: h } = this.canvas;
    const right = ((x / w) * 2 - 1) * PAGE_VIEW * (w / h);
    const up = (1 - (y / h) * 2) * PAGE_VIEW;
    const turn = looking([0, 0, 0], -Math.atan(right), Math.atan2(up, Math.hypot(right, 1)));
    return Pose(head).then(turn);
  }
}
/** From three rows of four, listed column by column. */
function rows({ transform: { matrix } }: XRPose): Matrix {
  const row = (i: number): Row => [matrix[i]!, matrix[i + 4]!, matrix[i + 8]!, matrix[i + 12]!];
  return [row(0), row(1), row(2)];
}
const LEFT = 0;
const RIGHT = 1;
const handOf = (source: XRInputSource): number => (source.handedness === "left" ? LEFT : RIGHT);
/** The buttons of a controller, by their places in WebXR's list. */
const LOWER = 4;
const UPPER = 5;
export class Headset {
  private down: [boolean, boolean] = [false, false];
  private constructor(
    readonly session: XRSession,
    private space: XRReferenceSpace,
  ) {
    const press = (on: boolean) => (e: XRInputSourceEvent) => {
      this.down[handOf(e.inputSource)] = on;
    };
    session.addEventListener("selectstart", press(true));
    session.addEventListener("selectend", press(false));
  }
  static async of(session: XRSession): Promise<Headset> {
    return new Headset(session, await session.requestReferenceSpace("local-floor"));
  }
  read(frame: XRFrame): Hands {
    const viewer = frame.getViewerPose(this.space);
    const sample: Sample = { ...IDLE, poses: [null, null], clicks: [...this.down] };
    for (const source of this.session.inputSources) {
      const hand = handOf(source);
      const pose = frame.getPose(source.targetRaySpace, this.space);
      if (pose) sample.poses[hand] = rows(pose);
      const { axes = [], buttons = [] } = source.gamepad ?? {};
      if (hand === LEFT) {
        sample.taskbar = buttons[LOWER]?.pressed ?? false;
        sample.face = buttons[UPPER]?.pressed ?? false;
      }
      const stick: Pair = [axes[2] ?? 0, -(axes[3] ?? 0)];
      if (Math.hypot(...stick) > Math.hypot(...sample.scroll))
        [sample.scroll, sample.stick] = [stick, hand];
    }
    return { head: viewer ? rows(viewer) : null, sample };
  }
  feel(cue: Cue, hand: number): void {
    const source = [...this.session.inputSources].find((v) => handOf(v) === hand);
    const actuator = source?.gamepad?.hapticActuators?.[0];
    if (!actuator) return;
    for (const { delay, duration, amplitude } of haptics[cue].pulses)
      setTimeout(() => void actuator.pulse(amplitude, duration * 1000), delay * 1000);
  }
}
