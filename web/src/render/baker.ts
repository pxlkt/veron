//! GPU UV-space atlas baker and static sky cubemap baker driven directly by
//! veron's transpiled src/world.frag and src/penthouse.glsl shaders.
//! Bakes once per room inside `prepare()` (0 download bytes), then composites
//! dynamic `timeOfDay` / `shade` cheaply so eye passes sample just 2 textures.
import type { World } from "../contract.ts";
import {
  bakeCinemaFrag,
  bakePenthouseFrag,
  bakeWorldVert,
  domeBakeFrag,
} from "../../generated/shaders.ts";
import {
  type Caps,
  type RenderTarget2D,
  FULLSCREEN_VERT,
  createRenderTarget2D,
  createTexture2D,
  disposeRenderTarget2D,
  linkProgram,
} from "./gl.ts";
import { type RoomGpuMesh, WORLDS } from "./mesh.ts";

// 2-pixel dilation pass to fill chart gutters so bilinear & mipmaps never bleed.
const DILATE_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uSrc;
uniform ivec2 uSize;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 c = texelFetch(uSrc, p, 0);
  if (c.a > 0.5) { uOut = c; return; }
  vec4 acc = vec4(0.0);
  float w = 0.0;
  for (int dy = -1; dy <= 1; dy++) {
    for (int dx = -1; dx <= 1; dx++) {
      if (dx == 0 && dy == 0) continue;
      ivec2 q = clamp(p + ivec2(dx, dy), ivec2(0), uSize - 1);
      vec4 s = texelFetch(uSrc, q, 0);
      if (s.a > 0.5) { acc += s; w += 1.0; }
    }
  }
  uOut = w > 0.0 ? acc / w : c;
}`;

// Encodes HDR RGB [0, 2] as sqrt(c * 0.5) into RGBA8 for zero shadow banding.
const PACK_CINEMA_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uA;
uniform sampler2D uB;
uniform int uMode; // 0 = base(uA), 1 = diff(uB - uA)
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec3 a = texelFetch(uA, p, 0).rgb;
  vec3 c = uMode == 0 ? a : max(vec3(0.0), texelFetch(uB, p, 0).rgb - a);
  uOut = vec4(sqrt(clamp(c * 0.5, 0.0, 1.0)), 1.0);
}`;

// Composites Cinema static = base + house * shade into mipmapped RGBA8.
const COMP_CINEMA_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uBase;
uniform sampler2D uHouse;
uniform float uShade;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec3 b = texelFetch(uBase, p, 0).rgb;
  vec3 h = texelFetch(uHouse, p, 0).rgb;
  vec3 lit = (b * b * 2.0) + (h * h * 2.0) * uShade;
  uOut = vec4(sqrt(clamp(lit * 0.5, 0.0, 1.0)), 1.0);
}`;

// Extracts pure basis maps for Penthouse: day, dusk, night, lamp, spill.
const PACK_PENTHOUSE_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uB0;   // t=0, shade=0, a = 1 (ext) or 2 (int)
uniform sampler2D uB1;   // t=1, shade=0
uniform sampler2D uB2;   // t=2, shade=0
uniform sampler2D uB2s;  // t=2, shade=1
uniform sampler2D uB2g;  // t=2, shade=0, glow=1
uniform int uSlot;       // 0=day, 1=dusk, 2=night, 3=lamp, 4=spill
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 b0 = texelFetch(uB0, p, 0);
  vec3 b1 = texelFetch(uB1, p, 0).rgb;
  vec3 b2 = texelFetch(uB2, p, 0).rgb;
  vec3 b2s = texelFetch(uB2s, p, 0).rgb;
  vec3 b2g = texelFetch(uB2g, p, 0).rgb;
  float inside = b0.a > 1.5 ? 1.0 : 0.0;
  vec3 lamp = max(vec3(0.0), b2s - b2);
  vec3 c;
  if (uSlot == 0) {
    c = max(vec3(0.0), b0.rgb - inside * (0.28 * 0.43) * lamp);
  } else if (uSlot == 1) {
    c = max(vec3(0.0), b1 - mix(0.30, 0.64 * 0.43, inside) * lamp);
  } else if (uSlot == 2) {
    c = max(vec3(0.0), b2 - mix(0.60, 0.43, inside) * lamp);
  } else if (uSlot == 3) {
    c = lamp;
  } else {
    c = max(vec3(0.0), (b2g - b2) / 1.72);
  }
  uOut = vec4(sqrt(clamp(c * 0.5, 0.0, 1.0)), inside);
}`;

