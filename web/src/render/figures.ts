//! src/vulkan/figure.rs: what people wear on the graphics card. A model's
//! vertices are there once; each frame brings its bones, and the vertices its
//! face has moved.
import type { Matrix, Mirror, Person, View, Wear } from "../contract.ts";
import { STYLES } from "../avatar/folder.ts";
import { BONES, CORNER, type Model, type Part, REST } from "../avatar/model.ts";
import { figureFrag, figureVert } from "../../generated/shaders.ts";
import {
  type Caps,
  type EyeTarget,
  createEyeTarget,
  createTexture2D,
  disposeEyeTarget,
  linkProgram,
} from "./gl.ts";
import { type Fov, PROP_FLOOR, clipMatrix } from "./math.ts";

/** What nobody has had on for this many frames goes. */
const GOES = 300;
const SAMPLES = 4;

interface Mesh {
  /** The corners as they are at rest, which most of those who wear it need. */
  corners: WebGLBuffer;
  rest: WebGLBuffer;
  indices: WebGLBuffer;
}
interface Worn {
  bones: WebGLBuffer;
  /** What the morphs were that its corners are of. */
  morphs: number[];
  parts: {
    vao: WebGLVertexArrayObject;
    own: WebGLBuffer | null;
    corners: Float32Array | null;
    /** What is drawn of it, if not all, and how many indices that is. */
    left: WebGLBuffer | null;
    count: number;
    /** How many of those are what goes with the lower arms, which come
     *  first. */
    near: number;
  }[];
}
/** What is made of something, until it has not been seen for a while. */
class Kept<K extends object, V> {
  private all = new Map<K, { made: V; seen: number }>();
  constructor(
    private make: (of: K) => V,
    private drop: (made: V) => void,
  ) {}
  of(key: K, now: number): V {
    let one = this.all.get(key);
    if (!one) this.all.set(key, (one = { made: this.make(key), seen: now }));
    one.seen = now;
    return one.made;
  }
  /** Drop what was last seen before this. */
  tidy(before: number): void {
    for (const [key, { made, seen }] of this.all) {
      if (seen >= before) continue;
      this.drop(made);
      this.all.delete(key);
    }
  }
}
/** These of a part's indices with those of the lower arms first, and how many
 *  that are. */
function nearFirst(
  { rest }: Part,
  indices: Uint32Array<ArrayBuffer>,
  near: boolean[],
): [Uint32Array<ArrayBuffer>, number] {
  const goes = (v: number) => {
    let most = 0;
    for (let k = 1; k < 4; k++)
      if (rest[v * REST + 12 + k]! >= rest[v * REST + 12 + most]!) most = k;
    return near[rest[v * REST + 8 + most]!];
  };
  const [first, others]: [number[], number[]] = [[], []];
  for (let i = 0; i < indices.length; i += 3) {
    const corners = indices.subarray(i, i + 3);
    (corners.every(goes) ? first : others).push(...corners);
  }
  if (!first.length) return [indices, 0];
  return [new Uint32Array([...first, ...others]), first.length];
}
export class Figures {
  private program: WebGLProgram;
  private clip: WebGLUniformLocation | null;
  private view: WebGLUniformLocation | null;
  private color: WebGLUniformLocation | null;
  private blank: WebGLTexture;
  private shapes: Kept<Model, Mesh[]>;
  private pictures: Kept<ImageBitmap, WebGLTexture>;
  private wears: Kept<Wear, Worn>;
  private frame = 0;
  private mirror: EyeTarget | null = null;
  private scratch = [new Float32Array(16), new Float32Array(12), new Float32Array(12)] as const;

