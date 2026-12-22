//! Stillwater, drawn by veron's own shaders. Unlike the other rooms its light
//! comes from what moves: the film in the water and the sky over it. What is
//! far away is a picture by direction, as in src/environment/valley.rs.
import type { Matrix, Room, Sky } from "../contract.ts";
import {
  auroraFrag,
  lakeFireFrag,
  lakeBeyondFrag,
  lakeFlameFrag,
  lakeMade,
  lakeNearFrag,
  lakeNearVert,
  lakeTimes,
  lakeVert,
  lakeWaterFrag,
  mirrorFrag,
} from "../../generated/shaders.ts";
import {
  FULLSCREEN_VERT,
  type RenderTarget2D,
  createRenderTarget2D,
  disposeRenderTarget2D,
  linkProgram,
} from "./gl.ts";
import { drawHeavens, fill } from "./heavens.ts";
import { type Materials } from "./materials.ts";
import { type Fov, clipMatrix, within } from "./math.ts";
import { meshFile, weaver } from "./meshes.ts";
import { WORLDS } from "./worlds.ts";

const MAGIC = 0x56525033; // VRP3
/** Bytes ahead of the vertices: the magic and six counts. */
const HEADER = 28;
/** What a meter is in there. */
const PLACES = 4096;
const MESH_URL = new URL("../../generated/lake.bin", import.meta.url).href;
/** In the order of the channels land.comp keeps them in. */
const LAND_URLS = [
  new URL("../../assets/land/sunset.avif", import.meta.url).href,
  new URL("../../assets/land/high.avif", import.meta.url).href,
  new URL("../../assets/land/sky.avif", import.meta.url).href,
  new URL("../../assets/land/clear.avif", import.meta.url).href,
];
const LAND = [8192, 704] as const;
/** As in src/environment/valley.rs. */
const WEST = [-0.9659, -0.2588] as const;
const AURORA = 640;
/** The aurora is drawn a strip at a time, each in its turn: all of it at once
 *  takes a small GPU longer than the whole room. */
const STRIPS = 5;
const MIRROR = [512, 288] as const;
/** Milliseconds between two pictures of the aurora, and of the film. */
const FRAME = 32;
/** Seconds in which the aurora mostly takes up a change of the film. */
const FOLLOW = 0.7;

/** The passes in the order the mesh has them, which is front to back. */
const PASSES = [
  ["lake near", lakeNearVert, lakeNearFrag],
  ["lake flame", lakeVert, lakeFlameFrag],
  ["lake water", lakeVert, lakeWaterFrag],
  ["lake beyond", lakeVert, lakeBeyondFrag],
  // Seen through, so it is drawn on its own once everyone is there.
  ["lake fire", lakeVert, lakeFireFrag],
] as const;
/** The textures of lake.frag, each at the unit of its place here. */
const SAMPLERS = ["film", "mirror", "aurora", "heavens", "land", "colors", "reliefs"] as const;

/** The same gray in every channel, of which colorMask lets one through. */
const GRAY_FRAG = `#version 300 es
precision highp float;
uniform highp sampler2D gray;
out vec4 color;
void main() {
  color = vec4(texelFetch(gray, ivec2(gl_FragCoord.xy), 0).r);
}
`;

const DEPTH_FRAG = `#version 300 es
precision highp float;
out vec4 color;
void main() {
  color = vec4(0.);
}
`;

interface Pass {
  program: WebGLProgram;
  clip: WebGLUniformLocation | null;
  light: WebGLUniformLocation | null;
  screen: WebGLUniformLocation | null;
  eye: WebGLUniformLocation | null;
  orientation: WebGLUniformLocation | null;
  times: WebGLUniformLocation | null;
  /** Where its triangles start in the index buffer, in bytes. */
  start: number;
  count: number;
}

