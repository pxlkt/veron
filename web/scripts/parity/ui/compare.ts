//! Tells what differs between two looks, and where.
import type { Look } from "./play.ts";

export interface Difference {
  /** The surface, or what else it is, and where in it. */
  at: string;
  rust?: unknown;
  here?: unknown;
}
/** Rust counts in singles. */
const NEAR = 2e-4;
/** Kept only here. */
const OWN = ["stamp"];

/** The first thing that differs inside two values, or null. */
function first(rust: unknown, here: unknown, at: string): Difference | null {
  if (typeof rust === "number" && typeof here === "number") {
    const most = NEAR * Math.max(1, Math.abs(rust), Math.abs(here));
    return Math.abs(rust - here) <= most ? null : { at, rust, here };
  }
  if (Array.isArray(rust) && Array.isArray(here)) {
    for (let i = 0; i < Math.max(rust.length, here.length); i++) {
      if (i >= rust.length || i >= here.length)
        return { at: `${at}[${i}]`, rust: rust[i], here: here[i] };
      const found = first(rust[i], here[i], `${at}[${i}]`);
      if (found) return found;
    }
    return null;
  }
  if (rust && here && typeof rust === "object" && typeof here === "object") {
    const [a, b] = [rust, here] as Record<string, unknown>[];
    for (const key of new Set([...Object.keys(a!), ...Object.keys(b!)])) {
      if (OWN.includes(key)) continue;
      const found = first(a![key] ?? null, b![key] ?? null, `${at}.${key}`);
      if (found) return found;
    }
    return null;
  }
  return rust === here ? null : { at, rust, here };
}
const alike = (a: unknown, b: unknown) => first(a, b, "") === null;

/** Lists of things drawn or pressed one after another: what one side has more
 *  of is told of as that, and the rest is still compared. */
function* list(rust: unknown[], here: unknown[], at: string): Generator<Difference> {
  if (rust.length === here.length) {
    for (const [i, one] of rust.entries()) {
      const found = first(one, here[i], `${at}[${i}]`);
      if (found) yield { ...found, at: `${found.at}${named(one)}` };
    }
    return;
  }
  // The longest run of both, one from the other.
  const longest = Array.from({ length: rust.length + 1 }, () => Array(here.length + 1).fill(0));
  for (let i = rust.length - 1; i >= 0; i--) {
    for (let k = here.length - 1; k >= 0; k--) {
      longest[i]![k] = alike(rust[i], here[k])
        ? longest[i + 1]![k + 1] + 1
        : Math.max(longest[i + 1]![k], longest[i]![k + 1]);
    }
  }
  let [i, k] = [0, 0];
  while (i < rust.length || k < here.length) {
    if (i < rust.length && k < here.length && alike(rust[i], here[k])) [i, k] = [i + 1, k + 1];
    else if (k >= here.length || (i < rust.length && longest[i + 1]![k] >= longest[i]![k + 1]))
      yield { at: `${at}[${i}] only in Rust`, rust: rust[i++] };
    else yield { at: `${at}[${k}] only here`, here: here[k++] };
  }
}
/** What an item says, for whoever looks for it. */
function named(item: unknown): string {
  const { Text, action } = (item ?? {}) as { Text?: { text: string }; action?: unknown };
  return Text ? ` "${Text.text}"` : action ? ` ${JSON.stringify(action)}` : "";
}
export function* differences(rust: Look, here: Look): Generator<Difference> {
  const keys = (look: Look): string[] => look.surfaces.map((s: Look) => s.key);
  const [there, drawn] = [keys(rust), keys(here)];
  for (const key of there.filter((k) => !drawn.includes(k))) yield { at: `${key} only in Rust` };
  for (const key of drawn.filter((k) => !there.includes(k))) yield { at: `${key} only here` };
  if (there.length === drawn.length && there.join() !== drawn.join())
    yield { at: "order of surfaces", rust: there, here: drawn };
  for (const surface of rust.surfaces) {
    const other = here.surfaces.find((s: Look) => s.key === surface.key);
    if (!other) continue;
    const { items, regions, ...rest } = surface;
    for (const key of Object.keys(rest)) {
      const found = first(rest[key], other[key], `${surface.key} ${key}`);
      if (found) yield found;
    }
    yield* list(items, other.items, `${surface.key} items`);
    yield* list(regions, other.regions, `${surface.key} regions`);
  }
  for (const [i, w] of rust.windows.entries()) {
    const found = first(w, here.windows[i], `window ${w.id}`);
    if (found) yield found;
  }
  for (const [i, { met }] of rust.touches.entries()) {
    const found = first(met, here.touches[i], `touch ${i}`);
    if (found) yield found;
  }
  // Where a window opens is up to the desktop, which is not here.
  const cues = (look: Look) =>
    look.cues.map(([name, hand, at]: Look) => (name === "open" ? [name, hand] : [name, hand, at]));
  yield* list(cues(rust), cues(here), "cues ");
  yield* list(rust.commands, here.commands, "commands ");
  for (const key of [
    "world",
    "glowing",
    "amount",
    "watching",
    "environment",
    "shade",
    "frame",
    "previews",
  ]) {
    const found = first(rust[key], here[key], key);
    if (found) yield found;
  }
}
