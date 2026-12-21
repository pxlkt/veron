//! src/registry.rs: the windows there are, and what is asked of them.
import type { Placement } from "../contract.ts";
import { M, type Matrix, type Pair, type ZOrder } from "./geom.ts";
import { Desktop } from "./mod.ts";
import * as theater from "./shell/theater.ts";

export type Mode = "Fullscreen" | "Maximized";
export type Event =
  | { Mapped: number }
  | { Unmapped: number }
  | { Requested: [number, Mode, boolean] };
export type Command =
  | { Size: [number, number, number] }
  | { Focus: number | null }
  | { Close: number }
  | { Respond: [number, Mode, boolean] };
export interface Window {
  id: number;
  app: string;
  title: string;
  /** Width and height. */
  geometry: Pair;
  minimized: boolean;
  /** Presentation, written by `Registry.arrange`: where it is, its size
   *  relative to the client's own, opacity, and curvature. */
  transform: Matrix;
  scale: number;
  opacity: number;
  curve: number;
  order: ZOrder;
  /** The client's process. */
  pid: number | null;
}
/** Where the window's picture stands. */
export function placement(w: Window): Placement {
  const [width, height] = w.geometry;
  return {
    pose: w.transform,
    size: [width * M * w.scale, height * M * w.scale],
    curve: w.curve,
  };
}
export class Registry {
  windows = new Map<number, Window>();
  private next = 0;
  desktop = new Desktop();
  private queue: Event[] = [];
  commands: Command[] = [];
  /** The window last given keyboard focus. */
  private focus: number | null = null;
  /** `stage` puts the windows where they are outside theater, as
   *  src/ui/stage.rs does in Rust. */
  constructor(private stage: (r: Registry) => void) {}
  /** Present every window for the current frame time. */
  arrange(): void {
    this.stage(this);
    theater.apply(this);
  }
  /** Whether a laser can point at the window now. */
  reachable(id: number): boolean {
    const t = this.desktop.shell.theater;
    return !this.windows.get(id)!.minimized && !t.hides(id) && !t.watching();
  }
  emit(e: Event): void {
    this.queue.push(e);
  }
  events(): Event[] {
    return this.queue.splice(0);
  }
  /** The window with keyboard focus, while it is open. */
  focused(): number | null {
    return this.focus !== null && this.windows.has(this.focus) ? this.focus : null;
  }
  command(c: Command): void {
    if ("Focus" in c) this.focus = c.Focus;
    this.commands.push(c);
  }
  minimize(id: number, on: boolean): void {
    const w = this.windows.get(id);
    if (!w || w.minimized === on) return;
    w.minimized = on;
    if (on && this.focus === id) this.command({ Focus: null });
    this.arrange();
  }
  requestSize(id: number, w: number, h: number): void {
    this.command({ Size: [id, w, h] });
  }
  /** `refresh` in Rust, for a window that is new. */
  open(app: string, title: string, size: Pair, pid: number | null = null): number {
    const id = ++this.next;
    const nowhere: Matrix = [
      [0, 0, 0, 0],
      [0, 0, 0, 0],
      [0, 0, 0, 0],
    ];
    this.windows.set(id, {
      id,
      app,
      title,
      geometry: size,
      minimized: false,
      transform: nowhere,
      scale: 1,
      opacity: 0,
      curve: 0,
      order: "Window",
      pid,
    });
    if (this.desktop.shell.theater.active()) theater.opened(this, id, size);
    else this.desktop.layout.setSize(id, size);
    this.arrange();
    this.emit({ Mapped: id });
    return id;
  }
  /** And for one that has another size now. */
  resize(id: number, size: Pair): void {
    const w = this.windows.get(id)!;
    if (w.geometry[0] === size[0] && w.geometry[1] === size[1]) return;
    w.geometry = size;
    const t = this.desktop.shell.theater;
    if (!t.isMini(id) && t.screen !== id) this.desktop.layout.setSize(id, size);
    this.arrange();
  }
  remove(id: number): void {
    if (!this.windows.delete(id)) return;
    this.desktop.layout.remove(id);
    this.arrange();
    this.emit({ Unmapped: id });
  }
}
