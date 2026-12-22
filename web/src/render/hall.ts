//! The Marquee and the penthouse, drawn by veron's own shaders. How light
//! spreads in them was worked out beforehand: src/environment/world/bake.rs
//! wrote the meshes, and the pictures of the light by its kinds, of which
//! assets/rooms has smaller ones. They are added up for the time of day and
//! the house lights whenever those change.
import type { Matrix, Room, Sky, World } from "../contract.ts";
import { roomFrag, roomLightFrag, roomRoundFrag, roomVert, roomWayFrag } from "../../generated/shaders.ts";
import {
  FULLSCREEN_VERT,
  type RenderTarget2D,
  createRenderTarget2D,
  createTexture2D,
  disposeRenderTarget2D,
  linkProgram,
} from "./gl.ts";
import { drawHeavens, fill } from "./heavens.ts";
import { type Fov, clipMatrix, within } from "./math.ts";
import { WORLDS } from "./worlds.ts";

export type HallWorld = Exclude<World, "Lake">;

/** As World counts them in src/environment/world.rs. */
const ROOMS: Record<HallWorld, number> = { Cinema: 0, Penthouse: 1 };
/** Kinds of light: day, dusk, night and lamps, and then the film's from the
 *  screen of each part of the room. The cinema has no sky. */
const KINDS = 4;
const KINDS_OF = (world: HallWorld): number[] => (world === "Cinema" ? [2, 3] : [0, 1, 2, 3]);
/** Pixels across the light, where it comes from, and each part of the room all
 *  round. */
const LIGHT = 1024;
const WAY = 512;
const ROUND = 256;
/** As Layer in src/environment/world/finish.rs. */
export const MATERIALS = [
  "velvet", "leather", "quilt", "carpet", "walnut", "parquet", "deck", "plaster", "linen",
  "teddy", "wool", "concrete", "marble", "metal", "leaf",
];
const TILE = 512;
/** Sky and Beacon of Kind there, between which is all that is far off. */
const FAR_KINDS = [3, 6] as const;
const ANISOTROPY = 4;
/** As in src/environment/interior.rs. */
const WEST = [-0.584, -0.811] as const;
/** Milliseconds between two pictures of light that changes. */
const FRAME = 32;
/** The textures of room.frag, each at the unit of its place here. */
const SAMPLERS = ["film", "lit", "way", "surround", "colors", "reliefs", "heavens"] as const;

const meshUrl = (room: string) => new URL(`../../../rooms/${room}/mesh.gz`, import.meta.url).href;
const roomUrl = (room: string, name: string) =>
  new URL(`../../assets/rooms/${room}/${name}.avif`, import.meta.url).href;
const materialUrl = (name: string) => new URL(`../../assets/materials/${name}.avif`, import.meta.url).href;

async function ask(url: string): Promise<Response> {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`Failed to fetch ${url}: ${answer.status}`);
  return answer;
}

async function picture(url: string): Promise<ImageBitmap> {
  return createImageBitmap(await (await ask(url)).blob(), {
    colorSpaceConversion: "none",
    premultiplyAlpha: "none",
  });
}

const MAGIC = 0x56525232; // VRR2
/** Bytes ahead of the clusters: the magic, three counts and the slots. */
const HEADER = 32;
/** What a meter and a material's picture are in there: ROOM_UNITS in
 *  src/vulkan/raster.rs. */
const PLACES = 4096;
const PICTURES = 2048;

