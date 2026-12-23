//! The Marquee, the penthouse, the cabin at Stillwater and the worlds that are
//! files, drawn by veron's own shaders. How light spreads in them was worked out beforehand:
//! src/environment/world/bake.rs wrote the meshes, and the pictures of the
//! light by its kinds, of which assets/rooms has smaller ones. They are added
//! up for the time of day and the house lights whenever those change.
import type { Matrix, Room, Sky, World } from "../contract.ts";
import type { Splash } from "../ui/splash.ts";
import { net } from "../ui/waves.ts";
import {
  dropsFrag,
  dropsVert,
  roomFrag,
  roomLightFrag,
  roomRoundFrag,
  roomVert,
  roomWayFrag,
  waterFrag,
  waterVert,
} from "../../generated/shaders.ts";
import {
  FULLSCREEN_VERT,
  type RenderTarget2D,
  createRenderTarget2D,
  createTexture2D,
  disposeRenderTarget2D,
  linkProgram,
} from "./gl.ts";
import { drawHeavens, fill } from "./heavens.ts";
import { MATERIALS, type Materials, ask, picture, plain, slanted } from "./materials.ts";
import { type Fov, clipMatrix, within } from "./math.ts";
import { meshFile, weaver } from "./meshes.ts";
import { WORLDS } from "./worlds.ts";

/** As World counts them in src/environment/world.rs. Of the lake it is the cabin,
 *  round which lake.ts draws the rest. */
const ROOMS: Record<World, number> = { Cinema: 0, Penthouse: 1, Lake: 2, WavePool: 3 };
const FOLDERS: Record<World, string> = {
  Cinema: "cinema",
  Penthouse: "penthouse",
  Lake: "cabin",
  WavePool: "wave-pool",
};
/** Parts of it that have a picture all round, as `tiles` in src/room.glsl. */
const TILES = (world: World): number =>
  WORLDS[world].own?.tiles ?? { Cinema: 1, Penthouse: 3, Lake: 2, WavePool: 1 }[world];
/** Whether it has a sky of its own. The cabin stands under the lake's. */
const HEAVENS = (world: World): boolean => world !== "Lake" && WORLDS[world].hasDaylight;
/** Kinds of light: day, dusk, night and lamps, and then the film's from the
 *  screen of each part of the room. Without a sky there are fewer. */
const KINDS = 4;
const KINDS_OF = (world: World): number[] => (WORLDS[world].hasDaylight ? [0, 1, 2, 3] : [2, 3]);
/** Pixels across the light, where it comes from, and each part of the room all
 *  round. */
const LIGHT = 1024;
const WAY = 512;
const ROUND = 256;
/** Sky and Beacon of Kind there, between which is all that is far off. */
const FAR_KINDS = [3, 6] as const;
/** On top of a kind: see src/environment/world/bake.rs. */
const PLAIN = 128;
/** As in src/environment/interior.rs. */
const WEST = [-0.584, -0.811] as const;
/** Milliseconds between two pictures of light that changes. */
const FRAME = 32;
/** The textures of room.frag, each at the unit of its place here. */
const SAMPLERS = ["film", "lit", "way", "surround", "colors", "reliefs", "heavens", "ripples", "splash"] as const;

const meshUrl = (room: string) => new URL(`../../../rooms/${room}/mesh.gz`, import.meta.url).href;
const roomUrl = (room: string, name: string) =>
  new URL(`../../assets/rooms/${room}/${name}.avif`, import.meta.url).href;
const MAGIC = 0x56525232; // VRR2
/** Bytes ahead of the clusters: the magic, three counts and the slots. */
const HEADER = 40;
/** What a meter and a material's picture are in there: ROOM_UNITS in
 *  src/vulkan/raster.rs. */
const PLACES = 4096;
const PICTURES = 2048;

/** Small waves, as src/ripples.glsl has them: how many moments of them there are,
 *  so many beside each other, and how many pixels wide each is. */
const RIPPLES = { moments: 64, beside: 8, wide: 128 };
const ripplesUrl = new URL("../../assets/rooms/ripples.avif", import.meta.url).href;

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
  /** How far it is from the eye that looks now. */
  off: number;
}

