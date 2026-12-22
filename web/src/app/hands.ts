//! Where the viewer's head is and what their hands do: the pointer and the
//! keys or a gamepad on the page, the controllers in a headset.
import { type Curls, RELAXED } from "../avatar/figure.ts";
import { PAGE_VIEW, type Row } from "../contract.ts";
import haptics from "../../../assets/haptics.json";
import { CENTER, type Matrix, PI, type Pair, type Point, Pose, clamp } from "../ui/geom.ts";
import { IDLE, type Sample, scrolls } from "../ui/mod.ts";
import { SPEED } from "../ui/walk.ts";
import type { Cue } from "../ui/shell/services.ts";

/** Radians that dragging across the height of the page turns the head by, and
 *  pixels that are no drag yet. */
const DRAG = 1.6;
const STILL = 4;
/** Radians that each pixel turns the head by while the mouse is the room's. */
const AIM = 0.0022;
/** Radians a second that a key turns the head by. */
const LOOK = 1.6;
const STEEPEST = PI / 2 - 0.05;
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
/** What is done on a gamepad, by the places of its buttons in the browser's
 *  list: those of a face are where veron's controllers have them. */
const PAD = { jump: 0, back: 1, taskbar: 2, face: 3, start: 9, run: 10 } as const;
/** Radians a second that its right stick turns the head by, round and up. */
const TURNS: Pair = [2.8, 1.9];
/** Sticks that are pushed less than this rest. */
const RESTS = 0.15;
/** Where a stick is, right and up. */
function stick(x = 0, y = 0): Pair {
  const far = Math.hypot(x, y);
  const by = far > RESTS ? (Math.min(far, 1) - RESTS) / (1 - RESTS) / far : 0;
  return [x * by, -y * by];
}
interface Pad {
  walk: Pair;
  look: Pair;
  held: (what: keyof typeof PAD) => boolean;
}
/** All gamepads there are, as one. */
function pad(): Pad {
  const all = [...(navigator.getGamepads?.() ?? [])].filter((p) => p?.connected && p.mapping === "standard");
  const push = (i: number) => {
    const sticks = all.map((p) => stick(p!.axes[i], p!.axes[i + 1]));
    return sticks.reduce((a, b) => (Math.hypot(...b) > Math.hypot(...a) ? b : a), [0, 0]);
  };
  return {
    walk: push(0),
    look: push(2),
    held: (what) => all.some((p) => p!.buttons[PAD[what]]?.pressed),
  };
}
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
/** Steps are this long, and move the eyes so far to the side, up and down at a
 *  walk. */
const STEP = 0.75;
const SWAY = 0.009;
const BOB = 0.014;
/** How soon that comes and goes. */
const SOON = 7;
/** The eyes of someone who walks on the page, where nothing else says that
 *  they do. A headset moves by itself. */
export class Steps {
  private far = 0;
  private much = 0;
  private still = matchMedia("(prefers-reduced-motion: reduce)");
  /** `head`, `dt` seconds on, at `speed` meters a second over the floor. */
  move(head: Matrix, speed: number, dt: number): Matrix {
    this.far += speed * dt;
    const to = this.still.matches ? 0 : Math.min(speed / SPEED, 1.4);
    this.much += (to - this.much) * (1 - Math.exp(-SOON * dt));
    const foot = (PI * this.far) / STEP;
    const by = [SWAY * Math.sin(foot), -BOB * Math.cos(2 * foot), 0].map((v) => v * this.much);
    return Pose(head).translateLocal(...(by as Point));
  }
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
  /** They have a mouse, and no finger on the page. */
  private mouse = matchMedia("(pointer: fine)").matches;
  /** Pixels the wheel has gone across and down, until they are taken. */
  private rolled: Pair = [0, 0];
  constructor(private canvas: HTMLCanvasElement) {
    const at = (e: PointerEvent) => {
      if (this.locked()) {
        this.turn(-e.movementX * AIM, -e.movementY * AIM);
        return;
      }
      const [x, y] = this.pointer ?? [e.clientX, e.clientY];
      this.pointer = [e.clientX, e.clientY];
      if (!this.from || this.still) return;
      this.dragged ||= Math.hypot(e.clientX - this.from[0], e.clientY - this.from[1]) > STILL;
      if (this.dragged) this.turn(((e.clientX - x) * DRAG) / canvas.clientHeight, ((e.clientY - y) * DRAG) / canvas.clientHeight);
    };
    canvas.addEventListener("pointermove", at);
    canvas.addEventListener("pointerdown", (e) => {
      this.mouse = e.pointerType === "mouse";
      this.pointer = [e.clientX, e.clientY];
      if (e.button !== 0) return;
      this.down = true;
      this.dragged = false;
      this.from = this.locked() ? null : this.pointer;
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
  private turn(round: number, up: number): void {
    this.yaw += round;
    this.pitch = clamp(this.pitch + up, -STEEPEST, STEEPEST);
  }
  /** Whether the mouse turns the head by itself. */
  locked(): boolean {
    return document.pointerLockElement === this.canvas;
  }
  /** Have it do that. The browser may want a press first, and Escape always
   *  ends it. */
  lock(): void {
    if (!this.mouse || this.locked()) return;
    // Not every browser answers.
    Promise.resolve(this.canvas.requestPointerLock?.()).catch(() => {});
  }
  free(): void {
    if (this.locked()) document.exitPointerLock();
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
  /** What they do, `dt` seconds on, with the `menu` open or not. */
  read(dt: number, menu: boolean): Hands {
    for (const [key, [round, up]] of Object.entries(KEYS)) {
      if (!this.held.has(key)) continue;
      this.turn(round * LOOK * dt, up * LOOK * dt);
    }
    const held = (key: string) => this.held.has(key) || this.taps.has(key);
    const on = pad();
    // Gently pushed it aims, and all the way it turns round.
    const [round, up] = on.look.map((v) => v * Math.abs(v)) as Pair;
    this.turn(-round * TURNS[0] * dt, up * TURNS[1] * dt);
    const taskbar = held("KeyX") || on.held("taskbar") || on.held("start") || (menu && on.held("back"));
    const face = held("KeyY") || on.held("face");
    this.taps.clear();
    const head = looking(CENTER, this.yaw, this.pitch);
    return {
      head,
      curls: [RELAXED, RELAXED],
      sample: {
        ...IDLE,
        poses: [null, this.locked() ? head : this.pointer && this.through(head, this.pointer)],
        clicks: [false, this.down],
        sticks: [this.walk(on.walk), [0, 0]],
        taskbar,
        face,
        jump: held("Space") || on.held("jump"),
        run: held("ShiftLeft") || held("ShiftRight") || on.held("run"),
      },
    };
  }
  /** The left stick, as the keys and a gamepad's `pushed` have it. No way is
   *  faster than another. */
  private walk(pushed: Pair): Pair {
    const held = Object.entries(STEPS).filter(([key]) => this.held.has(key));
    const [x, y] = [0, 1].map((i) => held.reduce((sum, [, step]) => sum + step[i]!, pushed[i]!)) as Pair;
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
