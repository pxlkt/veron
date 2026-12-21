//! GPU UV-space smooth lightmap baker and pre-baked RGB sky cubemap driven
//! directly by veron's transpiled src/world.frag and src/penthouse.glsl shaders.
//! Packs smooth lighting/irradiance (RGB) and film spill scalar (A) into one
//! 1024x1024 RGBA8 texture so eye passes stay L2-cache-resident.
import type { World } from "../contract.ts";
import {
  bakeCinemaFrag,
  bakePenthouseFrag,
  bakeWorldVert,
  deckAoBakeFrag,
  deckTeakBakeFrag,
  domeBakeFrag,
  domeBakeRgbFrag,
  hashBakeFrag,
  marbleFieldBakeFrag,
  walnutLutBakeFrag,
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

// 1-texel dilation pass fills the 2-pixel gutters around every chart.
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

// Cinema basis pack: uMode=0 -> base RGB (range [0,2]) + spillScalar in A (range [0,2]);
// uMode=1 -> house delta RGB (range [0,2]).
const PACK_CINEMA_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uA;
uniform sampler2D uB;
uniform int uMode;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 a = texelFetch(uA, p, 0);
  if (uMode == 0) {
    float sp = max(0.0, a.a - 1.0);
    uOut = vec4(sqrt(clamp(a.rgb * 0.5, 0.0, 1.0)), sqrt(clamp(sp * 0.5, 0.0, 1.0)));
  } else {
    vec3 d = max(vec3(0.0), texelFetch(uB, p, 0).rgb - a.rgb);
    uOut = vec4(sqrt(clamp(d * 0.5, 0.0, 1.0)), 1.0);
  }
}`;

// Composites Cinema staticMap = base + house * shade, preserving spillScalar in A.
const COMP_CINEMA_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uBase;
uniform sampler2D uHouse;
uniform float uShade;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 b = texelFetch(uBase, p, 0);
  vec3 h = texelFetch(uHouse, p, 0).rgb;
  vec3 lit = (b.rgb * b.rgb * 2.0) + (h * h * 2.0) * uShade;
  uOut = vec4(sqrt(clamp(lit * 0.5, 0.0, 1.0)), b.a);
}`;

// Extracts pure irradiance basis maps for Penthouse (range [0, 3.0]):
// slot 0=day (A=spillScalar), 1=dusk, 2=night, 3=lamp (A=inside).
const PACK_PENTHOUSE_FRAG = `#version 300 es
precision highp float;
uniform sampler2D uB0;   // t=0, shade=0, a = 1 (ext) or 2 (int)
uniform sampler2D uB1;   // t=1, shade=0
uniform sampler2D uB2;   // t=2, shade=0
uniform sampler2D uB2s;  // t=2, shade=1, a = 1 + spillScalar
uniform int uSlot;
layout(location=0) out vec4 uOut;
void main() {
  ivec2 p = ivec2(gl_FragCoord.xy);
  vec4 b0 = texelFetch(uB0, p, 0);
  vec3 b1 = texelFetch(uB1, p, 0).rgb;
  vec3 b2 = texelFetch(uB2, p, 0).rgb;
  vec4 b2s = texelFetch(uB2s, p, 0);
  float inside = b0.a > 1.5 ? 1.0 : 0.0;
  vec3 lamp = max(vec3(0.0), b2s.rgb - b2);
  vec3 c;
  float alpha = inside;
  if (uSlot == 0) {
    c = max(vec3(0.0), b0.rgb - inside * (0.28 * 0.43) * lamp);
    alpha = sqrt(clamp(max(0.0, b2s.a - 1.0) * 0.5, 0.0, 1.0));
  } else if (uSlot == 1) {
    c = max(vec3(0.0), b1 - mix(0.30, 0.64 * 0.43, inside) * lamp);
  } else if (uSlot == 2) {
    c = max(vec3(0.0), b2 - mix(0.60, 0.43, inside) * lamp);
  } else {
    c = lamp;
  }
  uOut = vec4(sqrt(clamp(c * (1.0 / 3.0), 0.0, 1.0)), alpha);
}`;

