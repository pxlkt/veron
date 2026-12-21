import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import * as shaders from "../../generated/shaders.ts";

const GENERATED = resolve(dirname(import.meta.path), "../../generated");

describe("sync/rooms", () => {
  test("worlds.json contains all four rooms with plans and screens", () => {
    const raw = readFileSync(join(GENERATED, "worlds.json"), "utf8");
    const worlds = JSON.parse(raw);
    expect(Object.keys(worlds)).toEqual(["Cinema", "Deck", "Living", "Bedroom"]);
    for (const key of ["Cinema", "Deck", "Living", "Bedroom"] as const) {
      const w = worlds[key];
      expect(typeof w.name).toBe("string");
      expect(typeof w.inPenthouse).toBe("boolean");
      expect(typeof w.level).toBe("boolean");
      expect(w.plan.outline.length).toBeGreaterThanOrEqual(4);
      expect(w.plan.stage.length).toBeGreaterThanOrEqual(4);
      expect(w.plan.seats.length).toBeGreaterThanOrEqual(3);
      expect(w.plan.home).toBeGreaterThanOrEqual(0);
      expect(w.plan.home).toBeLessThan(w.plan.seats.length);
      expect(w.screen.center).toHaveLength(3);
      expect(w.screen.half).toHaveLength(2);
      expect(w.screen.angles).toHaveLength(3);
      for (const s of w.plan.seats) {
        expect(typeof s.row).toBe("string");
        expect(typeof s.number).toBe("number");
        expect(s.eye).toHaveLength(3);
        expect(s.shape.length).toBeGreaterThanOrEqual(4);
      }
    }
  });

  test("exported mesh binaries have valid VRM3 headers", () => {
    for (const name of ["cinema.bin", "deck.bin", "living.bin", "bedroom.bin"]) {
      const path = join(GENERATED, name);
      expect(existsSync(path)).toBe(true);
      const buf = readFileSync(path);
      expect(buf.subarray(0, 4).toString("ascii")).toBe("VRM3");
      const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
      const vcount = view.getUint32(4, true);
      const icount = view.getUint32(8, true);
      const ccount = view.getUint32(12, true);
      const flags = view.getUint32(24, true);
      const idxBytes = (flags & 1) !== 0 ? 2 : 4;
      const matPadded = (vcount + 3) & ~3;
      expect(vcount).toBeGreaterThan(1000);
      expect(icount % 3).toBe(0);
      expect(ccount).toBeGreaterThan(5);
      expect(buf.byteLength).toBe(32 + ccount * 36 + vcount * 28 + matPadded + icount * idxBytes);
    }
  });

  test("transpiled shaders are valid GLSL ES 3.00 text", () => {
    for (const [name, src] of Object.entries(shaders)) {
      expect(src.startsWith("#version 300 es\n")).toBe(true);
      expect(src).not.toContain("push_constant");
      expect(src).not.toContain("#include");
      expect(src).not.toContain("gl_VertexIndex");
      expect(src).not.toContain("gl_GlobalInvocationID");
      expect(src).not.toContain("imageStore");
      expect(src).not.toContain("imageSize");
      expect(src).not.toContain("tiles[k]");
      if (name.endsWith("Frag")) {
        expect(src).not.toMatch(/layout\s*\(\s*location\s*=\s*\d+\s*\)\s*(?:flat\s+)?in\b/);
      }
      if (name.endsWith("Vert")) {
        expect(src).not.toMatch(/layout\s*\(\s*location\s*=\s*\d+\s*\)\s*(?:flat\s+)?out\b/);
      }
    }
  });
});
