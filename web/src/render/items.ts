//! What can be taken along in a room, as whoever has it on is seen with it:
//! src/model.vert and src/model.frag, and the meshes that
//! src/environment/world/export.rs writes.
import type { Matrix, Prop, World } from "../contract.ts";
import { modelFrag, modelVert } from "../../generated/shaders.ts";
import { linkProgram } from "./gl.ts";
import { type Fov, PROP_FLOOR, clipMatrix } from "./math.ts";
import { meshFile, weaver } from "./meshes.ts";
import { WORLDS } from "./worlds.ts";

const MAGIC = 0x56524931; // VRI1
/** What a meter is in there. */
const PLACES = 4096;
const MESH_URL = new URL("../../generated/items.bin", import.meta.url).href;

interface Shape {
  vao: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
  count: number;
}
export class ItemRenderer {
  asked = false;
  private loading: Promise<void> | null = null;
  private shapes = new Map<World, Shape[]>();
  private program: WebGLProgram | null = null;
  private clipAt: WebGLUniformLocation | null = null;
  private viewAt: WebGLUniformLocation | null = null;
  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);
  constructor(
    private readonly gl: WebGL2RenderingContext,
    private readonly reversedZ: boolean,
  ) {}

  prepare(): Promise<void> {
    this.asked = true;
    this.loading ??= this.load();
    // Whoever stays in the room asks for them again before long.
    this.loading.catch(() =>
      setTimeout(() => {
        this.loading = null;
        this.asked = false;
      }, 5000),
    );
    return this.loading;
  }
  private async load(): Promise<void> {
    const file = await meshFile(MESH_URL, MAGIC);
    const { gl } = this;
    this.program = linkProgram(gl, modelVert, modelFrag, "items");
    this.clipAt = gl.getUniformLocation(this.program, "p.clip[0]");
    this.viewAt = gl.getUniformLocation(this.program, "p.view[0]");
    const view = new DataView(file);
    let at = 4;
    for (const [world, { items }] of Object.entries(WORLDS)) {
      const all = items.map((): Shape => {
        const [corners, count] = [view.getUint32(at, true), view.getUint32(at + 4, true)];
        const woven = weaver(file, at + 8);
        at += 8 + corners * 24 + count * 4;
        const streams = [
          [woven(new Float32Array(corners * 3), 3, PLACES), 3, gl.FLOAT, false],
          [woven(new Int16Array(corners * 4), 4), 4, gl.SHORT, true],
          [woven(new Uint8Array(corners * 4), 4), 4, gl.UNSIGNED_BYTE, true],
        ] as const;
        const vao = gl.createVertexArray()!;
        gl.bindVertexArray(vao);
        const buffer = (kind: number, data: ArrayBufferView<ArrayBuffer>) => {
          const made = gl.createBuffer()!;
          gl.bindBuffer(kind, made);
          gl.bufferData(kind, data, gl.STATIC_DRAW);
          return made;
        };
        const buffers = streams.map(([data, wide, kind, whole], i) => {
          const made = buffer(gl.ARRAY_BUFFER, data);
          gl.enableVertexAttribArray(i);
          gl.vertexAttribPointer(i, wide, kind, whole, 0, 0);
          return made;
        });
        buffers.push(buffer(gl.ELEMENT_ARRAY_BUFFER, woven(new Uint32Array(count), 1)));
        gl.bindVertexArray(null);
        gl.bindBuffer(gl.ARRAY_BUFFER, null);
        return { vao, buffers, count };
      });
      this.shapes.set(world as World, all);
    }
  }
  draw(worn: Prop[], viewPose: Matrix, fov: Fov, shade: number): void {
    const { gl, clip, seen } = this;
    if (!this.program) return;
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.program);
    for (const { world, item, pose } of worn) {
      const shape = this.shapes.get(world)?.[item];
      if (!shape) continue;
      clipMatrix(viewPose, fov, pose, this.reversedZ, clip, seen);
      seen[11] = PROP_FLOOR + (1 - PROP_FLOOR) * Math.min(Math.max(shade, 0), 1);
      gl.uniform4fv(this.clipAt, clip);
      gl.uniform4fv(this.viewAt, seen);
      gl.bindVertexArray(shape.vao);
      gl.drawElements(gl.TRIANGLES, shape.count, gl.UNSIGNED_INT, 0);
    }
    gl.bindVertexArray(null);
  }
  dispose(): void {
    const { gl } = this;
    for (const { vao, buffers } of [...this.shapes.values()].flat()) {
      for (const buffer of buffers) gl.deleteBuffer(buffer);
      gl.deleteVertexArray(vao);
    }
    this.shapes.clear();
    if (this.program) gl.deleteProgram(this.program);
  }
}