// Composites Penthouse static = env(t) + lamp * lampWeight(t, shade, inside).
const COMP_PENTHOUSE_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uDay;
uniform sampler2D uDusk;
uniform sampler2D uNight;
uniform sampler2D uLamp;
uniform float uTime;
uniform float uLampExt;
uniform float uLampInt;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 lampS = texelFetch(uLamp, p, 0);
  vec3 lamp = lampS.rgb * lampS.rgb * 2.0;
  float inside = lampS.a;
  vec3 env;
  if (uTime <= 1.0) {
    vec3 d0 = texelFetch(uDay, p, 0).rgb;
    vec3 d1 = texelFetch(uDusk, p, 0).rgb;
    env = mix(d0 * d0 * 2.0, d1 * d1 * 2.0, uTime);
  } else {
    vec3 d1 = texelFetch(uDusk, p, 0).rgb;
    vec3 d2 = texelFetch(uNight, p, 0).rgb;
    env = mix(d1 * d1 * 2.0, d2 * d2 * 2.0, uTime - 1.0);
  }
  vec3 lit = env + lamp * mix(uLampExt, uLampInt, inside);
  uOut = vec4(sqrt(clamp(lit * 0.5, 0.0, 1.0)), 1.0);
}`;

export interface BakedRoomTextures {
  world: World;
  penthouse: boolean;
  width: number;
  height: number;
  // Basis maps (RGBA8 sqrt-encoded, mipmapped for direct easing reads if needed).
  cinemaBase?: RenderTarget2D;
  cinemaHouse?: RenderTarget2D;
  day?: RenderTarget2D;
  dusk?: RenderTarget2D;
  night?: RenderTarget2D;
  lamp?: RenderTarget2D;
  spill: RenderTarget2D;
  // Active composited static map for steady-state rendering (mipmapped + anisotropic).
  staticMap: RenderTarget2D;
  lastTime: number;
  lastShade: number;
  hasMipmaps: boolean;
  basisMipmapped: boolean;
}

const CUBE_FACES: Array<{
  target: number;
  fwd: [number, number, number];
  right: [number, number, number];
  up: [number, number, number];
}> = [
  // OpenGL cubemap face coordinate conventions (+X, -X, +Y, -Y, +Z, -Z).
  { target: 0x8515, fwd: [1, 0, 0], right: [0, 0, -1], up: [0, -1, 0] },
  { target: 0x8516, fwd: [-1, 0, 0], right: [0, 0, 1], up: [0, -1, 0] },
  { target: 0x8517, fwd: [0, 1, 0], right: [1, 0, 0], up: [0, 0, 1] },
  { target: 0x8518, fwd: [0, -1, 0], right: [1, 0, 0], up: [0, 0, -1] },
  { target: 0x8519, fwd: [0, 0, 1], right: [1, 0, 0], up: [0, -1, 0] },
  { target: 0x851a, fwd: [0, 0, -1], right: [-1, 0, 0], up: [0, -1, 0] },
];

export class RoomBaker {
  private readonly gl: WebGL2RenderingContext;
  private readonly emptyVao: WebGLVertexArrayObject;
  private readonly caps: Caps;
  private readonly anisoExt: EXT_texture_filter_anisotropic | null;
  private readonly maxAniso: number;

  private readonly bakeCinemaProg: WebGLProgram;
  private readonly bakePenthouseProg: WebGLProgram;
  private readonly dilateProg: WebGLProgram;
  private readonly packCinemaProg: WebGLProgram;
  private readonly compCinemaProg: WebGLProgram;
  private readonly packPenthouseProg: WebGLProgram;
  private readonly compPenthouseProg: WebGLProgram;
  private readonly domeBakeProg: WebGLProgram;

  private readonly whiteTex: WebGLTexture;
  private readonly blackTex: WebGLTexture;

  readonly rooms = new Map<World, BakedRoomTextures>();
  skyCube: WebGLTexture | null = null;

  constructor(
    gl: WebGL2RenderingContext,
    emptyVao: WebGLVertexArrayObject,
    caps: Caps,
  ) {
    this.gl = gl;
    this.emptyVao = emptyVao;
    this.caps = caps;
    this.anisoExt = gl.getExtension("EXT_texture_filter_anisotropic");
    this.maxAniso = this.anisoExt
      ? Math.min(8, gl.getParameter(this.anisoExt.MAX_TEXTURE_MAX_ANISOTROPY_EXT) as number)
      : 1;

    // Modify bakePenthouseFrag so valid texels encode `a = 1.0 + inside` (1 ext, 2 int).
    const bakePenthouseTagged = bakePenthouseFrag.replace(
      "vec4 shown(vec3 c){return vec4(c,1.);}",
      "vec4 shown(vec3 c){return vec4(c, at.z > 4.02 ? 2.0 : 1.0);}",
    );

    this.bakeCinemaProg = linkProgram(gl, bakeWorldVert, bakeCinemaFrag, "bake-cinema");
    this.bakePenthouseProg = linkProgram(gl, bakeWorldVert, bakePenthouseTagged, "bake-penthouse");
    this.dilateProg = linkProgram(gl, FULLSCREEN_VERT, DILATE_FRAG, "bake-dilate");
    this.packCinemaProg = linkProgram(gl, FULLSCREEN_VERT, PACK_CINEMA_FRAG, "pack-cinema");
    this.compCinemaProg = linkProgram(gl, FULLSCREEN_VERT, COMP_CINEMA_FRAG, "comp-cinema");
    this.packPenthouseProg = linkProgram(gl, FULLSCREEN_VERT, PACK_PENTHOUSE_FRAG, "pack-penthouse");
    this.compPenthouseProg = linkProgram(gl, FULLSCREEN_VERT, COMP_PENTHOUSE_FRAG, "comp-penthouse");
    this.domeBakeProg = linkProgram(gl, FULLSCREEN_VERT, domeBakeFrag, "bake-sky-cube");

    this.whiteTex = createTexture2D(gl, 1, 1, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.NEAREST);
    gl.bindTexture(gl.TEXTURE_2D, this.whiteTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([255, 255, 255, 255]));
    this.blackTex = createTexture2D(gl, 1, 1, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.NEAREST);
    gl.bindTexture(gl.TEXTURE_2D, this.blackTex);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([0, 0, 0, 255]));
    gl.bindTexture(gl.TEXTURE_2D, null);
  }

  private configureMipmappedSampler(tex: WebGLTexture): void {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    if (this.anisoExt && this.maxAniso > 1) {
      gl.texParameterf(gl.TEXTURE_2D, this.anisoExt.TEXTURE_MAX_ANISOTROPY_EXT, this.maxAniso);
    }
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.bindTexture(gl.TEXTURE_2D, null);
  }

  private ensureSkyCube(): void {
    if (this.skyCube) return;
    const gl = this.gl;
    const size = 1024;
    const cube = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    for (const f of CUBE_FACES) {
      gl.texImage2D(f.target, 0, gl.RGBA8, size, size, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    }

    const fbo = gl.createFramebuffer()!;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.viewport(0, 0, size, size);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.domeBakeProg);
    gl.bindVertexArray(this.emptyVao);
    const uRight = gl.getUniformLocation(this.domeBakeProg, "uRight");
    const uUp = gl.getUniformLocation(this.domeBakeProg, "uUp");
    const uFwd = gl.getUniformLocation(this.domeBakeProg, "uForward");
    const uSize = gl.getUniformLocation(this.domeBakeProg, "uTargetSize");
    gl.uniform2i(uSize, size, size);

    for (const f of CUBE_FACES) {
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, f.target, cube, 0);
      gl.uniform3f(uRight, f.right[0], f.right[1], f.right[2]);
      gl.uniform3f(uUp, f.up[0], f.up[1], f.up[2]);
      gl.uniform3f(uFwd, f.fwd[0], f.fwd[1], f.fwd[2]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.deleteFramebuffer(fbo);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, null);
    this.skyCube = cube;
  }

  private renderBasisPass(
    mesh: RoomGpuMesh,
    prog: WebGLProgram,
    dst: RenderTarget2D,
    scratch: RenderTarget2D,
    shade: number,
    glow: number,
    time: number,
    filmTex: WebGLTexture,
  ): void {
    const gl = this.gl;
    const scr = WORLDS[mesh.world].screen;
    gl.bindFramebuffer(gl.FRAMEBUFFER, dst.fbo);
    gl.viewport(0, 0, dst.width, dst.height);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);

    gl.useProgram(prog);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, filmTex);
    gl.uniform1i(gl.getUniformLocation(prog, "film"), 0);
    gl.uniform4f(gl.getUniformLocation(prog, "p.light"), shade, glow, 1.0, time);
    gl.uniform4f(
      gl.getUniformLocation(prog, "p.screen"),
      scr.center[0], scr.center[1], scr.center[2], scr.half[0],
    );
    gl.uniform4f(gl.getUniformLocation(prog, "p.eye"), 0, 0, 0, 0);
    gl.uniform4f(
      gl.getUniformLocation(prog, "p.orientation"),
      scr.angles[0], scr.angles[1], scr.angles[2], scr.half[1],
    );

    gl.bindVertexArray(mesh.vao);
    for (let i = 0; i < mesh.clusters.length; i++) {
      const c = mesh.clusters[i]!;
      if (!c.usesAtlas) continue;
      gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
    }

    // Two 1-texel dilation passes fill the 2-pixel gutters around every chart.
    gl.useProgram(this.dilateProg);
    gl.bindVertexArray(this.emptyVao);
    const uSrc = gl.getUniformLocation(this.dilateProg, "uSrc");
    const uSize = gl.getUniformLocation(this.dilateProg, "uSize");
    gl.uniform2i(uSize, dst.width, dst.height);

    gl.bindFramebuffer(gl.FRAMEBUFFER, scratch.fbo);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, dst.texture);
    gl.uniform1i(uSrc, 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindFramebuffer(gl.FRAMEBUFFER, dst.fbo);
    gl.bindTexture(gl.TEXTURE_2D, scratch.texture);
    gl.uniform1i(uSrc, 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  /** Bakes static basis maps for `mesh` once on GPU using veron's shaders. */
  bakeRoom(mesh: RoomGpuMesh): BakedRoomTextures {
    const existing = this.rooms.get(mesh.world);
    if (existing) return existing;

    const gl = this.gl;
    const w = mesh.atlasW;
    const h = mesh.atlasH;
    const penthouse = WORLDS[mesh.world].inPenthouse;
    const hdrFmt = this.caps.colorBufferHalfFloat ? gl.RGBA16F : gl.RGBA8;
    const hdrType = this.caps.colorBufferHalfFloat ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE;

    const makeHdr = () => createRenderTarget2D(gl, w, h, hdrFmt, gl.RGBA, hdrType, gl.NEAREST);
    const makeLdr = () => createRenderTarget2D(gl, w, h, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR);

    if (!penthouse) {
      const scratch = makeHdr();
      const b0 = makeHdr();
      const b1 = makeHdr();
      const b2 = makeHdr();

      this.renderBasisPass(mesh, this.bakeCinemaProg, b0, scratch, 0, 0, 0, this.blackTex);
      this.renderBasisPass(mesh, this.bakeCinemaProg, b1, scratch, 1, 0, 0, this.blackTex);
      this.renderBasisPass(mesh, this.bakeCinemaProg, b2, scratch, 0, 1, 0, this.whiteTex);

      const cinemaBase = makeLdr();
      const cinemaHouse = makeLdr();
      const spill = makeLdr();
      const staticMap = makeLdr();

      gl.disable(gl.DEPTH_TEST);
      gl.disable(gl.BLEND);
      gl.disable(gl.CULL_FACE);
      gl.useProgram(this.packCinemaProg);
      gl.bindVertexArray(this.emptyVao);
      gl.viewport(0, 0, w, h);
      const uA = gl.getUniformLocation(this.packCinemaProg, "uA");
      const uB = gl.getUniformLocation(this.packCinemaProg, "uB");
      const uMode = gl.getUniformLocation(this.packCinemaProg, "uMode");

      // Pack base
      gl.bindFramebuffer(gl.FRAMEBUFFER, cinemaBase.fbo);
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, b0.texture); gl.uniform1i(uA, 0);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, b0.texture); gl.uniform1i(uB, 1);
      gl.uniform1i(uMode, 0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      // Pack house delta
      gl.bindFramebuffer(gl.FRAMEBUFFER, cinemaHouse.fbo);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, b1.texture); gl.uniform1i(uB, 1);
      gl.uniform1i(uMode, 1);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      // Pack spill delta
      gl.bindFramebuffer(gl.FRAMEBUFFER, spill.fbo);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, b2.texture); gl.uniform1i(uB, 1);
      gl.uniform1i(uMode, 1);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      gl.bindVertexArray(null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);

      disposeRenderTarget2D(gl, scratch);
      disposeRenderTarget2D(gl, b0);
      disposeRenderTarget2D(gl, b1);
      disposeRenderTarget2D(gl, b2);

      this.configureMipmappedSampler(spill.texture);

      const baked: BakedRoomTextures = {
        world: mesh.world,
        penthouse: false,
        width: w,
        height: h,
        cinemaBase,
        cinemaHouse,
        spill,
        staticMap,
        lastTime: -999,
        lastShade: -999,
        hasMipmaps: false,
        basisMipmapped: true,
      };
      this.rooms.set(mesh.world, baked);
      this.updateStaticMap(baked, 0, 0.36, true);
      return baked;
    }

    // Penthouse: bake shared sky cubemap + 5 basis passes.
    this.ensureSkyCube();
    const scratch = makeHdr();
    const b0 = makeHdr();
    const b1 = makeHdr();
    const b2 = makeHdr();
    const b2s = makeHdr();
    const b2g = makeHdr();

    this.renderBasisPass(mesh, this.bakePenthouseProg, b0, scratch, 0, 0, 0, this.blackTex);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b1, scratch, 0, 0, 1, this.blackTex);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b2, scratch, 0, 0, 2, this.blackTex);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b2s, scratch, 1, 0, 2, this.blackTex);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b2g, scratch, 0, 1, 2, this.whiteTex);

    const day = makeLdr();
    const dusk = makeLdr();
    const night = makeLdr();
    const lamp = makeLdr();
    const spill = makeLdr();
    const staticMap = makeLdr();

    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.packPenthouseProg);
    gl.bindVertexArray(this.emptyVao);
    gl.viewport(0, 0, w, h);

    gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, b0.texture);
    gl.uniform1i(gl.getUniformLocation(this.packPenthouseProg, "uB0"), 0);
    gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, b1.texture);
    gl.uniform1i(gl.getUniformLocation(this.packPenthouseProg, "uB1"), 1);
    gl.activeTexture(gl.TEXTURE2); gl.bindTexture(gl.TEXTURE_2D, b2.texture);
    gl.uniform1i(gl.getUniformLocation(this.packPenthouseProg, "uB2"), 2);
    gl.activeTexture(gl.TEXTURE3); gl.bindTexture(gl.TEXTURE_2D, b2s.texture);
    gl.uniform1i(gl.getUniformLocation(this.packPenthouseProg, "uB2s"), 3);
    gl.activeTexture(gl.TEXTURE4); gl.bindTexture(gl.TEXTURE_2D, b2g.texture);
    gl.uniform1i(gl.getUniformLocation(this.packPenthouseProg, "uB2g"), 4);

    const uSlot = gl.getUniformLocation(this.packPenthouseProg, "uSlot");
    const slots = [day, dusk, night, lamp, spill];
    for (let s = 0; s < slots.length; s++) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, slots[s]!.fbo);
      gl.uniform1i(uSlot, s);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);

    disposeRenderTarget2D(gl, scratch);
    disposeRenderTarget2D(gl, b0);
    disposeRenderTarget2D(gl, b1);
    disposeRenderTarget2D(gl, b2);
    disposeRenderTarget2D(gl, b2s);
    disposeRenderTarget2D(gl, b2g);

    // Only mipmap spill during cold load; basis maps (day/dusk/night/lamp)
    // are mipmapped lazily on the first easing frame to keep cold load <= 300 ms.
    this.configureMipmappedSampler(spill.texture);

    const baked: BakedRoomTextures = {
      world: mesh.world,
      penthouse: true,
      width: w,
      height: h,
      day,
      dusk,
      night,
      lamp,
      spill,
      staticMap,
      lastTime: -999,
      lastShade: -999,
      hasMipmaps: false,
      basisMipmapped: false,
    };
    this.rooms.set(mesh.world, baked);
    this.updateStaticMap(baked, 1, 0.36, true);
    return baked;
  }

  /** Lazily generates mipmaps on penthouse basis textures when time-of-day eases. */
  ensureBasisMipmaps(baked: BakedRoomTextures): void {
    if (!baked.penthouse || baked.basisMipmapped) return;
    if (baked.day) this.configureMipmappedSampler(baked.day.texture);
    if (baked.dusk) this.configureMipmappedSampler(baked.dusk.texture);
    if (baked.night) this.configureMipmappedSampler(baked.night.texture);
    if (baked.lamp) this.configureMipmappedSampler(baked.lamp.texture);
    baked.basisMipmapped = true;
  }

  /**
   * Recomposites `baked.staticMap` only when `timeOfDay` or `shade` changed.
   * Returns true if `staticMap` is up-to-date (caller can sample single staticMap);
   * returns false when easing rapidly if caller prefers direct basis blend.
   */
  updateStaticMap(
    baked: BakedRoomTextures,
    time: number,
    shade: number,
    generateMips = true,
  ): void {
    const t = baked.penthouse ? Math.max(0, Math.min(2, time)) : 0;
    if (
      Math.abs(baked.lastTime - t) < 1e-4 &&
      Math.abs(baked.lastShade - shade) < 1e-4 &&
      (!generateMips || baked.hasMipmaps)
    ) {
      return;
    }

    const gl = this.gl;
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.bindFramebuffer(gl.FRAMEBUFFER, baked.staticMap.fbo);
    gl.viewport(0, 0, baked.width, baked.height);
    gl.bindVertexArray(this.emptyVao);

    if (!baked.penthouse) {
      gl.useProgram(this.compCinemaProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, baked.cinemaBase!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compCinemaProg, "uBase"), 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, baked.cinemaHouse!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compCinemaProg, "uHouse"), 1);
      gl.uniform1f(gl.getUniformLocation(this.compCinemaProg, "uShade"), shade);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    } else {
      const s = Math.max(0, Math.min(1, (t - 0.25) / 1.5));
      const lamps = s * s * (3 - 2 * s);
      gl.useProgram(this.compPenthouseProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, baked.day!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compPenthouseProg, "uDay"), 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, baked.dusk!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compPenthouseProg, "uDusk"), 1);
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, baked.night!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compPenthouseProg, "uNight"), 2);
      gl.activeTexture(gl.TEXTURE3);
      gl.bindTexture(gl.TEXTURE_2D, baked.lamp!.texture);
      gl.uniform1i(gl.getUniformLocation(this.compPenthouseProg, "uLamp"), 3);
      gl.uniform1f(gl.getUniformLocation(this.compPenthouseProg, "uTime"), t);
      gl.uniform1f(gl.getUniformLocation(this.compPenthouseProg, "uLampExt"), lamps * (0.6 + shade));
      gl.uniform1f(
        gl.getUniformLocation(this.compPenthouseProg, "uLampInt"),
        (0.28 + 0.72 * lamps) * (0.43 + shade),
      );
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);

    if (generateMips) {
      this.configureMipmappedSampler(baked.staticMap.texture);
      baked.hasMipmaps = true;
    } else {
      gl.bindTexture(gl.TEXTURE_2D, baked.staticMap.texture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.bindTexture(gl.TEXTURE_2D, null);
      baked.hasMipmaps = false;
    }
    baked.lastTime = t;
    baked.lastShade = shade;
  }

  dispose(): void {
    const gl = this.gl;
    for (const b of this.rooms.values()) {
      if (b.cinemaBase) disposeRenderTarget2D(gl, b.cinemaBase);
      if (b.cinemaHouse) disposeRenderTarget2D(gl, b.cinemaHouse);
      if (b.day) disposeRenderTarget2D(gl, b.day);
      if (b.dusk) disposeRenderTarget2D(gl, b.dusk);
      if (b.night) disposeRenderTarget2D(gl, b.night);
      if (b.lamp) disposeRenderTarget2D(gl, b.lamp);
      disposeRenderTarget2D(gl, b.spill);
      disposeRenderTarget2D(gl, b.staticMap);
    }
    this.rooms.clear();
    if (this.skyCube) {
      gl.deleteTexture(this.skyCube);
      this.skyCube = null;
    }
    gl.deleteTexture(this.whiteTex);
    gl.deleteTexture(this.blackTex);
    gl.deleteProgram(this.bakeCinemaProg);
    gl.deleteProgram(this.bakePenthouseProg);
    gl.deleteProgram(this.dilateProg);
    gl.deleteProgram(this.packCinemaProg);
    gl.deleteProgram(this.compCinemaProg);
    gl.deleteProgram(this.packPenthouseProg);
    gl.deleteProgram(this.compPenthouseProg);
    gl.deleteProgram(this.domeBakeProg);
  }
}
