//! Where the viewer's head is and what their hands do: the pointer and the
//! keys or a gamepad on the page, the controllers in a headset.
import { type Curls, RELAXED } from "../avatar/figure.ts";
import { PAGE_VIEW, type Row } from "../contract.ts";
import haptics from "../../../assets/haptics.json";
import { CENTER, type Matrix, PI, type Pair, type Point, Pose, clamp, cross, dot } from "../ui/geom.ts";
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
const PAD = { jump: 0, back: 1, taskbar: 2, face: 3, start: 9, run: 10, tilt: 7 } as const;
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
  /** Where the hands themselves are, on a controller or as one would be held. */
  hands: Sample["poses"];
  /** They hold no controllers: the headset sees their hands. */
  bare: boolean;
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
  /** And a press that is the interface's. */
  private pulled: Pair = [0, 0];
  constructor(private canvas: HTMLCanvasElement) {
    const at = (e: PointerEvent) => {
      if (this.locked()) {
        this.turn(-e.movementX * AIM, -e.movementY * AIM);
        return;
      }
      const [x, y] = this.pointer ?? [e.clientX, e.clientY];
      this.pointer = [e.clientX, e.clientY];
      if (!this.from) return;
      this.dragged ||= Math.hypot(e.clientX - this.from[0], e.clientY - this.from[1]) > STILL;
      if (!this.dragged) return;
      const by: Pair = [e.clientX - x, e.clientY - y];
      if (this.still) this.pulled = [this.pulled[0] + by[0], this.pulled[1] + by[1]];
      else this.turn(...(by.map((v) => (v * DRAG) / canvas.clientHeight) as Pair));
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
  pull(): Pair {
    const { pulled } = this;
    this.pulled = [0, 0];
    return pulled;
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
  /** What they do, `dt` seconds on, with the `menu` open or not. The arrows and
   *  the right stick are `taken` by something else than looking round. */
  read(dt: number, menu: boolean, taken = false): Hands {
    const arrows: Pair = [0, 0];
    for (const [key, [round, up]] of Object.entries(KEYS)) {
      if (!this.held.has(key)) continue;
      if (!taken) this.turn(round * LOOK * dt, up * LOOK * dt);
      else [arrows[0], arrows[1]] = [arrows[0] - round, arrows[1] + up];
    }
    const held = (key: string) => this.held.has(key) || this.taps.has(key);
    const on = pad();
    // Gently pushed it aims, and all the way it turns round.
    const [round, up] = on.look.map((v) => v * Math.abs(v)) as Pair;
    if (!taken) this.turn(-round * TURNS[0] * dt, up * TURNS[1] * dt);
    const right = taken ? arrows.map((v, i) => clamp(v + on.look[i]!, -1, 1)) : [0, 0];
    const taskbar = held("KeyX") || on.held("taskbar") || on.held("start") || (menu && on.held("back"));
    const face = held("KeyY") || on.held("face");
    this.taps.clear();
    const head = looking(CENTER, this.yaw, this.pitch);
    return {
      head,
      curls: [RELAXED, RELAXED],
      hands: [null, null],
      bare: false,
      sample: {
        ...IDLE,
        poses: [null, this.locked() ? head : this.pointer && this.through(head, this.pointer)],
        clicks: [false, this.down],
        sticks: [this.walk(on.walk), right as Pair],
        // The keys that walk scroll nothing.
        scroll: right as Pair,
        stick: right.some(Boolean) ? 1 : null,
        taskbar,
        face,
        jump: held("Space") || on.held("jump"),
        run: held("ShiftLeft") || held("ShiftRight") || on.held("run") || (taken && on.held("tilt")),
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
const GRIP = 1;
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
/** A hand's joints from the wrist to the tip of each finger, by WebXR's names. */
const FINGERS = ["thumb", "index-finger", "middle-finger", "ring-finger", "pinky-finger"];
const chain = (finger: string): XRHandJoint[] => {
  const middle = finger === "thumb" ? [] : ["phalanx-intermediate"];
  return ["metacarpal", "phalanx-proximal", ...middle, "phalanx-distal", "tip"].map(
    (part) => `${finger}-${part}` as XRHandJoint,
  );
};
const CHAINS = FINGERS.map(chain);
/** So far the joints of a thumb and of a finger bend together when they are all
 *  the way round, in radians. */
const BENDS: Pair = [1.4, 3.8];
/** How far a finger with these joints is curled. */
export function bent(joints: Point[], most: number): number {
  const bones = joints.slice(1).map((to, i) => to.map((v, k) => v - joints[i]![k]!) as Point);
  const angle = (a: Point, b: Point) => Math.atan2(Math.hypot(...cross(a, b)), dot(a, b));
  const all = bones.slice(1).reduce((sum, bone, i) => sum + angle(bones[i]!, bone), 0);
  return clamp(all / most, 0, 1);
}
/** A fist holds on to things: every finger but the thumb is curled this far, and
 *  until one is less than the other. */
const FIST = [0.75, 0.55] as const;
/** A controller would be held like this in a hand whose first finger begins at
 *  `m`: its top is where the thumb is. */
function gripped([a, b, c]: Matrix, hand: number): Matrix {
  const side = hand === LEFT ? -1 : 1;
  return [a, b, c].map(([x, y, z, at]) => [side * y, -side * x, z, at]) as Matrix;
}
export class Headset {
  private fists: [boolean, boolean] = [false, false];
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
      grips: [false, false],
      sticks: [[0, 0], [0, 0]],
    };
    const curls: Curls = [RELAXED, RELAXED];
    const hands: Sample["poses"] = [null, null];
    let bare = false;
    const joint = (at?: XRJointSpace) => {
      const pose = at && frame.getJointPose?.(at, this.space);
      return pose ? rows(pose) : null;
    };
    for (const source of this.session.inputSources) {
      const hand = handOf(source);
      const pose = frame.getPose(source.targetRaySpace, this.space);
      if (pose) sample.poses[hand] = hands[hand] = rows(pose);
      if (source.hand) {
        bare = true;
        const all = CHAINS.map((chain) => chain.map((name) => joint(source.hand!.get(name))));
        const first = all[1]![1];
        hands[hand] = first ? gripped(first, hand) : null;
        if (all.flat().some((at) => !at)) continue;
        const fingers = all.map((c, i) => bent(c.map((m) => Pose(m!).origin()), BENDS[i ? 1 : 0]));
        curls[hand] = fingers;
        const least = Math.min(...fingers.slice(1));
        this.fists[hand] = least > FIST[this.fists[hand] ? 1 : 0] && !this.down[hand];
        sample.grips[hand] = this.fists[hand]!;
        continue;
      }
      const { axes = [], buttons = [] } = source.gamepad ?? {};
      if (buttons.length) curls[hand] = curled(buttons);
      sample.grips[hand] = buttons[GRIP]?.pressed ?? false;
      if (hand === LEFT) {
        sample.taskbar = buttons[LOWER]?.pressed ?? false;
        sample.face = buttons[UPPER]?.pressed ?? false;
        sample.run = buttons[STICK]?.pressed ?? false;
      } else sample.jump = buttons[LOWER]?.pressed ?? false;
      sample.sticks[hand] = [axes[2] ?? 0, -(axes[3] ?? 0)];
    }
    return { head: viewer ? rows(viewer) : null, sample: scrolls(sample), curls, hands, bare };
  }
  feel(cue: Cue, hand: number): void {
    const source = [...this.session.inputSources].find((v) => handOf(v) === hand);
    const actuator = source?.gamepad?.hapticActuators?.[0];
    if (!actuator) return;
    for (const { delay, duration, amplitude } of haptics[cue].pulses)
      setTimeout(() => void actuator.pulse(amplitude, duration * 1000), delay * 1000);
  }
}
