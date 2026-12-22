import { describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { readMesh } from "../../src/render/hall.ts";
import { MATERIALS } from "../../src/render/materials.ts";
import { LAND_DIR, landSources } from "../land.ts";
import * as shaders from "../../generated/shaders.ts";

const GENERATED = resolve(dirname(import.meta.path), "../../generated");
const ROOMS = resolve(dirname(import.meta.path), "../../../rooms");

describe("sync/rooms", () => {
  test("worlds.json contains every room with its plan and screens", () => {
    const raw = readFileSync(join(GENERATED, "worlds.json"), "utf8");
    const worlds = JSON.parse(raw);
    expect(Object.keys(worlds)).toEqual(["Cinema", "Penthouse", "Lake"]);
    for (const key of ["Cinema", "Penthouse", "Lake"] as const) {
      const w = worlds[key];
      expect(typeof w.name).toBe("string");
      expect(typeof w.hasDaylight).toBe("boolean");
      expect(w.plan.outline.length).toBeGreaterThanOrEqual(4);
      expect(w.plan.seats.length).toBeGreaterThanOrEqual(3);
      expect(w.plan.home).toBeGreaterThanOrEqual(0);
      expect(w.plan.home).toBeLessThan(w.plan.seats.length);
      expect(w.plan.ground.floors.length).toBeGreaterThanOrEqual(1);
      for (const p of w.plan.parts) {
        expect(p.stage.length).toBeGreaterThanOrEqual(4);
        expect(p.across).toHaveLength(2);
        expect(p.screen.center).toHaveLength(3);
        expect(p.screen.half).toHaveLength(2);
        expect(p.screen.angles).toHaveLength(3);
      }
      for (const s of w.plan.seats) {
        expect(w.plan.parts[s.part]).toBeDefined();
        expect(typeof s.row).toBe("string");
        expect(typeof s.number).toBe("number");
        expect(s.eye).toHaveLength(3);
        expect(s.shape.length).toBeGreaterThanOrEqual(4);
      }
    }
  });

  test("the rooms' meshes are read to their ends", () => {
    for (const room of ["cinema", "penthouse", "cabin"]) {
      const file = Bun.gunzipSync(readFileSync(join(ROOMS, room, "mesh.gz")));
      const mesh = readMesh(file.buffer as ArrayBuffer);
      const vertices = mesh.streams[0]!.byteLength / 12;
      expect(file.byteLength).toBe(32 + mesh.clusters.length * 32 + vertices * 44 + mesh.indices.length * 4);
      expect(mesh.indices.every((i) => i < vertices)).toBe(true);
      expect(mesh.layers.every((l) => l < MATERIALS.length)).toBe(true);
      // Every triangle is in one cluster, in order.
      let next = 0;
      for (const cluster of mesh.clusters) {
        expect(cluster.first).toBe(next);
        next += cluster.count;
      }
      expect(next).toBe(mesh.indices.length);
    }
  });

  test("the browser's pictures of the rooms are of those veron has", () => {
    const made = JSON.parse(readFileSync(join(ROOMS, "../web/assets/rooms/sources.json"), "utf8"));
    const now = Object.fromEntries(
      [...new Bun.Glob("*/*.jpg").scanSync(ROOMS)].map((file) => [
        file,
        createHash("sha256").update(readFileSync(join(ROOMS, file))).digest("hex"),
      ]),
    );
    // If not: `bun run rooms`.
    expect(made).toEqual(now);
  });

  test("the lake's mesh is as long as it says", () => {
    const buf = Buffer.from(Bun.gunzipSync(readFileSync(join(GENERATED, "lake.bin"))));
    expect(buf.subarray(0, 4).toString("ascii")).toBe("VRP3");
    const [vertices, ...passes] = [4, 8, 12, 16, 20, 24].map((at) => buf.readUInt32LE(at));
    const indices = passes.reduce((a, b) => a + b);
    expect(passes.every((n) => n > 0 && n % 3 === 0)).toBe(true);
    expect(buf.byteLength).toBe(28 + vertices! * 24 + indices * 4);
  });

  test("the land was drawn by the shaders as they are", () => {
    const { sha256 } = JSON.parse(readFileSync(join(LAND_DIR, "sources.json"), "utf8"));
    // If not: `bun run land`.
    expect(sha256).toBe(landSources());
  });

  test("transpiled shaders are valid GLSL ES 3.00 text", () => {
    for (const [name, src] of Object.entries(shaders)) {
      if (typeof src !== "string") continue;
      expect(src.startsWith("#version 300 es\n")).toBe(true);
      expect(src).not.toContain("push_constant");
      expect(src).not.toContain("#include");
      expect(src).not.toContain("gl_VertexIndex");
      expect(src).not.toContain("gl_GlobalInvocationID");
      expect(src).not.toContain("imageStore");
      expect(src).not.toContain("imageLoad");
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