/** Unpacked, unless whoever served it has seen to that. */
async function meshFile(url: string): Promise<ArrayBuffer> {
  const file = await (await ask(url)).arrayBuffer();
  if (new DataView(file).getUint32(0) === MAGIC) return file;
  return new Response(new Blob([file]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
}

type Numbers =
  | Float32Array<ArrayBuffer>
  | Int16Array<ArrayBuffer>
  | Uint16Array<ArrayBuffer>
  | Uint32Array<ArrayBuffer>
  | Int8Array<ArrayBuffer>
  | Uint8Array<ArrayBuffer>;

const ROOM_VERT = roomVert.replace("out vec3 at;", "invariant gl_Position;\nout vec3 at;");
/** Where room.vert has each corner, to the last bit, and no more. */
const DEPTH_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
invariant gl_Position;
struct Params { vec4 clip[4]; };
uniform Params p;
void main(){
    vec4 v=vec4(position,1.);
    gl_Position=vec4(dot(p.clip[0],v),dot(p.clip[1],v),dot(p.clip[2],v),dot(p.clip[3],v));
}`;
const DEPTH_FRAG = `#version 300 es
precision highp float;
out vec4 color;
void main(){color=vec4(0.);}`;

/** Triangles that are near each other. */
export interface Cluster {
  first: number;
  count: number;
  /** Whether it is of the city and the sky, which have a shader of their own. */
  far: boolean;
  /** The corners of a box round it. */
  min: [number, number, number];
  max: [number, number, number];
}

export interface HallMesh {
  /** The materials it is made of. */
  layers: number[];
  clusters: Cluster[];
  /** One array for each attribute of room.vert, by location. */
  streams: ArrayBufferView<ArrayBuffer>[];
  indices: Uint32Array<ArrayBuffer>;
}

/** Reads what `encode` and `each` in src/environment/world/bake.rs write. */
export function readMesh(file: ArrayBuffer): HallMesh {
  const view = new DataView(file);
  if (view.getUint32(0) !== MAGIC) throw new Error("A room's mesh is not VRR2");
  const [vertices, indexCount, clusterCount] = [4, 8, 12].map((at) => view.getUint32(at, true)) as [
    number, number, number,
  ];
  const layers = [...new Uint8Array(file, 16, 16)].filter((l) => l !== 255);
  const clusters: Cluster[] = [];
  let at = HEADER;
  for (let i = 0; i < clusterCount; i++, at += 32) {
    const corner = (from: number): [number, number, number] => [
      view.getFloat32(at + from, true),
      view.getFloat32(at + from + 4, true),
      view.getFloat32(at + from + 8, true),
    ];
    clusters.push({
      first: view.getUint32(at, true),
      count: view.getUint32(at + 4, true),
      far: false,
      min: corner(8),
      max: corner(20),
    });
  }
  // One number of every vertex after the other, as how far it is from the
  // one before, and of all of them the lowest bytes first.
  const bytes = new Uint8Array(file);
  const woven = <T extends Numbers>(out: T, wide: number, unit = 1): T => {
    const each = unit > 1 ? 4 : out.BYTES_PER_ELEMENT;
    const count = out.length / wide;
    for (let part = 0; part < wide; part++, at += count * each) {
      let last = 0;
      for (let i = 0; i < count; i++) {
        let step = 0;
        for (let b = 0; b < each; b++) step |= bytes[at + b * count + i]! << (8 * b);
        last = (last + ((step >>> 1) ^ -(step & 1))) | 0;
        out[i * wide + part] = last / unit;
      }
    }
    return out;
  };
  const position = woven(new Float32Array(vertices * 3), 3, PLACES);
  const place = woven(new Float32Array(vertices * 2), 2, PICTURES);
  const normal = woven(new Int16Array(vertices * 4), 4);
  const lit = woven(new Uint16Array(vertices * 2), 2);
  const along = woven(new Int8Array(vertices * 4), 4);
  const dye = woven(new Uint8Array(vertices * 4), 4);
  const make = woven(new Uint8Array(vertices * 4), 4);
  const indices = woven(new Uint32Array(indexCount), 1);
  for (const cluster of clusters) {
    const kind = make[indices[cluster.first]! * 4 + 1]!;
    cluster.far = kind >= FAR_KINDS[0] && kind <= FAR_KINDS[1];
  }
  // All rooms share one stack of materials here.
  for (let i = 0; i < vertices; i++) make[i * 4] = layers[make[i * 4]!]!;
  return {
    layers,
    clusters,
    streams: [position, place, normal, along, lit, dye, make],
    indices,
  };
}

/** Whether any of a box is within the view that `clip`, by rows, is of. */
export function inView(clip: Float32Array, { min, max }: Cluster): boolean {
  // Of each side of the view, the corner that is farthest in.
  for (let side = 0; side < 5; side++) {
    const row = side >> 1;
    const sign = side & 1 ? -1 : 1;
    const plane = (k: number) => (side === 4 ? clip[12 + k]! : clip[12 + k]! + sign * clip[row * 4 + k]!);
    let sum = plane(3);
    for (let k = 0; k < 3; k++) sum += Math.max(plane(k) * min[k]!, plane(k) * max[k]!);
    if (sum < 0) return false;
  }
  return true;
}

/** Pictures go up as they are. */
function plain(gl: WebGL2RenderingContext): void {
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
}

type Stacks = [colors: WebGLTexture, reliefs: WebGLTexture];
/** What the rooms are made of, one stack of pictures for all of them. */
class Materials {
  /** Of one pixel each: the mean of every picture, and flat. */
  readonly bare: Stacks;
  readonly full: Stacks;
  private readonly asked = new Map<number, Promise<void>>();

  constructor(private readonly gl: WebGL2RenderingContext) {
    this.bare = [this.stack(1), this.stack(1)];
    for (const [i, gray] of [[90, 90, 90, 255], [128, 128, 160, 255]].entries()) {
      gl.bindTexture(gl.TEXTURE_2D_ARRAY, this.bare[i]!);
      const all = new Uint8Array(MATERIALS.flatMap(() => gray));
      gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, 1, 1, MATERIALS.length, gl.RGBA, gl.UNSIGNED_BYTE, all);
    }
    this.full = [this.stack(TILE), this.stack(TILE)];
  }

  private stack(size: number): WebGLTexture {
    const { gl } = this;
    const texture = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
    gl.texStorage3D(gl.TEXTURE_2D_ARRAY, Math.log2(size) + 1, gl.RGBA8, size, size, MATERIALS.length);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    const slanted = gl.getExtension("EXT_texture_filter_anisotropic");
    if (slanted) gl.texParameterf(gl.TEXTURE_2D_ARRAY, slanted.TEXTURE_MAX_ANISOTROPY_EXT, ANISOTROPY);
    return texture;
  }

  /** Done once `full` has all of `layers`. */
  async load(layers: number[]): Promise<void> {
    const missing = layers.filter((l) => !this.asked.has(l));
    if (missing.length > 0) {
      const batch = this.fetch(missing);
      for (const layer of missing) this.asked.set(layer, batch);
      // They can be asked for again.
      batch.catch(() => missing.forEach((l) => this.asked.delete(l)));
    }
    await Promise.all(layers.map((l) => this.asked.get(l)));
  }

  private async fetch(layers: number[]): Promise<void> {
    const pictures = await Promise.all(
      ["", "-relief"].map((kind) => Promise.all(layers.map((l) => picture(materialUrl(MATERIALS[l]! + kind))))),
    );
    const { gl } = this;
    plain(gl);
    gl.activeTexture(gl.TEXTURE0);
    this.full.forEach((texture, kind) => {
      gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
      for (const [i, layer] of layers.entries()) {
        const from = pictures[kind]![i]!;
        gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, layer, TILE, TILE, 1, gl.RGBA, gl.UNSIGNED_BYTE, from);
        from.close();
      }
      gl.generateMipmap(gl.TEXTURE_2D_ARRAY);
    });
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, null);
  }

  dispose(): void {
    for (const t of [...this.bare, ...this.full]) this.gl.deleteTexture(t);
  }
}

/** Adds up the kinds of light, as src/room-*.comp do. */
interface Sum {
  program: WebGLProgram;
  size: WebGLUniformLocation | null;
  room: WebGLUniformLocation | null;
  time: WebGLUniformLocation | null;
  house: WebGLUniformLocation | null;
}
/** One part of a room's shader, see src/surface.glsl. */
type Part = "NEAR" | "FAR" | "LIGHT";
interface Look {
  program: WebGLProgram;
  at: Record<"clip" | "light" | "screen" | "eye" | "orientation", WebGLUniformLocation | null>;
}
/** One room, once it can be drawn. */
interface Hall {
  mesh: HallMesh;
  vao: WebGLVertexArrayObject;
  buffers: WebGLBuffer[];
  near: Look;
  /** The same for a small GPU, once there turns out to be one. */
  small: Look | null;
  /** Of what is outside, where there is an outside. */
  far: Look | null;
  /** By kind, with nothing where the room has none of it; then the film's from
   *  each screen. */
  light: WebGLTexture[];
  way: WebGLTexture[];
  round: WebGLTexture[];
  heavens: WebGLTexture;
  /** What those come to now. */
  now: { light: RenderTarget2D; way: RenderTarget2D; round: RenderTarget2D };
  /** The time, the house lights and the part with the film that is for, and
   *  when it was. */
  last: { time: number; house: number; part: number; ms: number } | null;
  /** Whether its materials are there. */
  dressed: boolean;
}

/** Milliseconds between frames that are too many: under 45 a second. */
const SLOW = 22;
/** Frames in a row that are judged by their median. */
const JUDGED = 120;
/** What is left of a headset's pixels, by side, where that is so. */
const LIGHT_SCALE = 0.8;
/** Finds out from the time between frames whether a device keeps up with the
 *  rooms, and if it does not, whether the light shader helps. */
export class Pace {
  light = false;
  private last = -Infinity;
  private before = 0;
  private settled = false;
  private steps: number[] = [];

  tick(nowMs: number): void {
    const step = nowMs - this.last;
    // The other eye of the same frame.
    if (step < 2) return;
    this.last = nowMs;
    // Nobody was looking for a while.
    if (this.settled || step > 250) return;
    this.steps.push(step);
    if (this.steps.length < JUDGED) return;
    const median = this.steps.sort((a, b) => a - b)[JUDGED >> 1]!;
    this.steps = [];
    if (this.light) {
      // Were it not for the room, it would have become faster.
      this.light = median < this.before * 0.9;
      this.settled = true;
    } else if (median > SLOW) {
      this.before = median;
      this.light = true;
    }
  }
}

export class HallRenderer {
  private readonly loading = new Map<HallWorld, Promise<void>>();
  private readonly halls = new Map<HallWorld, Hall>();
  private materials: Materials | null = null;
  private heavens: RenderTarget2D | null = null;
  private depth: { program: WebGLProgram; clip: WebGLUniformLocation | null } | null = null;
  private sums: Record<"light" | "way" | "round", Sum> | null = null;
  /** No light at all. */
  private readonly none: WebGLTexture;
  private disposed = false;
  private readonly pace = new Pace();

  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);

  constructor(
    private readonly gl: WebGL2RenderingContext,
    private readonly emptyVao: WebGLVertexArrayObject,
    private readonly reversedZ: boolean,
  ) {
    this.none = createTexture2D(gl, 1, 1);
  }

  /** Whether it can be drawn, if perhaps without its materials yet. */
  ready(world: HallWorld): boolean {
    return this.halls.get(world)?.last != null;
  }

  /** How much of a headset's resolution there is time for, by side. */
  get scale(): number {
    return this.pace.light ? LIGHT_SCALE : 1;
  }

  asked(world: HallWorld): boolean {
    return this.loading.has(world);
  }

  /** Done once all of the room is there. */
  prepare(world: HallWorld): Promise<void> {
    let loading = this.loading.get(world);
    if (!loading) {
      loading = this.load(world);
      this.loading.set(world, loading);
      // Whoever stays in the room asks for it again before long.
      loading.catch(() => setTimeout(() => this.loading.delete(world), 5000));
    }
    return loading;
  }

  private async load(world: HallWorld): Promise<void> {
    const room = world.toLowerCase();
    const kinds = KINDS_OF(world);
    const films = WORLDS[world].plan.parts.map((_, i) => KINDS + i);
    const every = (name: string, of: number[]) =>
      Promise.all(of.map((k) => picture(roomUrl(room, `${name}-${k}`))));
    const mesh = meshFile(meshUrl(room)).then(readMesh);
    this.materials ??= new Materials(this.gl);
    const { materials } = this;
    const dressed = mesh.then((m) => materials.load(m.layers));
    // Whichever fails first is told of below.
    dressed.catch(() => {});
    const pictures = Promise.all([every("light", [...kinds, ...films]), every("way", kinds), every("around", kinds)]);
    // While they are on their way: this takes a while as well.
    const near = this.look(world, "NEAR");
    const far = WORLDS[world].hasDaylight ? this.look(world, "FAR") : null;
    this.helpers();
    const [light, way, round] = await pictures;
    if (this.disposed) return;
    const hall = this.build(world, await mesh, { near, far }, { light, way, round });
    this.halls.set(world, hall);
    await dressed;
    hall.dressed = true;
  }

  private look(world: HallWorld, part: Part): Look {
    const { gl } = this;
    const defines = `#define ROOM ${ROOMS[world]}\n#define ${part}\n${part === "LIGHT" ? "#define NEAR\n" : ""}`;
    const frag = roomFrag.replace("#version 300 es\n", `#version 300 es\n${defines}`);
    const program = linkProgram(gl, ROOM_VERT, frag, `${world} ${part}`);
    gl.useProgram(program);
    SAMPLERS.forEach((name, unit) => gl.uniform1i(gl.getUniformLocation(program, name), unit));
    const at = (name: string) => gl.getUniformLocation(program, name);
    return {
      program,
      at: {
        clip: at("p.clip[0]"),
        light: at("p.light"),
        screen: at("p.screen"),
        eye: at("p.eye"),
        orientation: at("p.orientation"),
      },
    };
  }

  /** What all rooms are drawn with. */
  private helpers(): void {
    const { gl } = this;
    if (!this.depth) {
      const program = linkProgram(gl, DEPTH_VERT, DEPTH_FRAG, "depth");
      this.depth = { program, clip: gl.getUniformLocation(program, "p.clip[0]") };
    }
    if (!this.sums) {
      const sum = (label: string, code: string, samplers: string[]): Sum => {
        const program = linkProgram(gl, FULLSCREEN_VERT, code, label);
        gl.useProgram(program);
        samplers.forEach((name, unit) => gl.uniform1i(gl.getUniformLocation(program, name), unit));
        const at = (name: string) => gl.getUniformLocation(program, name);
        return {
          program,
          size: at("uTargetSize"),
          room: at("p.room"),
          time: at("p.time"),
          house: at("p.house"),
        };
      };
      const lights = ["day", "dusk", "night", "lamps"];
      this.sums = {
        light: sum("light", roomLightFrag, [...lights, "film"]),
        way: sum("way", roomWayFrag, [...lights, "dayWay", "duskWay", "nightWay", "lampsWay"]),
        round: sum("round", roomRoundFrag, lights),
      };
    }
  }

  private build(
    world: HallWorld,
    mesh: HallMesh,
    looks: Pick<Hall, "near" | "far">,
    pictures: Record<"light" | "way" | "round", ImageBitmap[]>,
  ): Hall {
    const { gl } = this;
    plain(gl);
    gl.activeTexture(gl.TEXTURE0);
    const upload = (from: ImageBitmap) => {
      const texture = createTexture2D(gl, from.width, from.height);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, from);
      from.close();
      return texture;
    };
    const kinds = KINDS_OF(world);
    const byKind = (from: ImageBitmap[]) => {
      const all: WebGLTexture[] = new Array(KINDS).fill(this.none);
      from.forEach((p, i) => (all[kinds[i] ?? KINDS + i - kinds.length] = upload(p)));
      return all;
    };
    const vao = gl.createVertexArray()!;
    gl.bindVertexArray(vao);
    const buffer = (kind: number, data: ArrayBufferView<ArrayBuffer>) => {
      const made = gl.createBuffer()!;
      gl.bindBuffer(kind, made);
      gl.bufferData(kind, data, gl.STATIC_DRAW);
      return made;
    };
    const kindsOf = [gl.FLOAT, gl.FLOAT, gl.SHORT, gl.BYTE, gl.UNSIGNED_SHORT, gl.UNSIGNED_BYTE, gl.UNSIGNED_BYTE];
    const buffers = mesh.streams.map((stream, i) => {
      const made = buffer(gl.ARRAY_BUFFER, stream);
      const wide = [3, 2, 4, 4, 2, 4, 4][i]!;
      gl.enableVertexAttribArray(i);
      if (i === 6) gl.vertexAttribIPointer(i, wide, kindsOf[i]!, 0, 0);
      else gl.vertexAttribPointer(i, wide, kindsOf[i]!, i > 1, 0, 0);
      return made;
    });
    buffers.push(buffer(gl.ELEMENT_ARRAY_BUFFER, mesh.indices));
    gl.bindVertexArray(null);
    gl.bindBuffer(gl.ARRAY_BUFFER, null);
    // They are on the GPU now.
    mesh = { ...mesh, streams: [], indices: new Uint32Array() };

    if (WORLDS[world].hasDaylight) this.heavens ??= drawHeavens(gl, this.emptyVao, WEST);
    const round = createRenderTarget2D(gl, ROUND * WORLDS[world].plan.parts.length, ROUND);
    gl.bindTexture(gl.TEXTURE_2D, round.texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    return {
      mesh,
      vao,
      buffers,
      ...looks,
      small: null,
      light: byKind(pictures.light),
      way: byKind(pictures.way),
      round: byKind(pictures.round),
      heavens: WORLDS[world].hasDaylight ? this.heavens!.texture : this.none,
      now: { light: createRenderTarget2D(gl, LIGHT, LIGHT), way: createRenderTarget2D(gl, WAY, WAY), round },
      last: null,
      dressed: false,
    };
  }

  private bind(unit: number, texture: WebGLTexture, kind: number = this.gl.TEXTURE_2D): void {
    this.gl.activeTexture(this.gl.TEXTURE0 + unit);
    this.gl.bindTexture(kind, texture);
  }

  /** Add up the light, if it is another than it was. */
  update(sky: Sky, nowMs: number, force: boolean): void {
    const { gl, sums } = this;
    const world = sky.room!.world as HallWorld;
    const hall = this.halls.get(world);
    if (!hall || !sums) return;
    if (hall.dressed && !force) {
      this.pace.tick(nowMs);
      if (this.pace.light) hall.small ??= this.look(world, "LIGHT");
    }
    const { time, part } = sky.room!;
    const house = sky.shade;
    if (hall.last) {
      const { last } = hall;
      // The film comes on in another part at once: it is dark until then.
      if (last.part === part) {
        const same = Math.abs(last.time - time) < 1e-3 && Math.abs(last.house - house) < 1e-3;
        if (same || (!force && nowMs - last.ms < FRAME)) return;
      }
    }
    for (const kind of ["light", "way", "round"] as const) {
      const sum = sums[kind];
      const target = hall.now[kind];
      fill(gl, this.emptyVao, target);
      gl.useProgram(sum.program);
      gl.uniform2i(sum.size, target.width, target.height);
      gl.uniform1i(sum.room, ROOMS[world]);
      gl.uniform1f(sum.time, time);
      gl.uniform1f(sum.house, house);
      const kinds = hall.light.slice(0, KINDS);
      const from = {
        light: () => [...kinds, hall.light[KINDS + part]!],
        way: () => [...kinds, ...hall.way],
        round: () => hall.round,
      }[kind]();
      from.forEach((texture, unit) => this.bind(unit, texture));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    this.bind(0, hall.now.round.texture);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    hall.last = { time, house, part, ms: nowMs };
  }

  draw(sky: Sky, room: Room, viewPose: Matrix, fov: Fov, film: WebGLTexture): void {
    const { gl, clip, seen } = this;
    const hall = this.halls.get(room.world as HallWorld);
    if (!hall) return;
    clipMatrix(viewPose, fov, room.frame, this.reversedZ, clip, seen);
    within(viewPose, room.frame, seen);
    const { center, half, angles } = WORLDS[room.world].plan.parts[room.part]!.screen;
    const [colors, reliefs] = hall.dressed ? this.materials!.full : this.materials!.bare;
    this.bind(0, film);
    this.bind(1, hall.now.light.texture);
    this.bind(2, hall.now.way.texture);
    this.bind(3, hall.now.round.texture);
    this.bind(4, colors, gl.TEXTURE_2D_ARRAY);
    this.bind(5, reliefs, gl.TEXTURE_2D_ARRAY);
    this.bind(6, hall.heavens);
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    // What is seen from behind is in the mesh twice.
    gl.enable(gl.CULL_FACE);
    // Much of a room is behind some more of it. Only what shows is lit.
    gl.useProgram(this.depth!.program);
    gl.uniform4fv(this.depth!.clip, clip);
    gl.colorMask(false, false, false, false);
    this.clusters(hall, false);
    gl.colorMask(true, true, true, true);
    for (const look of [this.pace.light && hall.small ? hall.small : hall.near, hall.far]) {
      if (!look) continue;
      gl.useProgram(look.program);
      gl.uniform4fv(look.at.clip, clip);
      gl.uniform4f(look.at.light, sky.shade, sky.glow ? sky.glow.amount : 0, 1 - room.blink, room.time);
      gl.uniform4f(look.at.screen, center[0], center[1], center[2], half[0]);
      gl.uniform4f(look.at.eye, seen[3]!, seen[7]!, seen[11]!, sky.seconds);
      gl.uniform4f(look.at.orientation, angles[0], angles[1], angles[2], half[1]);
      this.clusters(hall, look === hall.far);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.CULL_FACE);
    gl.activeTexture(gl.TEXTURE0);
  }

  /** Draws what is near or far of it, as much as is in view of `clip`. */
  private clusters(hall: Hall, far: boolean): void {
    const { gl, clip } = this;
    gl.bindVertexArray(hall.vao);
    // They are in an order that has what is near first. Those that are in
    // view and follow each other are drawn at once.
    let first = 0;
    let count = 0;
    for (const cluster of hall.mesh.clusters) {
      if (cluster.far !== far || !inView(clip, cluster)) continue;
      if (first + count !== cluster.first) {
        if (count > 0) gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, first * 4);
        first = cluster.first;
        count = 0;
      }
      count += cluster.count;
    }
    if (count > 0) gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, first * 4);
  }

  dispose(): void {
    const { gl } = this;
    this.disposed = true;
    for (const hall of this.halls.values()) {
      for (const t of [...hall.light, ...hall.way, ...hall.round]) if (t !== this.none) gl.deleteTexture(t);
      for (const t of Object.values(hall.now)) disposeRenderTarget2D(gl, t);
      for (const buffer of hall.buffers) gl.deleteBuffer(buffer);
      gl.deleteVertexArray(hall.vao);
      for (const look of [hall.near, hall.far, hall.small]) if (look) gl.deleteProgram(look.program);
    }
    this.halls.clear();
    if (this.heavens) disposeRenderTarget2D(gl, this.heavens);
    if (this.depth) gl.deleteProgram(this.depth.program);
    for (const sum of Object.values(this.sums ?? {})) gl.deleteProgram(sum.program);
    this.materials?.dispose();
    gl.deleteTexture(this.none);
  }
}