// Composites Penthouse staticMap = env(t) + lamp * lampWeight(t, shade, inside),
// preserving spillScalar from uDay.a in staticMap.a.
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
  vec4 dayS = texelFetch(uDay, p, 0);
  vec4 lampS = texelFetch(uLamp, p, 0);
  vec3 lamp = lampS.rgb * lampS.rgb * 3.0;
  float inside = lampS.a;
  vec3 env;
  if (uTime <= 1.0) {
    vec3 d1 = texelFetch(uDusk, p, 0).rgb;
    env = mix(dayS.rgb * dayS.rgb * 3.0, d1 * d1 * 3.0, uTime);
  } else {
    vec3 d1 = texelFetch(uDusk, p, 0).rgb;
    vec3 d2 = texelFetch(uNight, p, 0).rgb;
    env = mix(d1 * d1 * 3.0, d2 * d2 * 3.0, uTime - 1.0);
  }
  vec3 lit = env + lamp * mix(uLampExt, uLampInt, inside);
  uOut = vec4(sqrt(clamp(lit * (1.0 / 3.0), 0.0, 1.0)), dayS.a);
}`;

export interface BakedRoomTextures {
  world: World;
  penthouse: boolean;
  width: number;
  height: number;
  cinemaBase?: RenderTarget2D;
  cinemaHouse?: RenderTarget2D;
  day?: RenderTarget2D;
  dusk?: RenderTarget2D;
  night?: RenderTarget2D;
  lamp?: RenderTarget2D;
  staticMap: RenderTarget2D;
  lastTime: number;
  lastShade: number;
  hasMipmaps: boolean;
}

const CUBE_FACES: Array<{
  target: number;
  fwd: [number, number, number];
  right: [number, number, number];
  up: [number, number, number];
}> = [
  { target: 0x8515, fwd: [1, 0, 0], right: [0, 0, -1], up: [0, -1, 0] },
  { target: 0x8516, fwd: [-1, 0, 0], right: [0, 0, 1], up: [0, -1, 0] },
  { target: 0x8517, fwd: [0, 1, 0], right: [1, 0, 0], up: [0, 0, 1] },
  { target: 0x8518, fwd: [0, -1, 0], right: [1, 0, 0], up: [0, 0, -1] },
  { target: 0x8519, fwd: [0, 0, 1], right: [1, 0, 0], up: [0, -1, 0] },
  { target: 0x851a, fwd: [0, 0, -1], right: [-1, 0, 0], up: [0, -1, 0] },
];

const SKY_HI_RES = 1024;
const SKY_EASE_RES = 256;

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
  private readonly domeBakeRgbProg: WebGLProgram;
  private readonly hashBakeProg: WebGLProgram;
  private readonly deckAoBakeProg: WebGLProgram;
  private readonly deckTeakBakeProg: WebGLProgram;
  private readonly walnutLutBakeProg: WebGLProgram;
  private readonly marbleFieldBakeProg: WebGLProgram;

  // Cached uniform locations for zero-allocation steady & easing updates.
  private readonly uCompCinBase: WebGLUniformLocation | null;
  private readonly uCompCinHouse: WebGLUniformLocation | null;
  private readonly uCompCinShade: WebGLUniformLocation | null;
  private readonly uCompPenDay: WebGLUniformLocation | null;
  private readonly uCompPenDusk: WebGLUniformLocation | null;
  private readonly uCompPenNight: WebGLUniformLocation | null;
  private readonly uCompPenLamp: WebGLUniformLocation | null;
  private readonly uCompPenTime: WebGLUniformLocation | null;
  private readonly uCompPenLampExt: WebGLUniformLocation | null;
  private readonly uCompPenLampInt: WebGLUniformLocation | null;
  private readonly uRgbMaskCube: WebGLUniformLocation | null;
  private readonly uRgbRight: WebGLUniformLocation | null;
  private readonly uRgbUp: WebGLUniformLocation | null;
  private readonly uRgbFwd: WebGLUniformLocation | null;
  private readonly uRgbSize: WebGLUniformLocation | null;
  private readonly uRgbLight: WebGLUniformLocation | null;

  private readonly blackTex: WebGLTexture;
  private skyFbo: WebGLFramebuffer | null = null;
  skyMaskCube: WebGLTexture | null = null;
  private skyRgbHiCube: WebGLTexture | null = null;
  private skyRgbEaseCube: WebGLTexture | null = null;
  private lastSkyTime = -999;
  private lastSkyHiRes = false;

  readonly rooms = new Map<World, BakedRoomTextures>();
  activeSkyCube: WebGLTexture | null = null;
  hashMainTex: RenderTarget2D | null = null;
  deckAoTex: RenderTarget2D | null = null;
  deckTeakTex: RenderTarget2D | null = null;
  walnutLutTex: RenderTarget2D | null = null;
  marbleFieldTex: RenderTarget2D | null = null;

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

    this.bakeCinemaProg = linkProgram(gl, bakeWorldVert, bakeCinemaFrag, "bake-cinema");
    this.bakePenthouseProg = linkProgram(gl, bakeWorldVert, bakePenthouseFrag, "bake-penthouse");
    this.dilateProg = linkProgram(gl, FULLSCREEN_VERT, DILATE_FRAG, "bake-dilate");
    this.packCinemaProg = linkProgram(gl, FULLSCREEN_VERT, PACK_CINEMA_FRAG, "pack-cinema");
    this.compCinemaProg = linkProgram(gl, FULLSCREEN_VERT, COMP_CINEMA_FRAG, "comp-cinema");
    this.packPenthouseProg = linkProgram(gl, FULLSCREEN_VERT, PACK_PENTHOUSE_FRAG, "pack-penthouse");
    this.compPenthouseProg = linkProgram(gl, FULLSCREEN_VERT, COMP_PENTHOUSE_FRAG, "comp-penthouse");
    this.domeBakeProg = linkProgram(gl, FULLSCREEN_VERT, domeBakeFrag, "bake-sky-mask");
    this.domeBakeRgbProg = linkProgram(gl, FULLSCREEN_VERT, domeBakeRgbFrag, "bake-sky-rgb");
    this.hashBakeProg = linkProgram(gl, FULLSCREEN_VERT, hashBakeFrag, "bake-hash-lut");
    this.deckAoBakeProg = linkProgram(gl, FULLSCREEN_VERT, deckAoBakeFrag, "bake-deck-ao");
    this.deckTeakBakeProg = linkProgram(gl, FULLSCREEN_VERT, deckTeakBakeFrag, "bake-deck-teak");
    this.walnutLutBakeProg = linkProgram(gl, FULLSCREEN_VERT, walnutLutBakeFrag, "bake-walnut-lut");
    this.marbleFieldBakeProg = linkProgram(gl, FULLSCREEN_VERT, marbleFieldBakeFrag, "bake-marble-field");

    this.uCompCinBase = gl.getUniformLocation(this.compCinemaProg, "uBase");
    this.uCompCinHouse = gl.getUniformLocation(this.compCinemaProg, "uHouse");
    this.uCompCinShade = gl.getUniformLocation(this.compCinemaProg, "uShade");
    this.uCompPenDay = gl.getUniformLocation(this.compPenthouseProg, "uDay");
    this.uCompPenDusk = gl.getUniformLocation(this.compPenthouseProg, "uDusk");
    this.uCompPenNight = gl.getUniformLocation(this.compPenthouseProg, "uNight");
    this.uCompPenLamp = gl.getUniformLocation(this.compPenthouseProg, "uLamp");
    this.uCompPenTime = gl.getUniformLocation(this.compPenthouseProg, "uTime");
    this.uCompPenLampExt = gl.getUniformLocation(this.compPenthouseProg, "uLampExt");
    this.uCompPenLampInt = gl.getUniformLocation(this.compPenthouseProg, "uLampInt");
    this.uRgbMaskCube = gl.getUniformLocation(this.domeBakeRgbProg, "uSkyMaskCube");
    this.uRgbRight = gl.getUniformLocation(this.domeBakeRgbProg, "uRight");
    this.uRgbUp = gl.getUniformLocation(this.domeBakeRgbProg, "uUp");
    this.uRgbFwd = gl.getUniformLocation(this.domeBakeRgbProg, "uForward");
    this.uRgbSize = gl.getUniformLocation(this.domeBakeRgbProg, "uTargetSize");
    this.uRgbLight = gl.getUniformLocation(this.domeBakeRgbProg, "p.light");

    this.blackTex = createTexture2D(gl, 1, 1, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.NEAREST);
    gl.bindTexture(gl.TEXTURE_2D, this.blackTex);
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      0,
      0,
      0,
      1,
      1,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      new Uint8Array([0, 0, 0, 255]),
    );
    gl.bindTexture(gl.TEXTURE_2D, null);
  }

  private createCubemap(size: number): WebGLTexture {
    const gl = this.gl;
    const cube = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, cube);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_CUBE_MAP, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    for (let i = 0; i < CUBE_FACES.length; i++) {
      gl.texImage2D(CUBE_FACES[i]!.target, 0, gl.RGB10_A2, size, size, 0, gl.RGBA, gl.UNSIGNED_INT_2_10_10_10_REV, null);
    }
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, null);
    return cube;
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

  private ensureHashLuts(): void {
    if (this.hashMainTex) return;
    const gl = this.gl;
    this.hashMainTex = createRenderTarget2D(gl, 1024, 512, gl.R8, gl.RED, gl.UNSIGNED_BYTE, gl.LINEAR);
    this.deckAoTex = createRenderTarget2D(gl, 128, 128, gl.R8, gl.RED, gl.UNSIGNED_BYTE, gl.LINEAR);
    this.deckTeakTex = createRenderTarget2D(gl, 128, 4096, gl.R8, gl.RED, gl.UNSIGNED_BYTE, gl.LINEAR);
    this.walnutLutTex = createRenderTarget2D(gl, 128, 4096, gl.RG8, gl.RG, gl.UNSIGNED_BYTE, gl.LINEAR);
    const mfFmt = this.caps.colorBufferHalfFloat ? gl.RG16F : gl.RG8;
    const mfType = this.caps.colorBufferHalfFloat ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE;
    this.marbleFieldTex = createRenderTarget2D(gl, 512, 512, mfFmt, gl.RG, mfType, gl.LINEAR);

    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.emptyVao);

    gl.useProgram(this.hashBakeProg);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.hashMainTex.fbo);
    gl.viewport(0, 0, 1024, 512);
    gl.uniform2f(gl.getUniformLocation(this.hashBakeProg, "uOrigin"), -512, -144);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.useProgram(this.deckAoBakeProg);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.deckAoTex.fbo);
    gl.viewport(0, 0, 128, 128);
    gl.uniform2i(gl.getUniformLocation(this.deckAoBakeProg, "uTargetSize"), 128, 128);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.useProgram(this.deckTeakBakeProg);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.deckTeakTex.fbo);
    gl.viewport(0, 0, 128, 4096);
    gl.uniform2i(gl.getUniformLocation(this.deckTeakBakeProg, "uTargetSize"), 128, 4096);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.useProgram(this.walnutLutBakeProg);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.walnutLutTex.fbo);
    gl.viewport(0, 0, 128, 4096);
    gl.uniform2i(gl.getUniformLocation(this.walnutLutBakeProg, "uTargetSize"), 128, 4096);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.useProgram(this.marbleFieldBakeProg);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.marbleFieldTex.fbo);
    gl.viewport(0, 0, 512, 512);
    gl.uniform2i(gl.getUniformLocation(this.marbleFieldBakeProg, "uTargetSize"), 512, 512);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  private ensureSkyCubes(): void {
    this.ensureHashLuts();
    if (this.skyMaskCube) return;
    const gl = this.gl;
    this.skyMaskCube = this.createCubemap(SKY_HI_RES);
    this.skyRgbHiCube = this.createCubemap(SKY_HI_RES);
    this.skyRgbEaseCube = this.createCubemap(SKY_EASE_RES);
    this.skyFbo = gl.createFramebuffer()!;

    gl.bindFramebuffer(gl.FRAMEBUFFER, this.skyFbo);
    gl.viewport(0, 0, SKY_HI_RES, SKY_HI_RES);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.domeBakeProg);
    gl.bindVertexArray(this.emptyVao);
    const uRight = gl.getUniformLocation(this.domeBakeProg, "uRight");
    const uUp = gl.getUniformLocation(this.domeBakeProg, "uUp");
    const uFwd = gl.getUniformLocation(this.domeBakeProg, "uForward");
    const uSize = gl.getUniformLocation(this.domeBakeProg, "uTargetSize");
    gl.uniform2i(uSize, SKY_HI_RES, SKY_HI_RES);

    for (let i = 0; i < CUBE_FACES.length; i++) {
      const f = CUBE_FACES[i]!;
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, f.target, this.skyMaskCube, 0);
      gl.uniform3f(uRight, f.right[0], f.right[1], f.right[2]);
      gl.uniform3f(uUp, f.up[0], f.up[1], f.up[2]);
      gl.uniform3f(uFwd, f.fwd[0], f.fwd[1], f.fwd[2]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    this.updateSkyRgb(1, true);
  }

  /**
   * Re-bakes the pre-lit RGB sky cubemap only when `time` changes. Uses crisp
   * 1024x1024 in steady state and fast 256x256 while time-of-day eases.
   */
  updateSkyRgb(time: number, highRes: boolean): void {
    this.ensureSkyCubes();
    const t = Math.max(0, Math.min(2, time));
    if (
      Math.abs(this.lastSkyTime - t) < 1e-4 &&
      (!highRes || this.lastSkyHiRes)
    ) {
      return;
    }
    const gl = this.gl;
    const size = highRes ? SKY_HI_RES : SKY_EASE_RES;
    const dst = highRes ? this.skyRgbHiCube! : this.skyRgbEaseCube!;

    gl.bindFramebuffer(gl.FRAMEBUFFER, this.skyFbo);
    gl.viewport(0, 0, size, size);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(this.domeBakeRgbProg);
    gl.bindVertexArray(this.emptyVao);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_CUBE_MAP, this.skyMaskCube);
    gl.uniform1i(this.uRgbMaskCube, 0);
    gl.uniform2i(this.uRgbSize, size, size);
    gl.uniform4f(this.uRgbLight, 0, 0, 1, t);

    for (let i = 0; i < CUBE_FACES.length; i++) {
      const f = CUBE_FACES[i]!;
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, f.target, dst, 0);
      gl.uniform3f(this.uRgbRight, f.right[0], f.right[1], f.right[2]);
      gl.uniform3f(this.uRgbUp, f.up[0], f.up[1], f.up[2]);
      gl.uniform3f(this.uRgbFwd, f.fwd[0], f.fwd[1], f.fwd[2]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    this.activeSkyCube = dst;
    this.lastSkyTime = t;
    this.lastSkyHiRes = highRes;
  }

  private renderBasisPass(
    mesh: RoomGpuMesh,
    prog: WebGLProgram,
    dst: RenderTarget2D,
    scratch: RenderTarget2D,
    shade: number,
    spillFlag: number,
    time: number,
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
    gl.bindTexture(gl.TEXTURE_2D, this.blackTex);
    gl.uniform1i(gl.getUniformLocation(prog, "film"), 0);
    gl.uniform4f(gl.getUniformLocation(prog, "p.light"), shade, spillFlag, 1.0, time);
    gl.uniform4f(
      gl.getUniformLocation(prog, "p.screen"),
      scr.center[0], scr.center[1], scr.center[2], scr.half[0],
    );
    gl.uniform4f(gl.getUniformLocation(prog, "p.eye"), 0, 0, 0, 0);
    gl.uniform4f(
      gl.getUniformLocation(prog, "p.orientation"),
      scr.angles[0], scr.angles[1], scr.angles[2], scr.half[1],
    );

    // Rasterize with tiny ±0.03-texel corner jitters followed by exact (0, 0) center
    // so every chart border texel center is covered without top-left tie misses.
    const uJitter = gl.getUniformLocation(prog, "uBakeJitter");
    const jx = 0.06 / dst.width;
    const jy = 0.06 / dst.height;
    const jitters: ReadonlyArray<[number, number]> = [
      [jx, jy],
      [-jx, jy],
      [jx, -jy],
      [-jx, -jy],
      [0, 0],
    ];
    gl.bindVertexArray(mesh.vao);
    for (let j = 0; j < jitters.length; j++) {
      gl.uniform2f(uJitter, jitters[j]![0], jitters[j]![1]);
      for (let i = 0; i < mesh.clusters.length; i++) {
        const c = mesh.clusters[i]!;
        if (!c.usesAtlas) continue;
        gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
      }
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

  /** Bakes smooth lightmap basis textures once per room inside `prepare()`. */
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

      this.renderBasisPass(mesh, this.bakeCinemaProg, b0, scratch, 0, 0, 0);
      this.renderBasisPass(mesh, this.bakeCinemaProg, b1, scratch, 1, 0, 0);

      const cinemaBase = makeLdr();
      const cinemaHouse = makeLdr();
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

      gl.bindFramebuffer(gl.FRAMEBUFFER, cinemaBase.fbo);
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, b0.texture); gl.uniform1i(uA, 0);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_2D, b1.texture); gl.uniform1i(uB, 1);
      gl.uniform1i(uMode, 0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      gl.bindFramebuffer(gl.FRAMEBUFFER, cinemaHouse.fbo);
      gl.uniform1i(uMode, 1);
      gl.drawArrays(gl.TRIANGLES, 0, 3);

      gl.bindVertexArray(null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);

      disposeRenderTarget2D(gl, scratch);
      disposeRenderTarget2D(gl, b0);
      disposeRenderTarget2D(gl, b1);

      const baked: BakedRoomTextures = {
        world: mesh.world,
        penthouse: false,
        width: w,
        height: h,
        cinemaBase,
        cinemaHouse,
        staticMap,
        lastTime: -999,
        lastShade: -999,
        hasMipmaps: false,
      };
      this.rooms.set(mesh.world, baked);
      this.updateStaticMap(baked, 0, 0.36, true);
      return baked;
    }

    // Penthouse: shared sky cubemap + 4 irradiance basis passes.
    this.ensureSkyCubes();
    const scratch = makeHdr();
    const b0 = makeHdr();
    const b1 = makeHdr();
    const b2 = makeHdr();
    const b2s = makeHdr();

    this.renderBasisPass(mesh, this.bakePenthouseProg, b0, scratch, 0, 0, 0);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b1, scratch, 0, 0, 1);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b2, scratch, 0, 0, 2);
    this.renderBasisPass(mesh, this.bakePenthouseProg, b2s, scratch, 1, 1, 2);

    const day = makeLdr();
    const dusk = makeLdr();
    const night = makeLdr();
    const lamp = makeLdr();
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

    const uSlot = gl.getUniformLocation(this.packPenthouseProg, "uSlot");
    const slots = [day, dusk, night, lamp];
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

    const baked: BakedRoomTextures = {
      world: mesh.world,
      penthouse: true,
      width: w,
      height: h,
      day,
      dusk,
      night,
      lamp,
      staticMap,
      lastTime: -999,
      lastShade: -999,
      hasMipmaps: false,
    };
    this.rooms.set(mesh.world, baked);
    this.updateStaticMap(baked, 1, 0.36, true);
    return baked;
  }

  /** Recomposites the 1024x1024 smooth lightmap only when `time` or `shade` changes. */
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
      gl.uniform1i(this.uCompCinBase, 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, baked.cinemaHouse!.texture);
      gl.uniform1i(this.uCompCinHouse, 1);
      gl.uniform1f(this.uCompCinShade, shade);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    } else {
      const s = Math.max(0, Math.min(1, (t - 0.25) / 1.5));
      const lamps = s * s * (3 - 2 * s);
      gl.useProgram(this.compPenthouseProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, baked.day!.texture);
      gl.uniform1i(this.uCompPenDay, 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, baked.dusk!.texture);
      gl.uniform1i(this.uCompPenDusk, 1);
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, baked.night!.texture);
      gl.uniform1i(this.uCompPenNight, 2);
      gl.activeTexture(gl.TEXTURE3);
      gl.bindTexture(gl.TEXTURE_2D, baked.lamp!.texture);
      gl.uniform1i(this.uCompPenLamp, 3);
      gl.uniform1f(this.uCompPenTime, t);
      gl.uniform1f(this.uCompPenLampExt, lamps * (0.6 + shade));
      gl.uniform1f(this.uCompPenLampInt, (0.28 + 0.72 * lamps) * (0.43 + shade));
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
      disposeRenderTarget2D(gl, b.staticMap);
    }
    this.rooms.clear();
    if (this.skyMaskCube) { gl.deleteTexture(this.skyMaskCube); this.skyMaskCube = null; }
    if (this.skyRgbHiCube) { gl.deleteTexture(this.skyRgbHiCube); this.skyRgbHiCube = null; }
    if (this.skyRgbEaseCube) { gl.deleteTexture(this.skyRgbEaseCube); this.skyRgbEaseCube = null; }
    if (this.skyFbo) { gl.deleteFramebuffer(this.skyFbo); this.skyFbo = null; }
    if (this.hashMainTex) { disposeRenderTarget2D(gl, this.hashMainTex); this.hashMainTex = null; }
    if (this.deckAoTex) { disposeRenderTarget2D(gl, this.deckAoTex); this.deckAoTex = null; }
    if (this.deckTeakTex) { disposeRenderTarget2D(gl, this.deckTeakTex); this.deckTeakTex = null; }
    if (this.walnutLutTex) { disposeRenderTarget2D(gl, this.walnutLutTex); this.walnutLutTex = null; }
    if (this.marbleFieldTex) { disposeRenderTarget2D(gl, this.marbleFieldTex); this.marbleFieldTex = null; }
    this.activeSkyCube = null;
    gl.deleteTexture(this.blackTex);
    gl.deleteProgram(this.bakeCinemaProg);
    gl.deleteProgram(this.bakePenthouseProg);
    gl.deleteProgram(this.dilateProg);
    gl.deleteProgram(this.packCinemaProg);
    gl.deleteProgram(this.compCinemaProg);
    gl.deleteProgram(this.packPenthouseProg);
    gl.deleteProgram(this.compPenthouseProg);
    gl.deleteProgram(this.domeBakeProg);
    gl.deleteProgram(this.domeBakeRgbProg);
    gl.deleteProgram(this.hashBakeProg);
    gl.deleteProgram(this.deckAoBakeProg);
    gl.deleteProgram(this.deckTeakBakeProg);
    gl.deleteProgram(this.walnutLutBakeProg);
    gl.deleteProgram(this.marbleFieldBakeProg);
  }
}