  constructor(
    private gl: WebGL2RenderingContext,
    private caps: Caps,
    private depthState: () => void,
  ) {
    this.program = linkProgram(gl, figureVert, figureFrag, "figure");
    this.clip = gl.getUniformLocation(this.program, "p.clip[0]");
    this.view = gl.getUniformLocation(this.program, "p.view[0]");
    this.color = gl.getUniformLocation(this.program, "p.color");
    gl.uniformBlockBinding(this.program, gl.getUniformBlockIndex(this.program, "Bones"), 0);
    gl.useProgram(this.program);
    gl.uniform1i(gl.getUniformLocation(this.program, "skin"), 0);
    this.blank = createTexture2D(gl, 1, 1);
    gl.bindTexture(gl.TEXTURE_2D, this.blank);
    const white = new Uint8Array(4).fill(255);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, white);
    this.shapes = new Kept(
      (model) => model.parts.map((p) => this.mesh(p)),
      (meshes) => {
        for (const { corners, rest, indices } of meshes)
          for (const buffer of [corners, rest, indices]) gl.deleteBuffer(buffer);
      },
    );
    this.pictures = new Kept(
      (image) => this.texture(image),
      (texture) => gl.deleteTexture(texture),
    );
    this.wears = new Kept(
      (wear) => this.wear(wear),
      ({ bones, parts }) => {
        gl.deleteBuffer(bones);
        for (const { vao, own, left } of parts) {
          gl.deleteVertexArray(vao);
          gl.deleteBuffer(own);
          gl.deleteBuffer(left);
        }
      },
    );
  }
  private buffer(target: number, data: BufferSource | number, usage: number): WebGLBuffer {
    const { gl } = this;
    const buffer = gl.createBuffer()!;
    gl.bindBuffer(target, buffer);
    if (typeof data === "number") gl.bufferData(target, data, usage);
    else gl.bufferData(target, data, usage);
    return buffer;
  }
  private mesh(p: Part): Mesh {
    const { gl } = this;
    // Which vertex array has its indices is said later.
    gl.bindVertexArray(null);
    return {
      corners: this.buffer(gl.ARRAY_BUFFER, p.corners, gl.STATIC_DRAW),
      rest: this.buffer(gl.ARRAY_BUFFER, p.rest, gl.STATIC_DRAW),
      indices: this.buffer(gl.ELEMENT_ARRAY_BUFFER, p.indices, gl.STATIC_DRAW),
    };
  }
  /** With every smaller size of it, so that it is calm from afar. */
  private texture(image: ImageBitmap): WebGLTexture {
    const { gl } = this;
    const texture = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, image);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return texture;
  }
  private wear({ model, left: lefts, near }: Wear): Worn {
    const { gl } = this;
    const meshes = this.shapes.of(model, this.frame);
    const parts = model.parts.map((part, i) => {
      const { corners, rest, indices } = meshes[i]!;
      const moves = part.moved.some((m) => m.at.length > 0);
      const own = moves ? this.buffer(gl.ARRAY_BUFFER, part.corners, gl.DYNAMIC_DRAW) : null;
      const [some, first] = nearFirst(part, lefts[i] ?? part.indices, near);
      // Which vertex array has them is said below.
      gl.bindVertexArray(null);
      const other = some !== part.indices;
      const left = other ? this.buffer(gl.ELEMENT_ARRAY_BUFFER, some, gl.STATIC_DRAW) : null;
      const vao = gl.createVertexArray()!;
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, own ?? corners);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, CORNER * 4, 0);
      gl.vertexAttribPointer(1, 3, gl.FLOAT, false, CORNER * 4, 12);
      gl.bindBuffer(gl.ARRAY_BUFFER, rest);
      gl.vertexAttribPointer(2, 2, gl.FLOAT, false, REST, 0);
      gl.vertexAttribIPointer(3, 4, gl.UNSIGNED_BYTE, REST, 8);
      gl.vertexAttribPointer(4, 4, gl.UNSIGNED_BYTE, true, REST, 12);
      for (let k = 0; k < 5; k++) gl.enableVertexAttribArray(k);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, left ?? indices);
      gl.bindVertexArray(null);
      return {
        vao,
        own,
        corners: moves ? new Float32Array(part.corners.length) : null,
        left,
        count: some.length,
        near: first,
      };
    });
    return {
      bones: this.buffer(gl.UNIFORM_BUFFER, BONES * 48, gl.DYNAMIC_DRAW),
      morphs: model.morphs.map(() => 0),
      parts,
    };
  }
  /** Take in how all of these are now. Once a frame, before anyone is drawn. */
  prepare(people: readonly Person[]): void {
    this.frame += 1;
    for (const { worn } of people) for (const wear of worn) this.update(wear);
    if (this.frame % 60 === 0)
      for (const kept of [this.wears, this.shapes, this.pictures]) kept.tidy(this.frame - GOES);
  }
  private update(wear: Wear): void {
    const { gl } = this;
    const { model, morphs, skins, bones } = wear;
    this.shapes.of(model, this.frame);
    for (const { picture } of skins) if (picture) this.pictures.of(picture, this.frame);
    const worn = this.wears.of(wear, this.frame);
    gl.bindBuffer(gl.UNIFORM_BUFFER, worn.bones);
    gl.bufferSubData(gl.UNIFORM_BUFFER, 0, bones);
    const changed = morphs.flatMap((by, i) => (by === worn.morphs[i] ? [] : [i]));
    if (!changed.length) return;
    worn.morphs = [...morphs];
    for (const [i, { own, corners }] of worn.parts.entries()) {
      const part = model.parts[i]!;
      if (!own || !corners || !changed.some((m) => part.moved[m]!.at.length)) continue;
      corners.set(part.corners);
      for (const [m, by] of morphs.entries()) {
        if (!by) continue;
        const { at, by: off } = part.moved[m]!;
        for (let v = 0; v < at.length; v++) {
          const to = at[v]! * CORNER;
          for (let k = 0; k < CORNER; k++) corners[to + k]! += off[v * CORNER + k]! * by;
        }
      }
      gl.bindBuffer(gl.ARRAY_BUFFER, own);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, corners);
    }
  }
  /** Everything solid, then what shows it through. `brightness` is the
   *  room's. Of `near` there are only the lower arms. */
  draw(people: readonly Person[], pose: Matrix, fov: Fov, brightness: number, near = false): void {
    const shade = PROP_FLOOR + (1 - PROP_FLOOR) * Math.min(Math.max(brightness, 0), 1);
    this.paint(people, pose, fov, shade, false, near);
  }
  /** `over` has it upside down, as pictures are kept with their top first. */
  private paint(
    people: readonly Person[],
    from: Matrix,
    fov: Fov,
    shade: number,
    over: boolean,
    near = false,
  ): void {
    const { gl } = this;
    const [clip, seen, view] = this.scratch;
    gl.useProgram(this.program);
    gl.activeTexture(gl.TEXTURE0);
    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
    gl.frontFace(over ? gl.CW : gl.CCW);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    for (const clear of [false, true]) {
      if (clear) gl.enable(gl.BLEND);
      else gl.disable(gl.BLEND);
      gl.depthMask(!clear);
      for (const { worn, pose } of people) {
        clipMatrix(from, fov, pose, this.caps.clipControl !== null, clip, seen);
        if (over) for (let i = 4; i < 8; i++) clip[i] = -clip[i]!;
        gl.uniform4fv(this.clip, clip);
        view.set(seen);
        view[11] = shade;
        for (const wear of worn) this.one(wear, clear, view, near);
      }
    }
    gl.bindVertexArray(null);
    gl.frontFace(gl.CCW);
    gl.depthMask(true);
  }
  private one(wear: Wear, clear: boolean, view: Float32Array, near: boolean): void {
    const { gl } = this;
    const { bones, parts } = this.wears.of(wear, this.frame);
    gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, bones);
    for (const [i, { look, picture }] of wear.skins.entries()) {
      const { vao, ...part } = parts[i]!;
      const count = near ? part.near : part.count;
      if (look.solid < 1 !== clear || look.solid <= 0 || !count) continue;
      view[3] = STYLES.indexOf(look.look);
      view[7] = (look.holes ? 1 : 0) + (look.thin ? 2 : 0);
      gl.uniform4fv(this.view, view);
      gl.uniform4f(this.color, ...look.color, look.solid);
      const skin = picture ? this.pictures.of(picture, this.frame) : this.blank;
      gl.bindTexture(gl.TEXTURE_2D, skin);
      gl.bindVertexArray(vao);
      gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, 0);
    }
  }
  /** Someone on their own with nothing round them, the top of them first. */
  private alone(target: EyeTarget, person: Person, { pose, fov }: View): void {
    const { gl } = this;
    const { width, height } = target;
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.msaaFbo);
    gl.disable(gl.SCISSOR_TEST);
    gl.viewport(0, 0, width, height);
    this.depthState();
    gl.depthMask(true);
    gl.colorMask(true, true, true, true);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    this.paint([person], pose, fov, 1, true);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.msaaFbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, target.resolveFbo);
    const all = [0, 0, width, height] as const;
    gl.blitFramebuffer(...all, ...all, gl.COLOR_BUFFER_BIT, gl.NEAREST);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }
  private target(width: number, height: number): EyeTarget {
    const { gl } = this;
    const samples = Math.min(SAMPLES, this.caps.maxSamples);
    return createEyeTarget(gl, width, height, samples, gl.DEPTH_COMPONENT24);
  }
  /** The picture of us, which `prepare` has heard of too. */
  reflect(mirror: Mirror | null | undefined): void {
    if (!mirror) {
      if (this.mirror) disposeEyeTarget(this.gl, this.mirror);
      this.mirror = null;
      return;
    }
    this.mirror ??= this.target(...mirror.size);
    this.alone(this.mirror, mirror.person, mirror.view);
  }
  reflection(): WebGLTexture | null {
    return this.mirror?.resolveTex ?? null;
  }
  photograph(person: Person, view: View, size: number): CanvasImageSource {
    const { gl } = this;
    for (const wear of person.worn) this.update(wear);
    const target = this.target(size, size);
    this.alone(target, person, view);
    const rgba = new Uint8ClampedArray(size * size * 4);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.resolveFbo);
    gl.readPixels(0, 0, size, size, gl.RGBA, gl.UNSIGNED_BYTE, rgba);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    disposeEyeTarget(gl, target);
    // What is see-through has taken its share of the light already.
    for (let i = 0; i < rgba.length; i += 4) {
      const a = Math.max(rgba[i + 3]!, 1);
      for (let k = i; k < i + 3; k++) rgba[k] = (rgba[k]! * 255) / a;
    }
    const canvas = new OffscreenCanvas(size, size);
    canvas.getContext("2d")!.putImageData(new ImageData(rgba, size, size), 0, 0);
    return canvas;
  }
  dispose(): void {
    const { gl } = this;
    for (const kept of [this.wears, this.shapes, this.pictures]) kept.tidy(Infinity);
    this.reflect(null);
    gl.deleteTexture(this.blank);
    gl.deleteProgram(this.program);
  }
}
