//! src/ui/shell/notifications.rs, as far as a guest has it: the toast that tells
//! who has joined. There is no list to open from it.
import { ease } from "../anim.ts";
import type { Glyph } from "../glyph.ts";
import type { Desktop, Spec } from "../mod.ts";
import { Canvas, GLASS, UNIT } from "./canvas.ts";
import * as taskbar from "./taskbar.ts";

const WIDTH = 368;
const CARD = 62;
/** A toast stays this long, with a rise and a sink at either end. */
const STAY = 4;
const RISE_TIME = 0.55;
const SINK_TIME = 0.35;
const TOAST_RISE = 0.137;
const TOAST_TILT = 22;
const CARD_RADIUS = 20;

export interface Notice {
  message: string;
  /** Small print under the message. */
  note: string;
  glyph: Glyph;
}
export class Inbox {
  private last: Notice | null = null;
  /** When the current toast appeared. */
  private since: number | null = null;
  push(notice: Notice, now: number, silent: boolean): void {
    this.last = notice;
    this.since = silent ? null : now;
  }
  /** The toast, and when it appeared. */
  shown(): [Notice, number] | null {
    return this.last && this.since !== null ? [this.last, this.since] : null;
  }
}
function card(c: Canvas, v: Notice, y: number): void {
  c.fill([0, y, WIDTH, CARD], CARD_RADIUS, GLASS);
  c.glyph(v.glyph, [14, y + 15, 32, 32], 26, "Bright");
  const right = WIDTH - 14;
  c.line([58, y + 8, right - 58, 21], v.message, 14, "Bright");
  c.line([58, y + 42 - 11, right - 58, 22], v.note, 11.5, "Dim");
}
export function toast(d: Desktop): Spec | null {
  const s = d.shell;
  const shown = s.notifications.shown();
  if (!shown) return null;
  const [notice, since] = shown;
  const elapsed = d.now - since;
  const leaving = elapsed - RISE_TIME - STAY;
  if (leaving >= SINK_TIME) return null;
  const a = leaving > 0 ? 1 - ease("Out", leaving / SINK_TIME) : ease("Spring", elapsed / RISE_TIME);
  const c = new Canvas(WIDTH, CARD);
  card(c, notice, 0);
  const y = taskbar.TOP - (CARD * UNIT) / 2 + TOAST_RISE * a;
  return c.finish("toast", s.anchor(d, y, taskbar.DEPTH + 0.01, TOAST_TILT), a);
}
