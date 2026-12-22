//! Where the viewer's head is and what their hands do: the pointer and the
//! keys on the page, the controllers in a headset.
import { type Curls, RELAXED } from "../avatar/figure.ts";
import { PAGE_VIEW, type Row } from "../contract.ts";
import haptics from "../../../assets/haptics.json";
import { PANEL, Tween } from "../ui/anim.ts";
import { CENTER, type Matrix, PI, type Pair, type Point, Pose, clamp } from "../ui/geom.ts";
import { IDLE, type Sample, scrolls } from "../ui/mod.ts";
import type { Cue } from "../ui/shell/services.ts";

/** Radians that dragging across the height of the page turns the head by, and
 *  pixels that are no drag yet. */
const DRAG = 1.6;
const STILL = 4;
/** Radians a second that a key turns the head by. */
const LOOK = 1.6;
const STEEPEST = PI / 2 - 0.05;
/** The taskbar is below what the page shows, so the head goes down this far to
 *  it. */
const NOD = 0.42;
/** What each key turns, round and up. */
const KEYS: Record<string, Pair> = {
  ArrowUp: [0, 1],
  ArrowLeft: [1, 0],
  ArrowDown: [0, -1],
  ArrowRight: [-1, 0],
};
/** Where each key pushes the left stick, right and up. */
const STEPS: Record<string, Pair> = {
  KeyW: [0, 1],
  KeyA: [-1, 0],
  KeyS: [0, -1],
  KeyD: [1, 0],
};
export interface Hands {
  /** Null until it is known. */
  head: Matrix | null;
  sample: Sample;
  /** How far each hand's fingers are curled, from the thumb on. */
  curls: Curls;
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
  /** Keys that count as held once more. */
  private taps = new Set<string>();
  /** Where a drag began, and how far it has gone. */
  private from: Pair | null = null;
  dragged = false;
  /** The press is the interface's, so it turns nothing. */
  still = false;
  private pointer: Pair | null = null;
  private down = false;
  private yaw = 0;
  private pitch = 0;
  private nod = Tween.at();
  /** Pixels the wheel has gone across and down, until they are taken. */
  private rolled: Pair = [0, 0];
  constructor(private canvas: HTMLCanvasElement) {
    const at = (e: PointerEvent) => {
      const [x, y] = this.pointer ?? [e.clientX, e.clientY];
      this.pointer = [e.clientX, e.clientY];
      if (!this.from || this.still) return;
      this.dragged ||= Math.hypot(e.clientX - this.from[0], e.clientY - this.from[1]) > STILL;
      if (this.dragged) this.turn((e.clientX - x) * DRAG, (e.clientY - y) * DRAG, canvas);
    };
    canvas.addEventListener("pointermove", at);
    canvas.addEventListener("pointerdown", (e) => {
      this.pointer = [e.clientX, e.clientY];
      if (e.button !== 0) return;
      this.down = true;
      this.dragged = false;
      this.from = this.pointer;
    });
    const up = () => {
      this.down = false;
      this.from = null;
    };
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
    canvas.addEventListener("wheel", (e) => {
      // Some mice tell of lines.
      const each = e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? 1 : 16;
      this.rolled = [this.rolled[0] + e.deltaX * each, this.rolled[1] + e.deltaY * each];
    }, { passive: true });
    canvas.addEventListener("pointerleave", () => (this.pointer = null));
    window.addEventListener("keydown", (e) => {
      const types = (e.target as Element | null)?.tagName === "INPUT";
      if (!types && !e.ctrlKey && !e.metaKey && !e.altKey) this.held.add(e.code);
    });
    window.addEventListener("keyup", (e) => this.held.delete(e.code));
    window.addEventListener("blur", () => this.held.clear());
  }
  /** By pixels of the page, whose picture follows the pointer. */
  private turn(x: number, y: number, { clientHeight }: HTMLCanvasElement): void {
    this.yaw += x / clientHeight;
    this.pitch = clamp(this.pitch + y / clientHeight, -STEEPEST, STEEPEST);
  }
  wheel(): Pair {
    const { rolled } = this;
    this.rolled = [0, 0];
    return rolled;
  }
  /** As if this key was pressed. */
  tap(key: string): void {
    this.taps.add(key);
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
    const held = (key: string) => this.held.has(key) || this.taps.has(key);
    const [taskbar, face] = [held("KeyX"), held("KeyY")];
    this.taps.clear();
    const head = looking(CENTER, this.yaw, this.pitch - NOD * this.nod.value(now));
    return {
      head,
      curls: [RELAXED, RELAXED],
      sample: {
        ...IDLE,
        poses: [null, this.pointer && this.through(head, this.pointer)],
        clicks: [false, this.down],
        sticks: [this.walk(), [0, 0]],
        taskbar,
        face,
        jump: held("Space"),
        run: held("ShiftLeft") || held("ShiftRight"),
      },
    };
  }
  /** The left stick, as the keys have it. No way is faster than another. */
  private walk(): Pair {
    const held = Object.entries(STEPS).filter(([key]) => this.held.has(key));
    const [x, y] = [0, 1].map((i) => held.reduce((sum, [, step]) => sum + step[i]!, 0)) as Pair;
    const far = Math.max(Math.hypot(x, y), 1);
    return [x / far, y / far];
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
const STICK = 3;
const LOWER = 4;
const UPPER = 5;
/** How far fingers go round a controller: a thumb that touches it, and one that
 *  does not. The index finger follows the trigger and the others the grip,
 *  from where they lie to all the way. */
const THUMB: Pair = [0.55, 0.05];
const LIES = 0.25;
function curled(buttons: readonly GamepadButton[]): number[] {
  const [trigger, grip, ...thumb] = buttons;
  const pull = (b?: GamepadButton) => LIES + (1 - LIES) * (b?.value ?? 0);
  // One that is off the trigger points.
  const index = trigger?.touched || trigger?.value ? pull(trigger) : 0;
  const rest = pull(grip);
  return [THUMB[thumb.some((b) => b?.touched) ? 0 : 1], index, rest, rest, rest];
}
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
    const sample: Sample = {
      ...IDLE,
      poses: [null, null],
      clicks: [...this.down],
      sticks: [[0, 0], [0, 0]],
    };
    const curls: Curls = [RELAXED, RELAXED];
    for (const source of this.session.inputSources) {
      const hand = handOf(source);
      const pose = frame.getPose(source.targetRaySpace, this.space);
      if (pose) sample.poses[hand] = rows(pose);
      const { axes = [], buttons = [] } = source.gamepad ?? {};
      if (buttons.length) curls[hand] = curled(buttons);
      if (hand === LEFT) {
        sample.taskbar = buttons[LOWER]?.pressed ?? false;
        sample.face = buttons[UPPER]?.pressed ?? false;
        sample.run = buttons[STICK]?.pressed ?? false;
      } else sample.jump = buttons[LOWER]?.pressed ?? false;
      sample.sticks[hand] = [axes[2] ?? 0, -(axes[3] ?? 0)];
    }
    return { head: viewer ? rows(viewer) : null, sample: scrolls(sample), curls };
  }
  feel(cue: Cue, hand: number): void {
    const source = [...this.session.inputSources].find((v) => handOf(v) === hand);
    const actuator = source?.gamepad?.hapticActuators?.[0];
    if (!actuator) return;
    for (const { delay, duration, amplitude } of haptics[cue].pulses)
      setTimeout(() => void actuator.pulse(amplitude, duration * 1000), delay * 1000);
  }
}
