//! src/ui/shell/pins.rs: what the taskbar holds. The client has no catalog of
//! apps, so nothing is pinned, and an icon is there while its app is open.
import { QUICK, Tween } from "../anim.ts";
import * as taskbar from "./taskbar.ts";

/** One icon on the taskbar. */
export interface Entry {
  key: string;
  icon: string;
  /** Its open windows. */
  windows: number[];
}
/** `windows` pairs each window with its app. */
export function resolve(windows: [number, string][]): Entry[] {
  const out: Entry[] = [];
  for (const [id, app] of windows) {
    const key = `window:${app}`;
    const entry = out.find((e) => e.key === key);
    if (entry) entry.windows.push(id);
    else out.push({ key, icon: app, windows: [id] });
  }
  return out;
}
/** An icon's place on the strip, in pixels from its start. */
interface Slot {
  key: string;
  icon: string;
  x: Tween;
  show: Tween;
}
export class Pins {
  entries: Entry[] = [];
  slots: Slot[] = [];
  /** Width of the icon strip. */
  span = Tween.at();
  /** 1 while there is nothing on it. */
  bare = Tween.at();
  /** Give every icon its slot and ease towards it. */
  refresh(now: number, windows: [number, string][]): void {
    this.entries = resolve(windows);
    for (const [i, { key, icon }] of this.entries.entries()) {
      const x = i * taskbar.PITCH;
      const slot = this.slots.find((s) => s.key === key);
      if (slot) slot.x.set(now, x, QUICK, "Out");
      else this.slots.push({ key, icon, x: Tween.at(x), show: Tween.at() });
    }
    for (const slot of this.slots) {
      const live = this.entries.some((e) => e.key === slot.key);
      slot.show.toggle(now, live, QUICK, "Out");
    }
    this.slots = this.slots.filter((s) => s.show.target() > 0 || s.show.value(now) > 0);
    const count = this.entries.length;
    this.span.set(now, taskbar.strip(count), QUICK, "Out");
    this.bare.toggle(now, count === 0, QUICK, "Out");
  }
}