export class LakeRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly emptyVao: WebGLVertexArrayObject;
  private readonly reversedZ: boolean;
  private pending: Promise<void> | null = null;

  private passes: Pass[] = [];
  private depthProg: WebGLProgram | null = null;
  private depthClip: WebGLUniformLocation | null = null;
  private vao: WebGLVertexArrayObject | null = null;
  private buffers: WebGLBuffer[] = [];

  private auroraProg: WebGLProgram | null = null;
  private auroraU: Record<"seconds" | "fresh" | "glow", WebGLUniformLocation | null> | null = null;
  private mirrorProg: WebGLProgram | null = null;
  private targets: {
    mirror: RenderTarget2D;
    aurora: RenderTarget2D;
    heavens: RenderTarget2D;
    land: RenderTarget2D;
  } | null = null;
  /** Whether what the deck is made of is there. */
  private dressed = false;
  private lastMs = -Infinity;
  /** The strip of the aurora that is due, and when each was last drawn. */
  private strip = 0;
  private readonly stripMs = new Array<number>(STRIPS).fill(-Infinity);
  private lastPicture = -1;

  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);
  /** The colors of this time of day. */
  private readonly times = new Float32Array(lakeTimes.length * 3);

  constructor(
    gl: WebGL2RenderingContext,
    emptyVao: WebGLVertexArrayObject,
    reversedZ: boolean,
    private readonly materials: Materials,
  ) {
    this.gl = gl;
    this.emptyVao = emptyVao;
    this.reversedZ = reversedZ;
  }

  get asked(): boolean {
    return this.pending !== null;
  }

  get ready(): boolean {
    return this.vao !== null;
  }

  /** The deck can be drawn before the land is there, which then appears. */
  prepare(): Promise<void> {
    this.pending ??= this.load();
    return this.pending;
  }

  private async load(): Promise<void> {
    const land = LAND_URLS.map((url) =>
      fetch(url).then((r) => {
        if (!r.ok) throw new Error(`Failed to fetch ${url}: ${r.status}`);
        return r.blob();
      }),
    );
    const mesh = meshFile(MESH_URL, MAGIC);
    const made = this.materials.load(lakeMade);
    // Whichever of them fails first is told of below.
    for (const part of [...land, made]) part.catch(() => {});
    this.build(await mesh);
    await made;
    this.dressed = true;
    for (const [channel, part] of land.entries()) await this.showLand(channel, await part);
  }

  private build(buffer: ArrayBuffer): void {
    const gl = this.gl;
    const view = new DataView(buffer);
    if (view.getUint32(0) !== MAGIC) throw new Error("The lake's mesh is not VRP3");
    const vertices = view.getUint32(4, true);
    const counts = [8, 12, 16, 20, 24].map((at) => view.getUint32(at, true));

    this.auroraProg = linkProgram(gl, FULLSCREEN_VERT, auroraFrag, "aurora");
    this.auroraU = {
      seconds: gl.getUniformLocation(this.auroraProg, "p.seconds"),
      fresh: gl.getUniformLocation(this.auroraProg, "p.fresh"),
      glow: gl.getUniformLocation(this.auroraProg, "p.glow"),
    };
    gl.useProgram(this.auroraProg);
    gl.uniform2i(gl.getUniformLocation(this.auroraProg, "uTargetSize"), AURORA, AURORA);
    gl.uniform1i(gl.getUniformLocation(this.auroraProg, "film"), 0);
    this.mirrorProg = linkProgram(gl, FULLSCREEN_VERT, mirrorFrag, "mirror");
    gl.useProgram(this.mirrorProg);
    gl.uniform2i(gl.getUniformLocation(this.mirrorProg, "uTargetSize"), MIRROR[0], MIRROR[1]);
    gl.uniform1i(gl.getUniformLocation(this.mirrorProg, "picture"), 0);

    this.depthProg = linkProgram(gl, lakeNearVert, DEPTH_FRAG, "lake depth");
    this.depthClip = gl.getUniformLocation(this.depthProg, "p.clip[0]");

    let start = 0;
    this.passes = PASSES.map(([label, vert, frag], i) => {
      const program = linkProgram(gl, vert, frag, label);
      gl.useProgram(program);
      SAMPLERS.forEach((name, unit) => gl.uniform1i(gl.getUniformLocation(program, name), unit));
      const at = (name: string) => gl.getUniformLocation(program, name);
      const pass = {
        program,
        clip: at("p.clip[0]"),
        light: at("p.light"),
        screen: at("p.screen"),
        eye: at("p.eye"),
        orientation: at("p.orientation"),
        times: at("uTimes[0]"),
        start,
        count: counts[i]!,
      };
      start += counts[i]! * 4;
      return pass;
    });

    const target = (w: number, h: number) => createRenderTarget2D(gl, w, h);
    // The land goes round behind the viewer, where its ends have to meet.
    const most = Math.min(LAND[0], gl.getParameter(gl.MAX_TEXTURE_SIZE) as number);
    this.targets = {
      mirror: target(...MIRROR),
      aurora: target(AURORA, AURORA),
      heavens: drawHeavens(gl, this.emptyVao, WEST),
      land: target(most, Math.round((most * LAND[1]) / LAND[0])),
    };

    this.vao = gl.createVertexArray()!;
    gl.bindVertexArray(this.vao);
    const woven = weaver(buffer, HEADER);
    const upload = (kind: number, data: ArrayBufferView<ArrayBuffer>) => {
      const made = gl.createBuffer()!;
      gl.bindBuffer(kind, made);
      gl.bufferData(kind, data, gl.STATIC_DRAW);
      return made;
    };
    const positions = upload(gl.ARRAY_BUFFER, woven(new Float32Array(vertices * 3), 3, PLACES));
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 0, 0);
    const normals = upload(gl.ARRAY_BUFFER, woven(new Int16Array(vertices * 4), 4));
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 3, gl.SHORT, true, 8, 0);
    const looks = upload(gl.ARRAY_BUFFER, woven(new Uint8Array(vertices * 4), 4));
    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 2, gl.UNSIGNED_BYTE, true, 4, 0);
    const total = counts.reduce((a, b) => a + b);
    const indices = upload(gl.ELEMENT_ARRAY_BUFFER, woven(new Uint32Array(total), 1));
    gl.bindVertexArray(null);
    gl.bindBuffer(gl.ARRAY_BUFFER, null);
    this.buffers = [positions, normals, looks, indices];
  }

  private end(): void {
    this.gl.bindVertexArray(null);
    this.gl.bindFramebuffer(this.gl.FRAMEBUFFER, null);
  }

  private bind(unit: number, texture: WebGLTexture, kind: number = this.gl.TEXTURE_2D): void {
    this.gl.activeTexture(this.gl.TEXTURE0 + unit);
    this.gl.bindTexture(kind, texture);
  }

  /** One channel of the land, which came as a gray picture of its own. */
  private async showLand(channel: number, file: Blob): Promise<void> {
    const land = this.targets!.land;
    const picture = await createImageBitmap(file, {
      colorSpaceConversion: "none",
      premultiplyAlpha: "none",
      ...(land.width < LAND[0] && { resizeWidth: land.width, resizeHeight: land.height }),
    });
    const gl = this.gl;
    // Thrown away while the picture was on its way.
    if (!this.targets) return picture.close();
    const gray = gl.createTexture()!;
    this.bind(0, gray);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
    gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R8, land.width, land.height);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RED, gl.UNSIGNED_BYTE, picture);
    picture.close();
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
    const program = linkProgram(gl, FULLSCREEN_VERT, GRAY_FRAG, "land");
    fill(gl, this.emptyVao, land);
    gl.useProgram(program);
    gl.colorMask(channel === 0, channel === 1, channel === 2, channel === 3);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.colorMask(true, true, true, true);
    this.end();
    gl.deleteProgram(program);
    gl.deleteTexture(gray);
  }

  /** The sky's lights for this moment, and the film as the lake shows it.
   *  `picture` counts up as the film changes. */
  update(
    sky: Sky,
    film: WebGLTexture,
    screen: WebGLTexture | null,
    picture: number,
    nowMs: number,
    force: boolean,
  ): void {
    const { gl, targets } = this;
    if (!targets || (!force && nowMs - this.lastMs < FRAME)) return;
    if (sky.room!.time > 0) {
      const whole = force || this.stripMs[0] === -Infinity;
      const strip = whole ? 0 : this.strip;
      const fresh = whole ? 1 : 1 - Math.exp(-(nowMs - this.stripMs[strip]!) / 1000 / FOLLOW);
      fill(gl, this.emptyVao, targets.aurora);
      if (whole) {
        this.stripMs.fill(nowMs);
      } else {
        this.stripMs[strip] = nowMs;
        this.strip = (strip + 1) % STRIPS;
        gl.enable(gl.SCISSOR_TEST);
        gl.scissor(0, (strip * AURORA) / STRIPS, AURORA, AURORA / STRIPS);
      }
      // How much of it is new is its alpha.
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.useProgram(this.auroraProg);
      this.bind(0, film);
      gl.uniform1f(this.auroraU!.seconds, sky.seconds);
      gl.uniform1f(this.auroraU!.fresh, fresh);
      gl.uniform1f(this.auroraU!.glow, Math.min((sky.glow ? sky.glow.amount : 0) / 0.55, 1));
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      gl.disable(gl.SCISSOR_TEST);
    }
    const shows = screen ? picture : -2;
    if (force || shows !== this.lastPicture) {
      fill(gl, this.emptyVao, targets.mirror);
      if (screen) {
        gl.useProgram(this.mirrorProg);
        this.bind(0, screen);
        gl.drawArrays(gl.TRIANGLES, 0, 3);
      } else {
        gl.clearColor(0, 0, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
      }
      this.lastPicture = shows;
    }
    this.end();
    this.lastMs = nowMs;
  }

  /** All but the flames. */
  draw(sky: Sky, room: Room, viewPose: Matrix, fov: Fov, film: WebGLTexture): void {
    this.look(room, viewPose, fov);
    const { gl, targets, clip } = this;
    if (!targets) return;
    const day = Math.max(0, 1 - room.time);
    const dusk = 1 - Math.abs(room.time - 1);
    const night = Math.max(0, room.time - 1);
    for (let i = 0; i < lakeTimes.length; i++) {
      const at = lakeTimes[i]!;
      for (let k = 0; k < 3; k++) {
        this.times[i * 3 + k] = at[k]! * day + at[k + 3]! * dusk + at[k + 6]! * night;
      }
    }

    const [colors, reliefs] = this.dressed ? this.materials.full : this.materials.bare;
    this.bind(5, colors, gl.TEXTURE_2D_ARRAY);
    this.bind(6, reliefs, gl.TEXTURE_2D_ARRAY);
    this.bind(0, film);
    this.bind(1, targets.mirror.texture);
    this.bind(2, targets.aurora.texture);
    this.bind(3, targets.heavens.texture);
    this.bind(4, targets.land.texture);
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.vao);
    // What is near lies over itself a lot. Only what shows of it is lit.
    const near = this.passes[0]!;
    gl.useProgram(this.depthProg);
    gl.uniform4fv(this.depthClip, clip);
    gl.colorMask(false, false, false, false);
    gl.drawElements(gl.TRIANGLES, near.count, gl.UNSIGNED_INT, near.start);
    gl.colorMask(true, true, true, true);
    for (const pass of this.passes.slice(0, -1)) this.pass(pass, sky, room, 1 - room.blink);
    gl.bindVertexArray(null);
    gl.activeTexture(gl.TEXTURE0);
  }

  /** The flames, over all that is in the room by then. */
  drawFire(sky: Sky, room: Room, viewPose: Matrix, fov: Fov): void {
    const { gl, targets } = this;
    if (!targets) return;
    this.look(room, viewPose, fov);
    this.bind(2, targets.aurora.texture);
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(false);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.vao);
    this.pass(this.passes.at(-1)!, sky, room, (1 - room.blink) * room.amount);
    gl.bindVertexArray(null);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.activeTexture(gl.TEXTURE0);
  }

  private look(room: Room, viewPose: Matrix, fov: Fov): void {
    clipMatrix(viewPose, fov, room.frame, this.reversedZ, this.clip, this.seen);
    within(viewPose, room.frame, this.seen);
  }

  private pass(pass: Pass, sky: Sky, room: Room, light: number): void {
    const { gl, seen } = this;
    const { center, half, angles } = WORLDS.Lake.plan.parts[room.part]!.screen;
    gl.useProgram(pass.program);
    gl.uniform4fv(pass.clip, this.clip);
    gl.uniform4f(pass.light, sky.shade, sky.glow ? sky.glow.amount : 0, light, room.time);
    gl.uniform4f(pass.screen, center[0], center[1], center[2], half[0]);
    gl.uniform4f(pass.eye, seen[3]!, seen[7]!, seen[11]!, sky.seconds);
    gl.uniform4f(pass.orientation, angles[0], angles[1], angles[2], half[1]);
    gl.uniform3fv(pass.times, this.times);
    gl.drawElements(gl.TRIANGLES, pass.count, gl.UNSIGNED_INT, pass.start);
  }

  dispose(): void {
    const { gl, targets } = this;
    if (targets) {
      for (const t of [targets.mirror, targets.aurora, targets.heavens, targets.land]) {
        disposeRenderTarget2D(gl, t);
      }
    }
    this.targets = null;
    for (const pass of this.passes) gl.deleteProgram(pass.program);
    this.passes = [];
    gl.deleteProgram(this.depthProg);
    gl.deleteProgram(this.auroraProg);
    gl.deleteProgram(this.mirrorProg);
    gl.deleteVertexArray(this.vao);
    this.vao = null;
    for (const buffer of this.buffers) gl.deleteBuffer(buffer);
    this.buffers = [];
  }
}