export interface HallMesh {
  /** The materials it is made of. */
  layers: number[];
  /** Whether some of those are its own. */
  prints: boolean;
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
  const layers = [...new Uint8Array(file, 16, HEADER - 16)].filter((l) => l !== 255);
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
      off: 0,
    });
  }
  const woven = weaver(file, at);
  const position = woven(new Float32Array(vertices * 3), 3, PLACES);
  const place = woven(new Float32Array(vertices * 2), 2, PICTURES);
  const normal = woven(new Int16Array(vertices * 4), 4);
  const lit = woven(new Uint16Array(vertices * 2), 2);
  const along = woven(new Int8Array(vertices * 4), 4);
  const dye = woven(new Uint8Array(vertices * 4), 4);
  const make = woven(new Uint8Array(vertices * 4), 4);
  const indices = woven(new Uint32Array(indexCount), 1);
  for (const cluster of clusters) {
    const kind = make[indices[cluster.first]! * 4 + 1]! & ~PLAIN;
    cluster.far = kind >= FAR_KINDS[0] && kind <= FAR_KINDS[1];
  }
  // Rooms share one stack of materials here, but for those with prints.
  const prints = layers.some((l) => l >= MATERIALS.length);
  if (!prints) for (let i = 0; i < vertices; i++) make[i * 4] = layers[make[i * 4]!]!;
  return {
    layers,
    prints,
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

/** How far a box is from the eye that `seen` is of. */
function off({ min, max }: Cluster, seen: Float32Array): number {
  let sum = 0;
  for (let k = 0; k < 3; k++) sum += Math.max(min[k]! - seen[4 * k + 3]!, seen[4 * k + 3]! - max[k]!, 0) ** 2;
  return Math.sqrt(sum);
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
/** What is drawn with it: the room itself, its water, and drops of that. */
type Thing = "room" | "water" | "drops";
const CODE: Record<Thing, readonly [string, string]> = {
  room: [roomVert, roomFrag],
  water: [waterVert, waterFrag],
  drops: [dropsVert, dropsFrag],
};
/** How water and its drops are drawn, and the same for a small GPU. */
interface Wet {
  look: Look;
  drops: Look;
}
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
  /** The water of its pool, and how a small GPU draws that. */
  water: { vao: WebGLVertexArrayObject; count: number; wet: Wet; small: Wet | null } | null;
  /** How whoever is in it stirs that, once anyone has, and of when that is. */
  splash: { texture: WebGLTexture; of: Splash; revision: number; drops: number } | null;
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
  /** Its materials, once they are there. */
  dressed: readonly [colors: WebGLTexture, reliefs: WebGLTexture] | null;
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

  /** It is known already. */
  settle(light: boolean): void {
    this.light = light;
    this.settled = true;
  }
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
  private readonly loading = new Map<World, Promise<void>>();
  private readonly halls = new Map<World, Hall>();
  private heavens: RenderTarget2D | null = null;
  /** One moment of still water, until there is more. */
  private readonly still: WebGLTexture;
  private ripples: WebGLTexture | null = null;
  /** Water that nobody stirs. */
  private readonly calm: WebGLTexture;
  private depth: { program: WebGLProgram; clip: WebGLUniformLocation | null } | null = null;
  private sums: Record<"light" | "way" | "round", Sum> | null = null;
  /** No light at all. */
  private readonly none: WebGLTexture;
  private disposed = false;
  private readonly pace = new Pace();

  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);
  /** What is in view, for as long as it is drawn. */
  private readonly shown: Cluster[] = [];

  constructor(
    private readonly gl: WebGL2RenderingContext,
    private readonly emptyVao: WebGLVertexArrayObject,
    private readonly reversedZ: boolean,
    private readonly materials: Materials,
  ) {
    this.none = createTexture2D(gl, 1, 1);
    this.calm = createTexture2D(gl, 1, 1);
    gl.bindTexture(gl.TEXTURE_2D, this.calm);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([128, 128, 128, 0]));
    this.still = this.moments(1, 1);
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([128, 128, 104, 255]));
  }

  /** Whether it can be drawn, if perhaps without its materials yet. */
  ready(world: World): boolean {
    return this.halls.get(world)?.last != null;
  }

  settle(small: boolean): void {
    this.pace.settle(small);
  }

  /** How much of a headset's resolution there is time for, by side. */
  get scale(): number {
    return this.pace.light ? LIGHT_SCALE : 1;
  }

  asked(world: World): boolean {
    return this.loading.has(world);
  }

  /** Done once all of the room is there. */
  prepare(world: World): Promise<void> {
    let loading = this.loading.get(world);
    if (!loading) {
      loading = this.load(world);
      this.loading.set(world, loading);
      // Whoever stays in the room asks for it again before long.
      loading.catch(() => setTimeout(() => this.loading.delete(world), 5000));
    }
    return loading;
  }

  private async load(world: World): Promise<void> {
    const room = FOLDERS[world];
    const kinds = KINDS_OF(world);
    // Where every part has the film on, its light is one picture.
    const { parts } = WORLDS[world].plan;
    const films = (parts[0]!.copies.length ? parts.slice(0, 1) : parts).map((_, i) => KINDS + i);
    const every = (name: string, of: number[]) =>
      Promise.all(of.map((k) => picture(roomUrl(room, `${name}-${k}`))));
    const mesh = meshFile(meshUrl(room), MAGIC).then(readMesh);
    const { materials } = this;
    const dressed = mesh.then(async (m) => {
      if (m.prints) return materials.dress(room, m.layers);
      await materials.load(m.layers);
      return materials.full;
    });
    const pooled = WORLDS[world].plan.ground.pool ? this.ripple() : null;
    pooled?.catch(() => {});
    // Whichever fails first is told of below.
    dressed.catch(() => {});
    const pictures = Promise.all([every("light", [...kinds, ...films]), every("way", kinds), every("around", kinds)]);
    // While they are on their way: this takes a while as well.
    const near = this.look(world, "NEAR");
    const far = HEAVENS(world) ? this.look(world, "FAR") : null;
    const pool = WORLDS[world].plan.ground.pool ? this.wet(world, "NEAR") : null;
    this.helpers();
    const [light, way, round] = await pictures;
    if (this.disposed) return;
    const hall = this.build(world, await mesh, { near, far, pool }, { light, way, round });
    this.halls.set(world, hall);
    await pooled;
    hall.dressed = await dressed;
  }

  /** Room for so many moments of water. */
  private moments(wide: number, moments: number): WebGLTexture {
    const { gl } = this;
    const texture = gl.createTexture()!;
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
    gl.texStorage3D(gl.TEXTURE_2D_ARRAY, Math.log2(wide) + 1, gl.RGBA8, wide, wide, moments);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    slanted(gl);
    return texture;
  }
  private async ripple(): Promise<void> {
    if (this.ripples) return;
    const { moments, beside, wide } = RIPPLES;
    const all = await (await ask(ripplesUrl)).blob();
    const as = { colorSpaceConversion: "none", premultiplyAlpha: "none" } as const;
    const whole = await createImageBitmap(all, as);
    const each = await Promise.all(
      Array.from({ length: moments }, (_, i) =>
        createImageBitmap(whole, (i % beside) * wide, Math.floor(i / beside) * wide, wide, wide, as),
      ),
    );
    whole.close();
    if (this.disposed) return;
    const { gl } = this;
    plain(gl);
    const texture = this.moments(wide, moments);
    each.forEach((moment, i) => {
      gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, i, wide, wide, 1, gl.RGBA, gl.UNSIGNED_BYTE, moment);
      moment.close();
    });
    gl.generateMipmap(gl.TEXTURE_2D_ARRAY);
    this.ripples = texture;
  }

  private wet(world: World, part: Part): Wet {
    return { look: this.look(world, part, "water"), drops: this.look(world, part, "drops") };
  }
  private look(world: World, part: Part, thing: Thing = "room"): Look {
    const { gl } = this;
    const defines = `#define ROOM ${ROOMS[world]}\n#define ${part}\n${part === "LIGHT" ? "#define NEAR\n" : ""}`;
    const told = (code: string) => code.replace("#version 300 es\n", `#version 300 es\n${defines}`);
    const [vert, frag] = CODE[thing];
    const program = linkProgram(gl, told(vert), told(frag), `${world} ${thing} ${part}`);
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
    world: World,
    mesh: HallMesh,
    { near, far, pool }: { near: Look; far: Look | null; pool: Wet | null },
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
    let water: Hall["water"] = null;
    const { ground } = WORLDS[world].plan;
    if (pool && ground.pool) {
      const { corners, indices } = net(ground.pool);
      const vao = gl.createVertexArray()!;
      gl.bindVertexArray(vao);
      buffers.push(buffer(gl.ARRAY_BUFFER, corners));
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
      buffers.push(buffer(gl.ELEMENT_ARRAY_BUFFER, indices));
      water = { vao, count: indices.length, wet: pool, small: null };
    }
    gl.bindVertexArray(null);
    gl.bindBuffer(gl.ARRAY_BUFFER, null);
    // They are on the GPU now.
    mesh = { ...mesh, streams: [], indices: new Uint32Array() };

    if (HEAVENS(world)) this.heavens ??= drawHeavens(gl, this.emptyVao, WEST);
    const round = createRenderTarget2D(gl, ROUND * TILES(world), ROUND);
    gl.bindTexture(gl.TEXTURE_2D, round.texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    return {
      mesh,
      vao,
      buffers,
      near,
      far,
      water,
      splash: null,
      small: null,
      light: byKind(pictures.light),
      way: byKind(pictures.way),
      round: byKind(pictures.round),
      heavens: HEAVENS(world) ? this.heavens!.texture : this.none,
      now: { light: createRenderTarget2D(gl, LIGHT, LIGHT), way: createRenderTarget2D(gl, WAY, WAY), round },
      last: null,
      dressed: null,
    };
  }

  private bind(unit: number, texture: WebGLTexture, kind: number = this.gl.TEXTURE_2D): void {
    this.gl.activeTexture(this.gl.TEXTURE0 + unit);
    this.gl.bindTexture(kind, texture);
  }

  /** Show the water of its pool as whoever is in it stirs it now. */
  stir(world: World, splash: Splash | null): void {
    const { gl } = this;
    const hall = this.halls.get(world);
    if (!hall?.water) return;
    if (hall.splash && hall.splash.of !== splash) {
      gl.deleteTexture(hall.splash.texture);
      hall.splash = null;
    }
    // Most of the time nothing moves in it.
    if (!splash?.revision || hall.splash?.revision === splash.revision) return;
    const [wide, high] = splash.pictureSize();
    hall.splash ??= { texture: createTexture2D(gl, wide, high), of: splash, revision: 0, drops: 0 };
    plain(gl);
    this.bind(0, hall.splash.texture);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, wide, high, gl.RGBA, gl.UNSIGNED_BYTE, splash.picture());
    hall.splash.revision = splash.revision;
    hall.splash.drops = splash.count();
  }
  /** Add up the light, if it is another than it was. */
  update(sky: Sky, nowMs: number, force: boolean): void {
    const { gl, sums } = this;
    const { world } = sky.room!;
    const hall = this.halls.get(world);
    if (!hall || !sums) return;
    if (hall.dressed && !force) {
      // At the lake it is the water that takes long.
      if (world !== "Lake") this.pace.tick(nowMs);
      if (this.pace.light) {
        hall.small ??= this.look(world, "LIGHT");
        if (hall.water) hall.water.small ??= this.wet(world, "LIGHT");
      }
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
        light: () => [...kinds, hall.light[KINDS + part] ?? hall.light[KINDS]!],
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
    const { gl, clip } = this;
    const hall = this.halls.get(room.world);
    if (!hall) return;
    this.view(hall, room, viewPose, fov, film);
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
      this.tell(look, sky, room, hall.water ? room.tide : sky.seconds);
      this.clusters(hall, look === hall.far);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.CULL_FACE);
    gl.activeTexture(gl.TEXTURE0);
  }
  /** The water of its pool, over all that stands in it. */
  drawWater(sky: Sky, room: Room, viewPose: Matrix, fov: Fov, film: WebGLTexture): void {
    const { gl } = this;
    const hall = this.halls.get(room.world);
    if (!hall?.water) return;
    const { vao, count, wet, small } = hall.water;
    const { look, drops } = this.pace.light && small ? small : wet;
    this.view(hall, room, viewPose, fov, film);
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.CULL_FACE);
    this.tell(look, sky, room, room.tide);
    gl.bindVertexArray(vao);
    gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, 0);
    if (hall.splash?.drops) {
      this.tell(drops, sky, room, room.tide);
      gl.bindVertexArray(this.emptyVao);
      gl.depthMask(false);
      gl.drawArrays(gl.TRIANGLES, 0, 6 * hall.splash.drops);
      gl.depthMask(true);
    }
    gl.bindVertexArray(null);
    gl.activeTexture(gl.TEXTURE0);
  }
  /** From where a room is seen, and all that its shaders look things up in. */
  private view(hall: Hall, room: Room, viewPose: Matrix, fov: Fov, film: WebGLTexture): void {
    const { gl, clip, seen } = this;
    clipMatrix(viewPose, fov, room.frame, this.reversedZ, clip, seen);
    within(viewPose, room.frame, seen);
    const [colors, reliefs] = hall.dressed ?? this.materials.bare;
    this.bind(0, film);
    this.bind(1, hall.now.light.texture);
    this.bind(2, hall.now.way.texture);
    this.bind(3, hall.now.round.texture);
    this.bind(4, colors, gl.TEXTURE_2D_ARRAY);
    this.bind(5, reliefs, gl.TEXTURE_2D_ARRAY);
    this.bind(6, hall.heavens);
    if (!hall.water) return;
    this.bind(7, this.ripples ?? this.still, gl.TEXTURE_2D_ARRAY);
    this.bind(8, hall.splash?.texture ?? this.calm);
  }
  private tell(look: Look, sky: Sky, room: Room, seconds: number): void {
    const { gl, clip, seen } = this;
    const { center, half, angles } = WORLDS[room.world].plan.parts[room.part]!.screen;
    gl.useProgram(look.program);
    gl.uniform4fv(look.at.clip, clip);
    gl.uniform4f(look.at.light, sky.shade, sky.glow ? sky.glow.amount : 0, 1 - room.blink, room.time);
    gl.uniform4f(look.at.screen, center[0], center[1], center[2], half[0]);
    gl.uniform4f(look.at.eye, seen[3]!, seen[7]!, seen[11]!, seconds);
    gl.uniform4f(look.at.orientation, angles[0], angles[1], angles[2], half[1]);
  }

  /** Draws what is near or far of it, as much as is in view of `clip`. */
  private clusters(hall: Hall, far: boolean): void {
    const { gl, clip, seen, shown } = this;
    shown.length = 0;
    for (const c of hall.mesh.clusters) {
      if (c.far !== far || !inView(clip, c)) continue;
      if (!far) c.off = off(c, seen);
      shown.push(c);
    }
    // What is near hides what is behind it.
    if (!far) shown.sort((a, b) => a.off - b.off);
    gl.bindVertexArray(hall.vao);
    // Those that follow each other are drawn at once.
    let first = 0;
    let count = 0;
    for (const c of shown) {
      if (first + count !== c.first) {
        if (count > 0) gl.drawElements(gl.TRIANGLES, count, gl.UNSIGNED_INT, first * 4);
        first = c.first;
        count = 0;
      }
      count += c.count;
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
      for (const vao of [hall.vao, hall.water?.vao]) if (vao) gl.deleteVertexArray(vao);
      if (hall.splash) gl.deleteTexture(hall.splash.texture);
      const wet = [hall.water?.wet, hall.water?.small].flatMap((w) => (w ? [w.look, w.drops] : []));
      for (const look of [hall.near, hall.far, hall.small, ...wet]) if (look) gl.deleteProgram(look.program);
    }
    this.halls.clear();
    if (this.heavens) disposeRenderTarget2D(gl, this.heavens);
    if (this.depth) gl.deleteProgram(this.depth.program);
    for (const sum of Object.values(this.sums ?? {})) gl.deleteProgram(sum.program);
    for (const t of [this.none, this.still, this.calm, this.ripples]) if (t) gl.deleteTexture(t);
  }
}
