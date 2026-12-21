//! Room rendering pass over VRM3 meshes, 1024x1024 smooth lightmaps (RGBA:
//! irradiance + spillScalar), single-source procedural albedo shaders, pre-baked
//! RGB sky cubemap, frustum + 2D portal culling, front-to-back sorting, and zero
//! per-frame JS allocations.
import type { Matrix, Room, Sky } from "../contract.ts";
import {
  bezelFrag,
  bezelGlassFrag,
  cinemaCurtainFrag,
  cinemaCurtainVert,
  cinemaDetailFrag,
  cinemaLensFrag,
  domeRuntimeFrag,
  domeRuntimeGlassFrag,
  penthouseBeddingFrag,
  penthouseBeddingGlassFrag,
  penthouseDeckFloorFrag,
  penthouseDeckFloorGlassFrag,
  penthouseExtTextileFrag,
  penthouseExtTextileGlassFrag,
  penthouseOakFloorFrag,
  penthouseOakFloorGlassFrag,
  penthouseOakFrag,
  penthouseOakGlassFrag,
  penthousePadFrag,
  penthousePadGlassFrag,
  penthousePrintFrag,
  penthousePrintGlassFrag,
  penthouseStoneFrag,
  penthouseStoneGlassFrag,
  penthouseTeakWoodFrag,
  penthouseTeakWoodGlassFrag,
  penthouseTextileFrag,
  penthouseTextileGlassFrag,
  penthouseWoolFrag,
  penthouseWoolGlassFrag,
  streetsFrag,
  streetsGlassFrag,
  towerFrag,
  towerGlassFrag,
  towerVert,
  vrm2WorldVert,
} from "../../generated/shaders.ts";
import type { BakedRoomTextures, RoomBaker } from "./baker.ts";
import { linkProgram } from "./gl.ts";
import { type Fov, clipMatrix, within } from "./math.ts";
import {
  type MeshCluster,
  type RoomGpuMesh,
  type WorldScreen,
  KIND_BAKED_RIM,
  KIND_BAKED_SOLID,
  KIND_CINEMA_CURTAIN,
  KIND_CINEMA_DETAIL,
  KIND_CINEMA_LENS,
  KIND_EMISSIVE_CINEMA,
  KIND_PENTHOUSE_BEACON,
  KIND_PENTHOUSE_BEDDING,
  KIND_PENTHOUSE_BEZEL,
  KIND_PENTHOUSE_DECK_FLOOR,
  KIND_PENTHOUSE_DOME,
  KIND_PENTHOUSE_EXT_TEXTILE,
  KIND_PENTHOUSE_GLOSS,
  KIND_PENTHOUSE_LED,
  KIND_PENTHOUSE_METAL,
  KIND_PENTHOUSE_OAK,
  KIND_PENTHOUSE_OAK_FLOOR,
  KIND_PENTHOUSE_PAD,
  KIND_PENTHOUSE_PRINT,
  KIND_PENTHOUSE_STONE,
  KIND_PENTHOUSE_STREETS,
  KIND_PENTHOUSE_TEAK_WOOD,
  KIND_PENTHOUSE_TEXTILE,
  KIND_PENTHOUSE_TOWER,
  KIND_PENTHOUSE_WOOL,
  LAYER_ENCLOSURE,
  LAYER_FG,
  LAYER_OUTSIDE_FAR,
  LAYER_SKY,
  WORLDS,
  ZONE_BEDROOM,
  ZONE_LIVING,
  ZONE_OUTSIDE,
} from "./mesh.ts";

// --- Vertex shaders for smooth-lightmap + procedural-albedo runtime passes ---

const CINEMA_SOLID_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
const vec3 palette[] = vec3[](
  vec3(.69,.12,.19),vec3(.28,.068,.1),vec3(.23,.13,.18),
  vec3(.41,.22,.17),vec3(.94,.59,.27),vec3(1.,.8,.51),
  vec3(.68,.07,.13),vec3(.21,.18,.24),vec3(.065,.052,.071),vec3(.96,.51,.19),
  vec3(.77,.31,.13),vec3(.7,.115,.17),vec3(.9,.94,1.),vec3(.28,.125,.09)
);
out vec2 vAtlasUv;
out vec2 vFilmUv;
out vec3 vSpillTint;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAtlasUv = atlasUv;
  vFilmUv = filmUv;
  int mat = int(floor(meta.x * 255.0 + 0.5));
  vec3 N = normalize(normAux.xyz);
  vSpillTint = mat == 8 ? vec3(0.0) : (palette[mat] + vec3(0.31 + 0.34 * max(N.y, 0.0)));
}`;

const CINEMA_RIM_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
uniform vec4 uEye;
const vec3 palette[] = vec3[](
  vec3(.69,.12,.19),vec3(.28,.068,.1),vec3(.23,.13,.18),
  vec3(.41,.22,.17),vec3(.94,.59,.27),vec3(1.,.8,.51),
  vec3(.68,.07,.13),vec3(.21,.18,.24),vec3(.065,.052,.071),vec3(.96,.51,.19),
  vec3(.77,.31,.13),vec3(.7,.115,.17),vec3(.9,.94,1.),vec3(.28,.125,.09)
);
out vec2 vAtlasUv;
out vec2 vFilmUv;
out vec3 vSpillTint;
out vec3 vView;
out vec3 vN;
out float vAo;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAtlasUv = atlasUv;
  vFilmUv = filmUv;
  int mat = int(floor(meta.x * 255.0 + 0.5));
  vec3 N = normalize(normAux.xyz);
  vSpillTint = palette[mat] + vec3(0.31 + 0.34 * max(N.y, 0.0));
  vView = position - uEye.xyz;
  vN = N;
  vAo = normAux.w * 2.0;
}`;

const PENTHOUSE_SOLID_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
out vec2 vAtlasUv;
out vec2 vFilmUv;
out vec3 vSpillTint;
out vec3 vAt;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAtlasUv = atlasUv;
  vFilmUv = filmUv;
  int mat = int(floor(meta.x * 255.0 + 0.5));
  float ao = normAux.w * 2.0;
  vec3 avgBase = mat == 22 ? vec3(0.16, 0.43, 0.24) * (0.6 + ao * 0.56) : vec3(0.88, 0.845, 0.79);
  vSpillTint = avgBase + 0.43;
  vAt = position;
}`;

const DETAIL_WORLD_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
out vec2 vAtlasUv;
out vec2 vFilmUv;
out vec3 vAt;
out vec3 vN;
out float vAo;
flat out int vMat;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAtlasUv = atlasUv;
  vFilmUv = filmUv;
  vAt = position;
  vN = normAux.xyz;
  vAo = normAux.w * 2.0;
  vMat = int(floor(meta.x * 255.0 + 0.5));
}`;

const CINEMA_SOLID_FRAG = `#version 300 es
precision highp float;
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
uniform vec4 uParams;
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  vec3 lit = st.rgb * st.rgb * 2.0;
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * vSpillTint * spS;
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const CINEMA_RIM_FRAG = `#version 300 es
precision highp float;
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
in vec3 vView;
in vec3 vN;
in float vAo;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
uniform vec4 uParams;
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  float rim = 1.0 - abs(dot(normalize(vN), normalize(vView)));
  float r2 = rim * rim;
  vec3 lit = st.rgb * st.rgb * 2.0 + vec3(0.077, 0.028, 0.018) * (r2 * vAo);
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (vSpillTint + 0.64 * r2) * spS;
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const GLASS_DOOR_SNIPPET = `
#ifdef GLASS_DOOR
  if ((vAt.z - 4.0) * (uEye.z - 4.0) < 0.0) {
    vec3 Vg = normalize(vAt - uEye.xyz);
    vec3 pane = uEye.xyz + Vg * ((4.0 - uEye.z) / Vg.z);
    if (abs(pane.x) <= 7.0 && pane.y >= -1.0 && pane.y <= 2.44) {
      vec3 refl = uHorizon.rgb * 0.36;
      if (Vg.z > 0.0 && uParams.z < 4.0) {
        vec2 hit = pane.xy + Vg.xy * ((pane.z - uParams.z) / Vg.z);
        vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uExtra.w);
        if (max(abs(guv.x), abs(guv.y)) < 1.0) refl = textureLod(uFilm, 0.5 + guv * vec2(0.5, -0.5), 0.0).rgb * uParams.w;
      }
      lit = mix(lit, refl, 0.074 + 0.28 * pow(1.0 - abs(Vg.z), 3.0));
    }
  }
#endif`;

const PENTHOUSE_SOLID_FRAG = `#version 300 es
precision highp float;
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
in vec3 vAt;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
uniform vec4 uParams;
#ifdef GLASS_DOOR
uniform vec4 uEye;
uniform vec4 uHorizon;
uniform vec4 uScreen;
uniform vec4 uExtra;
#endif
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  vec3 lit = st.rgb * st.rgb * 3.0;
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * vSpillTint * spS;
  ${GLASS_DOOR_SNIPPET}
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const PENTHOUSE_METAL_FRAG = `#version 300 es
precision highp float;
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vAt;
in vec3 vN;
in float vAo;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
uniform vec4 uParams;
uniform vec4 uEye;
uniform vec4 uHorizon;
#ifdef GLASS_DOOR
uniform vec4 uScreen;
uniform vec4 uExtra;
#endif
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  vec3 N = normalize(vN);
  float rim = 1.0 - abs(dot(N, normalize(vAt - uEye.xyz)));
  vec3 base = vec3(0.18, 0.19, 0.21);
  vec3 lit = base * (st.rgb * st.rgb * 3.0) + uHorizon.rgb * ((0.08 + 0.39 * rim * rim) * vAo);
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;
  ${GLASS_DOOR_SNIPPET}
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const PENTHOUSE_GLOSS_FRAG = `#version 300 es
precision highp float;
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vAt;
in vec3 vN;
in float vAo;
flat in int vMat;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
uniform vec4 uParams;
uniform vec4 uEye;
uniform vec4 uHorizon;
#ifdef GLASS_DOOR
uniform vec4 uScreen;
uniform vec4 uExtra;
#endif
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  vec3 V = normalize(vAt - uEye.xyz);
  vec3 N = normalize(vN);
  float rim = 1.0 - abs(dot(N, V));
  vec3 base = vMat == 29 ? vec3(0.85, 0.36, 0.22) : (vec3(0.76, 0.49, 0.25) + 0.22 * rim);
  vec3 lit = base * (st.rgb * st.rgb * 3.0);
  if (vAt.z > 4.02) {
    float gleam = pow(max(0.0, dot(reflect(V, N), normalize(vec3(0.34, 0.87, -0.4)))), 18.0);
    lit += vec3(0.89, 0.61, 0.37) * ((0.37 * gleam + 0.11 * rim * rim) * vAo);
  }
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;
  ${GLASS_DOOR_SNIPPET}
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const EMISSIVE_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
out vec3 vAt;
flat out int vMat;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAt = position;
  vMat = int(floor(meta.x * 255.0 + 0.5));
}`;

const EMISSIVE_CINEMA_FRAG = `#version 300 es
precision highp float;
flat in int vMat;
uniform vec4 uParams;
layout(location=0) out vec4 color;
void main() {
  vec3 base = vMat == 5 ? vec3(1.0, 0.8, 0.51) : vec3(0.96, 0.51, 0.19);
  color = vec4(clamp(base * uParams.x, 0.0, 1.0), 1.0);
}`;

const FLAT_COLOR_FRAG = `#version 300 es
precision highp float;
in vec3 vAt;
uniform vec4 uColor;
uniform vec4 uParams;
#ifdef GLASS_DOOR
uniform vec4 uEye;
uniform vec4 uHorizon;
uniform vec4 uScreen;
uniform sampler2D uFilm;
#endif
layout(location=0) out vec4 color;
void main() {
  vec3 lit = uColor.rgb;
  #ifdef GLASS_DOOR
  if ((vAt.z - 4.0) * (uEye.z - 4.0) < 0.0) {
    vec3 Vg = normalize(vAt - uEye.xyz);
    vec3 pane = uEye.xyz + Vg * ((4.0 - uEye.z) / Vg.z);
    if (abs(pane.x) <= 7.0 && pane.y >= -1.0 && pane.y <= 2.44) {
      vec3 refl = uHorizon.rgb * 0.36;
      if (Vg.z > 0.0 && uParams.z < 4.0) {
        vec2 hit = pane.xy + Vg.xy * ((pane.z - uParams.z) / Vg.z);
        vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uColor.a);
        if (max(abs(guv.x), abs(guv.y)) < 1.0) refl = textureLod(uFilm, 0.5 + guv * vec2(0.5, -0.5), 0.0).rgb * uParams.w;
      }
      lit = mix(lit, refl, 0.074 + 0.28 * pow(1.0 - abs(Vg.z), 3.0));
    }
  }
  #endif
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const DOME_VERT = `#version 300 es
precision highp float;
layout(location=0) in vec3 position;
struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };
uniform Params p;
out vec3 at;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(p.clip[0], v), dot(p.clip[1], v), dot(p.clip[2], v), dot(p.clip[3], v));
  at = position;
}`;

interface BakedProgInfo {
  prog: WebGLProgram;
  clip: WebGLUniformLocation | null;
  staticMap: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
  hashMain: WebGLUniformLocation | null;
  deckAo: WebGLUniformLocation | null;
  deckTeak: WebGLUniformLocation | null;
  walnutLut: WebGLUniformLocation | null;
  marbleField: WebGLUniformLocation | null;
  params: WebGLUniformLocation | null;
  eye: WebGLUniformLocation | null;
  horizon: WebGLUniformLocation | null;
  screen: WebGLUniformLocation | null;
  extra: WebGLUniformLocation | null;
}

interface WorldProgInfo {
  prog: WebGLProgram;
  clip: WebGLUniformLocation | null;
  light: WebGLUniformLocation | null;
  screen: WebGLUniformLocation | null;
  eye: WebGLUniformLocation | null;
  orientation: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
  skyRgbCube: WebGLUniformLocation | null;
  skyMaskCube: WebGLUniformLocation | null;
  horizonRgb: WebGLUniformLocation | null;
  fogColor: WebGLUniformLocation | null;
  towerWall: WebGLUniformLocation | null;
  towerRefl: WebGLUniformLocation | null;
  towerBand: WebGLUniformLocation | null;
  asphalt: WebGLUniformLocation | null;
  tile: WebGLUniformLocation | null;
}

interface FlatProgInfo {
  prog: WebGLProgram;
  clip: WebGLUniformLocation | null;
  color: WebGLUniformLocation | null;
  params: WebGLUniformLocation | null;
  eye: WebGLUniformLocation | null;
  horizon: WebGLUniformLocation | null;
  screen: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
}

function getBakedUniforms(gl: WebGL2RenderingContext, prog: WebGLProgram): BakedProgInfo {
  return {
    prog,
    clip: gl.getUniformLocation(prog, "uClip[0]"),
    staticMap: gl.getUniformLocation(prog, "uStaticMap"),
    film: gl.getUniformLocation(prog, "uFilm"),
    hashMain: gl.getUniformLocation(prog, "uHashMain"),
    deckAo: gl.getUniformLocation(prog, "uDeckAo"),
    deckTeak: gl.getUniformLocation(prog, "uDeckTeak"),
    walnutLut: gl.getUniformLocation(prog, "uWalnutLut"),
    marbleField: gl.getUniformLocation(prog, "uMarbleField"),
    params: gl.getUniformLocation(prog, "uParams"),
    eye: gl.getUniformLocation(prog, "uEye"),
    horizon: gl.getUniformLocation(prog, "uHorizon"),
    screen: gl.getUniformLocation(prog, "uScreen"),
    extra: gl.getUniformLocation(prog, "uExtra"),
  };
}

function getWorldUniforms(gl: WebGL2RenderingContext, prog: WebGLProgram): WorldProgInfo {
  return {
    prog,
    clip: gl.getUniformLocation(prog, "p.clip[0]") ?? gl.getUniformLocation(prog, "uClip[0]"),
    light: gl.getUniformLocation(prog, "p.light"),
    screen: gl.getUniformLocation(prog, "p.screen"),
    eye: gl.getUniformLocation(prog, "p.eye"),
    orientation: gl.getUniformLocation(prog, "p.orientation"),
    film: gl.getUniformLocation(prog, "film"),
    skyRgbCube: gl.getUniformLocation(prog, "uSkyRgbCube"),
    skyMaskCube: gl.getUniformLocation(prog, "uSkyMaskCube"),
    horizonRgb: gl.getUniformLocation(prog, "uHorizonRgb"),
    fogColor: gl.getUniformLocation(prog, "uFogColor"),
    towerWall: gl.getUniformLocation(prog, "uTowerWall"),
    towerRefl: gl.getUniformLocation(prog, "uTowerRefl"),
    towerBand: gl.getUniformLocation(prog, "uTowerBand"),
    asphalt: gl.getUniformLocation(prog, "uAsphalt"),
    tile: gl.getUniformLocation(prog, "uTile"),
  };
}

function getFlatUniforms(gl: WebGL2RenderingContext, prog: WebGLProgram): FlatProgInfo {
  return {
    prog,
    clip: gl.getUniformLocation(prog, "uClip[0]"),
    color: gl.getUniformLocation(prog, "uColor"),
    params: gl.getUniformLocation(prog, "uParams"),
    eye: gl.getUniformLocation(prog, "uEye"),
    horizon: gl.getUniformLocation(prog, "uHorizon"),
    screen: gl.getUniformLocation(prog, "uScreen"),
    film: gl.getUniformLocation(prog, "uFilm"),
  };
}

function withGlassDefine(src: string): string {
  return src.replace("#version 300 es\n", "#version 300 es\n#define GLASS_DOOR\n");
}

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

function timed3(
  t: number,
  d0: number, d1: number, d2: number,
  u0: number, u1: number, u2: number,
  n0: number, n1: number, n2: number,
  out: Float32Array,
): void {
  const a = Math.min(1, Math.max(0, t));
  const b = Math.max(0, Math.min(1, t - 1));
  const m0 = d0 + (u0 - d0) * a;
  const m1 = d1 + (u1 - d1) * a;
  const m2 = d2 + (u2 - d2) * a;
  out[0] = m0 + (n0 - m0) * b;
  out[1] = m1 + (n1 - m1) * b;
  out[2] = m2 + (n2 - m2) * b;
}

function extractFrustumPlanes(
  clip: Float32Array,
  reversedZ: boolean,
  planes: Float32Array,
): void {
  const r00 = clip[0]!, r01 = clip[1]!, r02 = clip[2]!, r03 = clip[3]!;
  const r10 = clip[4]!, r11 = clip[5]!, r12 = clip[6]!, r13 = clip[7]!;
  const r20 = clip[8]!, r21 = clip[9]!, r22 = clip[10]!, r23 = clip[11]!;
  const r30 = clip[12]!, r31 = clip[13]!, r32 = clip[14]!, r33 = clip[15]!;

  planes[0] = r30 + r00; planes[1] = r31 + r01; planes[2] = r32 + r02; planes[3] = r33 + r03;
  planes[4] = r30 - r00; planes[5] = r31 - r01; planes[6] = r32 - r02; planes[7] = r33 - r03;
  planes[8] = r30 + r10; planes[9] = r31 + r11; planes[10] = r32 + r12; planes[11] = r33 + r13;
  planes[12] = r30 - r10; planes[13] = r31 - r11; planes[14] = r32 - r12; planes[15] = r33 - r13;
  if (reversedZ) {
    planes[16] = r30 - r20; planes[17] = r31 - r21; planes[18] = r32 - r22; planes[19] = r33 - r23;
    planes[20] = r30;       planes[21] = r31;       planes[22] = r32;       planes[23] = r33;
  } else {
    planes[16] = r30 + r20; planes[17] = r31 + r21; planes[18] = r32 + r22; planes[19] = r33 + r23;
    planes[20] = r30 - r20; planes[21] = r31 - r21; planes[22] = r32 - r22; planes[23] = r33 - r23;
  }
}

function aabbInFrustum(
  planes: Float32Array,
  minX: number, minY: number, minZ: number,
  maxX: number, maxY: number, maxZ: number,
): boolean {
  for (let i = 0; i < 24; i += 4) {
    const a = planes[i]!;
    const b = planes[i + 1]!;
    const c = planes[i + 2]!;
    const d = planes[i + 3]!;
    const px = a >= 0 ? maxX : minX;
    const py = b >= 0 ? maxY : minY;
    const pz = c >= 0 ? maxZ : minZ;
    if (a * px + b * py + c * pz + d < 0) return false;
  }
  return true;
}

function aabbInPortalXZ(
  ex: number,
  ez: number,
  p0x: number,
  p0z: number,
  p1x: number,
  p1z: number,
  minX: number,
  minZ: number,
  maxX: number,
  maxZ: number,
): boolean {
  let n0x = -(p0z - ez);
  let n0z = p0x - ex;
  if (n0x * (p1x - ex) + n0z * (p1z - ez) < 0) {
    n0x = -n0x;
    n0z = -n0z;
  }
  const mx0 = n0x >= 0 ? maxX : minX;
  const mz0 = n0z >= 0 ? maxZ : minZ;
  if (n0x * (mx0 - ex) + n0z * (mz0 - ez) < 0) return false;

  let n1x = -(p1z - ez);
  let n1z = p1x - ex;
  if (n1x * (p0x - ex) + n1z * (p0z - ez) < 0) {
    n1x = -n1x;
    n1z = -n1z;
  }
  const mx1 = n1x >= 0 ? maxX : minX;
  const mz1 = n1z >= 0 ? maxZ : minZ;
  return n1x * (mx1 - ex) + n1z * (mz1 - ez) >= 0;
}

interface DrawItem {
  cluster: MeshCluster;
  band: number;
  glassDoor: number;
}

export class RoomRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly reversedZ: boolean;

  private readonly cinemaSolid: BakedProgInfo;
  private readonly cinemaRim: BakedProgInfo;
  private readonly cinemaDetail: BakedProgInfo;
  private readonly penthouseSolid: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseMetal: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseGloss: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseDeckFloor: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseTeakWood: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseOakFloor: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseOak: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseStone: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseExtTextile: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseTextile: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseWool: [BakedProgInfo, BakedProgInfo];
  private readonly penthousePad: [BakedProgInfo, BakedProgInfo];
  private readonly penthouseBedding: [BakedProgInfo, BakedProgInfo];
  private readonly penthousePrint: [BakedProgInfo, BakedProgInfo];

  private readonly emissiveCinema: FlatProgInfo;
  private readonly flatColor: [FlatProgInfo, FlatProgInfo];
  private readonly cinemaLens: WorldProgInfo;
  private readonly cinemaCurtain: WorldProgInfo;
  private readonly tower: [WorldProgInfo, WorldProgInfo];
  private readonly streets: [WorldProgInfo, WorldProgInfo];
  private readonly bezel: [WorldProgInfo, WorldProgInfo];
  private readonly dome: [WorldProgInfo, WorldProgInfo];

  // Pre-allocated scratch buffers (zero per-frame HeapNumber or object allocations).
  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);
  private readonly planes = new Float32Array(24);
  private readonly horizonRgb = new Float32Array(3);
  private readonly fogRgb = new Float32Array(3);
  private readonly towerWallRgb = new Float32Array(3);
  private readonly towerReflRgb = new Float32Array(3);
  private readonly towerBandRgb = new Float32Array(3);
  private readonly asphaltRgb = new Float32Array(3);
  private readonly tileRgb = new Float32Array(3);
  // [0]=eyeX, [1]=eyeY, [2]=eyeZ, [3]=time, [4]=shade, [5]=lamps, [6]=glow, [7]=blink, [8]=spillScale
  private readonly eyeScalars = new Float32Array(12);
  private readonly fgQueue: DrawItem[] = [];
  private readonly encQueue: DrawItem[] = [];
  private readonly farQueue: DrawItem[] = [];
  private readonly skyQueue: DrawItem[] = [];
  private readonly itemPool: DrawItem[] = [];

  private curMesh: RoomGpuMesh | null = null;
  private curPenthouse = false;
  private curScr: WorldScreen | null = null;
  private curBoundProg: WebGLProgram | null = null;

  private lastSeenTime = -999;
  private moveStreak = 0;

  constructor(gl: WebGL2RenderingContext, reversedZ: boolean) {
    this.gl = gl;
    this.reversedZ = reversedZ;

    this.cinemaSolid = getBakedUniforms(
      gl,
      linkProgram(gl, CINEMA_SOLID_VERT, CINEMA_SOLID_FRAG, "cinema-solid"),
    );
    this.cinemaRim = getBakedUniforms(
      gl,
      linkProgram(gl, CINEMA_RIM_VERT, CINEMA_RIM_FRAG, "cinema-rim"),
    );
    this.cinemaDetail = getBakedUniforms(
      gl,
      linkProgram(gl, DETAIL_WORLD_VERT, cinemaDetailFrag, "cinema-detail"),
    );

    const makePair = (
      vs: string,
      fs: string,
      fsGlass: string,
      name: string,
    ): [BakedProgInfo, BakedProgInfo] => [
      getBakedUniforms(gl, linkProgram(gl, vs, fs, name)),
      getBakedUniforms(gl, linkProgram(gl, vs, fsGlass, `${name}-glass`)),
    ];

    this.penthouseSolid = makePair(
      PENTHOUSE_SOLID_VERT,
      PENTHOUSE_SOLID_FRAG,
      withGlassDefine(PENTHOUSE_SOLID_FRAG),
      "ph-solid",
    );
    this.penthouseMetal = makePair(
      DETAIL_WORLD_VERT,
      PENTHOUSE_METAL_FRAG,
      withGlassDefine(PENTHOUSE_METAL_FRAG),
      "ph-metal",
    );
    this.penthouseGloss = makePair(
      DETAIL_WORLD_VERT,
      PENTHOUSE_GLOSS_FRAG,
      withGlassDefine(PENTHOUSE_GLOSS_FRAG),
      "ph-gloss",
    );
    this.penthouseDeckFloor = makePair(
      DETAIL_WORLD_VERT,
      penthouseDeckFloorFrag,
      penthouseDeckFloorGlassFrag,
      "ph-deck-floor",
    );
    this.penthouseTeakWood = makePair(
      DETAIL_WORLD_VERT,
      penthouseTeakWoodFrag,
      penthouseTeakWoodGlassFrag,
      "ph-teak-wood",
    );
    this.penthouseOakFloor = makePair(
      DETAIL_WORLD_VERT,
      penthouseOakFloorFrag,
      penthouseOakFloorGlassFrag,
      "ph-oak-floor",
    );
    this.penthouseOak = makePair(
      DETAIL_WORLD_VERT,
      penthouseOakFrag,
      penthouseOakGlassFrag,
      "ph-oak",
    );
    this.penthouseStone = makePair(
      DETAIL_WORLD_VERT,
      penthouseStoneFrag,
      penthouseStoneGlassFrag,
      "ph-stone",
    );
    this.penthouseExtTextile = makePair(
      DETAIL_WORLD_VERT,
      penthouseExtTextileFrag,
      penthouseExtTextileGlassFrag,
      "ph-ext-textile",
    );
    this.penthouseTextile = makePair(
      DETAIL_WORLD_VERT,
      penthouseTextileFrag,
      penthouseTextileGlassFrag,
      "ph-textile",
    );
    this.penthouseWool = makePair(
      DETAIL_WORLD_VERT,
      penthouseWoolFrag,
      penthouseWoolGlassFrag,
      "ph-wool",
    );
    this.penthousePad = makePair(
      DETAIL_WORLD_VERT,
      penthousePadFrag,
      penthousePadGlassFrag,
      "ph-pad",
    );
    this.penthouseBedding = makePair(
      DETAIL_WORLD_VERT,
      penthouseBeddingFrag,
      penthouseBeddingGlassFrag,
      "ph-bedding",
    );
    this.penthousePrint = makePair(
      DETAIL_WORLD_VERT,
      penthousePrintFrag,
      penthousePrintGlassFrag,
      "ph-print",
    );

    this.emissiveCinema = getFlatUniforms(
      gl,
      linkProgram(gl, EMISSIVE_VERT, EMISSIVE_CINEMA_FRAG, "emissive-cinema"),
    );
    this.flatColor = [
      getFlatUniforms(gl, linkProgram(gl, EMISSIVE_VERT, FLAT_COLOR_FRAG, "flat-color")),
      getFlatUniforms(
        gl,
        linkProgram(gl, EMISSIVE_VERT, withGlassDefine(FLAT_COLOR_FRAG), "flat-color-glass"),
      ),
    ];

    this.cinemaLens = getWorldUniforms(
      gl,
      linkProgram(gl, vrm2WorldVert, cinemaLensFrag, "cinema-lens"),
    );
    this.cinemaCurtain = getWorldUniforms(
      gl,
      linkProgram(gl, cinemaCurtainVert, cinemaCurtainFrag, "cinema-curtain"),
    );
    this.tower = [
      getWorldUniforms(gl, linkProgram(gl, towerVert, towerFrag, "tower")),
      getWorldUniforms(gl, linkProgram(gl, towerVert, towerGlassFrag, "tower-glass")),
    ];
    this.streets = [
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, streetsFrag, "streets")),
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, streetsGlassFrag, "streets-glass")),
    ];
    this.bezel = [
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, bezelFrag, "bezel")),
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, bezelGlassFrag, "bezel-glass")),
    ];
    this.dome = [
      getWorldUniforms(gl, linkProgram(gl, DOME_VERT, domeRuntimeFrag, "dome")),
      getWorldUniforms(gl, linkProgram(gl, DOME_VERT, domeRuntimeGlassFrag, "dome-glass")),
    ];

    for (let i = 0; i < 160; i++) {
      this.itemPool.push({ cluster: null as unknown as MeshCluster, band: 0, glassDoor: 0 });
    }
  }

  /**
   * Updates the 1024x1024 smooth lightmap and pre-baked RGB sky cubemap once
   * per stereo frame when `time` or `shade` changes.
   */
  prepareFrame(
    baker: RoomBaker,
    baked: BakedRoomTextures,
    room: Room,
    shade: number,
    forceHighRes = false,
  ): void {
    if (!baked.penthouse) {
      baker.updateStaticMap(baked, 0, shade, true);
      return;
    }
    const t = Math.max(0, Math.min(2, room.time));
    const dt = Math.abs(t - this.lastSeenTime);
    this.lastSeenTime = t;
    if (forceHighRes) {
      this.moveStreak = 0;
    } else if (dt > 1e-4 && dt < 0.25) {
      this.moveStreak++;
    } else {
      this.moveStreak = 0;
    }
    // Continuous small time-of-day steps (easing): skip mipmap rebuild on the smooth
    // lightmap and bake fast 256px sky. Discrete jumps and steady frames render crisp 1024px.
    const easing = !forceHighRes && this.moveStreak >= 2;
    baker.updateStaticMap(baked, t, shade, !easing);
    baker.updateSkyRgb(t, !easing);
  }

  private sortFrontToBack(list: DrawItem[]): void {
    for (let i = 1; i < list.length; i++) {
      const cur = list[i]!;
      const curBand = cur.band;
      const curKey = (cur.cluster.kind << 1) | cur.glassDoor;
      let j = i - 1;
      while (j >= 0) {
        const prev = list[j]!;
        if (prev.band < curBand) break;
        if (prev.band === curBand && ((prev.cluster.kind << 1) | prev.glassDoor) <= curKey) break;
        list[j + 1] = prev;
        j--;
      }
      list[j + 1] = cur;
    }
  }

  private lookupBakedProg(kind: number, gIdx: number): BakedProgInfo {
    switch (kind) {
      case KIND_BAKED_SOLID:
        return this.curPenthouse ? this.penthouseSolid[gIdx]! : this.cinemaSolid;
      case KIND_BAKED_RIM:
        return this.cinemaRim;
      case KIND_CINEMA_DETAIL:
        return this.cinemaDetail;
      case KIND_PENTHOUSE_METAL:
        return this.penthouseMetal[gIdx]!;
      case KIND_PENTHOUSE_GLOSS:
        return this.penthouseGloss[gIdx]!;
      case KIND_PENTHOUSE_DECK_FLOOR:
        return this.penthouseDeckFloor[gIdx]!;
      case KIND_PENTHOUSE_TEAK_WOOD:
        return this.penthouseTeakWood[gIdx]!;
      case KIND_PENTHOUSE_OAK_FLOOR:
        return this.penthouseOakFloor[gIdx]!;
      case KIND_PENTHOUSE_OAK:
        return this.penthouseOak[gIdx]!;
      case KIND_PENTHOUSE_STONE:
        return this.penthouseStone[gIdx]!;
      case KIND_PENTHOUSE_EXT_TEXTILE:
        return this.penthouseExtTextile[gIdx]!;
      case KIND_PENTHOUSE_TEXTILE:
        return this.penthouseTextile[gIdx]!;
      case KIND_PENTHOUSE_WOOL:
        return this.penthouseWool[gIdx]!;
      case KIND_PENTHOUSE_PAD:
        return this.penthousePad[gIdx]!;
      case KIND_PENTHOUSE_BEDDING:
        return this.penthouseBedding[gIdx]!;
      default:
        return this.penthousePrint[gIdx]!;
    }
  }

  private drawQueue(queue: DrawItem[], depthWrite: boolean): void {
    const len = queue.length;
    if (len === 0) return;
    const gl = this.gl;
    const mesh = this.curMesh!;
    const scr = this.curScr!;
    const sc = this.eyeScalars;
    const eyeX = sc[0]!, eyeY = sc[1]!, eyeZ = sc[2]!;
    const t = sc[3]!, shade = sc[4]!, lamps = sc[5]!, glow = sc[6]!, blink = sc[7]!, spillScale = sc[8]!;
    gl.depthMask(depthWrite);

    for (let i = 0; i < len; i++) {
      const item = queue[i]!;
      const c = item.cluster;
      const gIdx = item.glassDoor;

      if (c.kind <= KIND_PENTHOUSE_PRINT) {
        const bp = this.lookupBakedProg(c.kind, gIdx);
        if (this.curBoundProg !== bp.prog) {
          this.curBoundProg = bp.prog;
          gl.useProgram(bp.prog);
          gl.uniform4fv(bp.clip, this.clip);
          gl.uniform1i(bp.film, 0);
          gl.uniform1i(bp.staticMap, 1);
          if (bp.hashMain) gl.uniform1i(bp.hashMain, 3);
          if (bp.deckAo) gl.uniform1i(bp.deckAo, 4);
          if (bp.deckTeak) gl.uniform1i(bp.deckTeak, 5);
          if (bp.walnutLut) gl.uniform1i(bp.walnutLut, 6);
          if (bp.marbleField) gl.uniform1i(bp.marbleField, 7);
          gl.uniform4f(bp.params, spillScale, blink, scr.center[2], glow);
          if (bp.eye) gl.uniform4f(bp.eye, eyeX, eyeY, eyeZ, 0);
          if (bp.horizon) {
            gl.uniform4f(
              bp.horizon,
              this.horizonRgb[0]!,
              this.horizonRgb[1]!,
              this.horizonRgb[2]!,
              lamps,
            );
          }
          if (bp.screen) {
            gl.uniform4f(bp.screen, scr.center[0], scr.center[1], scr.center[2], scr.half[0]);
          }
          if (bp.extra) {
            gl.uniform4f(bp.extra, 0, 0, 0, scr.half[1]);
          }
        }
        gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
        continue;
      }

      if (c.kind === KIND_EMISSIVE_CINEMA) {
        const fp = this.emissiveCinema;
        if (this.curBoundProg !== fp.prog) {
          this.curBoundProg = fp.prog;
          gl.useProgram(fp.prog);
          gl.uniform4fv(fp.clip, this.clip);
          gl.uniform4f(fp.params, (0.66 + 0.42 * shade) * blink, 0, 0, 0);
        }
        gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
        continue;
      }

      if (c.kind === KIND_PENTHOUSE_BEACON || c.kind === KIND_PENTHOUSE_LED) {
        const fp = this.flatColor[gIdx]!;
        if (this.curBoundProg !== fp.prog) {
          this.curBoundProg = fp.prog;
          gl.useProgram(fp.prog);
          gl.uniform4fv(fp.clip, this.clip);
          gl.uniform4f(fp.params, spillScale, blink, scr.center[2], glow);
          if (fp.eye) gl.uniform4f(fp.eye, eyeX, eyeY, eyeZ, 0);
          if (fp.horizon) {
            gl.uniform4f(
              fp.horizon,
              this.horizonRgb[0]!,
              this.horizonRgb[1]!,
              this.horizonRgb[2]!,
              lamps,
            );
          }
          if (fp.screen) {
            gl.uniform4f(fp.screen, scr.center[0], scr.center[1], scr.center[2], scr.half[0]);
          }
          if (fp.film) gl.uniform1i(fp.film, 0);
        }
        if (c.kind === KIND_PENTHOUSE_BEACON) {
          gl.uniform4f(
            fp.color,
            0.49 + (1.0 - 0.49) * lamps,
            0.52 + (0.53 - 0.52) * lamps,
            0.59 + (0.26 - 0.59) * lamps,
            scr.half[1],
          );
        } else {
          const s = 0.69 + 0.54 * shade;
          gl.uniform4f(
            fp.color,
            (0.83 + (1.0 - 0.83) * lamps) * s,
            (0.82 + (0.69 - 0.82) * lamps) * s,
            (0.72 + (0.34 - 0.72) * lamps) * s,
            scr.half[1],
          );
        }
        gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
        continue;
      }

      let wp: WorldProgInfo;
      if (c.kind === KIND_CINEMA_LENS) wp = this.cinemaLens;
      else if (c.kind === KIND_CINEMA_CURTAIN) wp = this.cinemaCurtain;
      else if (c.kind === KIND_PENTHOUSE_TOWER) wp = this.tower[gIdx]!;
      else if (c.kind === KIND_PENTHOUSE_STREETS) wp = this.streets[gIdx]!;
      else if (c.kind === KIND_PENTHOUSE_BEZEL) wp = this.bezel[gIdx]!;
      else wp = this.dome[gIdx]!;

      if (this.curBoundProg !== wp.prog) {
        this.curBoundProg = wp.prog;
        gl.useProgram(wp.prog);
        gl.uniform4fv(wp.clip, this.clip);
        if (wp.film) gl.uniform1i(wp.film, 0);
        if (wp.skyRgbCube) gl.uniform1i(wp.skyRgbCube, 2);
        if (wp.light) gl.uniform4f(wp.light, shade, glow, blink, t);
        if (wp.screen) gl.uniform4f(wp.screen, scr.center[0], scr.center[1], scr.center[2], scr.half[0]);
        if (wp.eye) gl.uniform4f(wp.eye, eyeX, eyeY, eyeZ, 0);
        if (wp.orientation) {
          gl.uniform4f(wp.orientation, scr.angles[0], scr.angles[1], scr.angles[2], scr.half[1]);
        }
        if (wp.horizonRgb) {
          gl.uniform3f(wp.horizonRgb, this.horizonRgb[0]!, this.horizonRgb[1]!, this.horizonRgb[2]!);
        }
        if (wp.fogColor) {
          gl.uniform3f(wp.fogColor, this.fogRgb[0]!, this.fogRgb[1]!, this.fogRgb[2]!);
        }
        if (wp.towerWall) {
          gl.uniform3f(wp.towerWall, this.towerWallRgb[0]!, this.towerWallRgb[1]!, this.towerWallRgb[2]!);
        }
        if (wp.towerRefl) {
          gl.uniform3f(wp.towerRefl, this.towerReflRgb[0]!, this.towerReflRgb[1]!, this.towerReflRgb[2]!);
        }
        if (wp.towerBand) {
          gl.uniform3f(wp.towerBand, this.towerBandRgb[0]!, this.towerBandRgb[1]!, this.towerBandRgb[2]!);
        }
        if (wp.asphalt) {
          gl.uniform3f(wp.asphalt, this.asphaltRgb[0]!, this.asphaltRgb[1]!, this.asphaltRgb[2]!);
        }
        if (wp.tile) {
          gl.uniform3f(wp.tile, this.tileRgb[0]!, this.tileRgb[1]!, this.tileRgb[2]!);
        }
      }
      gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
    }
  }

  /** Renders all visible clusters of `mesh` for one eye (0 B/frame alloc). */
  draw(
    mesh: RoomGpuMesh,
    baked: BakedRoomTextures,
    baker: RoomBaker,
    sky: Sky,
    room: Room,
    viewPose: Matrix,
    fov: Fov,
    filmTex: WebGLTexture,
  ): void {
    const gl = this.gl;
    const worldInfo = WORLDS[room.world];
    const penthouse = worldInfo.inPenthouse;
    const scr = worldInfo.screen;

    clipMatrix(viewPose, fov, room.frame, this.reversedZ, this.clip, this.seen);
    within(viewPose, room.frame, this.seen);
    const eyeX = this.seen[3]!;
    const eyeY = this.seen[7]!;
    const eyeZ = this.seen[11]!;

    extractFrustumPlanes(this.clip, this.reversedZ, this.planes);

    let canSeeOutside = true;
    let canSeeLiving = true;
    let canSeeBedroom = true;
    let glassPortalVisible = false;
    let doorPortalVisible = false;
    let inDeck = false;
    let inLiving = false;
    let inBedroom = false;
    if (penthouse) {
      inDeck = eyeZ < 3.92;
      inLiving = eyeZ > 4.08 && eyeX < 1.88;
      inBedroom = eyeZ > 4.08 && eyeX > 2.12;
      doorPortalVisible = aabbInFrustum(this.planes, 1.85, -1.05, 5.0, 2.15, 1.75, 6.5);
      if (inLiving) {
        const ownGlass = aabbInFrustum(this.planes, -7.1, -1.1, 3.9, 2.15, 2.5, 4.1);
        glassPortalVisible = ownGlass || doorPortalVisible;
        canSeeOutside = glassPortalVisible;
        canSeeBedroom = doorPortalVisible;
      } else if (inBedroom) {
        const ownGlass = aabbInFrustum(this.planes, 1.85, -1.1, 3.9, 7.1, 2.5, 4.1);
        glassPortalVisible = ownGlass || doorPortalVisible;
        canSeeOutside = glassPortalVisible;
        canSeeLiving = doorPortalVisible;
      } else {
        glassPortalVisible = aabbInFrustum(this.planes, -7.1, -1.1, 3.9, 7.1, 2.5, 4.1);
        if (inDeck) {
          canSeeLiving = aabbInFrustum(this.planes, -7.1, -1.1, 3.9, 2.15, 2.5, 4.1);
          canSeeBedroom = aabbInFrustum(this.planes, 1.85, -1.1, 3.9, 7.1, 2.5, 4.1);
        }
      }
    }

    this.fgQueue.length = 0;
    this.encQueue.length = 0;
    this.farQueue.length = 0;
    this.skyQueue.length = 0;
    let poolIdx = 0;

    const clusters = mesh.clusters;
    for (let i = 0; i < clusters.length; i++) {
      const c = clusters[i]!;
      if (penthouse) {
        if (c.zone === ZONE_OUTSIDE) {
          if (!canSeeOutside) continue;
          // Exact Y-portal cull through glass wall (z = 4.0, y in [-1.05, 2.48]) when inside.
          if ((inLiving || inBedroom) && c.maxZ <= 4.02) {
            const dzInv = 1.0 / (eyeZ - 4.0);
            const tFar = (eyeZ - c.minZ) * dzInv;
            const yTop = eyeY + (2.48 - eyeY) * tFar;
            const yBot = eyeY + (-1.05 - eyeY) * tFar;
            if (c.minY > yTop || c.maxY < yBot) continue;
          }
          if (
            inLiving &&
            !aabbInPortalXZ(eyeX, eyeZ, -7.15, 4.0, 2.15, 4.0, c.minX, c.minZ, c.maxX, c.maxZ) &&
            (!doorPortalVisible ||
              !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c.minX, c.minZ, c.maxX, c.maxZ))
          ) {
            continue;
          }
          if (
            inBedroom &&
            !aabbInPortalXZ(eyeX, eyeZ, 1.85, 4.0, 7.15, 4.0, c.minX, c.minZ, c.maxX, c.maxZ) &&
            (!doorPortalVisible ||
              !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c.minX, c.minZ, c.maxX, c.maxZ))
          ) {
            continue;
          }
        } else if (c.zone === ZONE_LIVING) {
          if (!canSeeLiving) continue;
          if (
            inBedroom &&
            !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c.minX, c.minZ, c.maxX, c.maxZ)
          ) {
            continue;
          }
          if (
            inDeck &&
            !aabbInPortalXZ(eyeX, eyeZ, -7.15, 4.0, 2.15, 4.0, c.minX, c.minZ, c.maxX, c.maxZ)
          ) {
            continue;
          }
        } else if (c.zone === ZONE_BEDROOM) {
          if (!canSeeBedroom) continue;
          if (
            inLiving &&
            !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c.minX, c.minZ, c.maxX, c.maxZ)
          ) {
            continue;
          }
          if (
            inDeck &&
            !aabbInPortalXZ(eyeX, eyeZ, 1.85, 4.0, 7.15, 4.0, c.minX, c.minZ, c.maxX, c.maxZ)
          ) {
            continue;
          }
        }
      }
      if (
        c.kind !== KIND_PENTHOUSE_DOME &&
        !aabbInFrustum(this.planes, c.minX, c.minY, c.minZ, c.maxX, c.maxY, c.maxZ)
      ) {
        continue;
      }
      if (poolIdx >= this.itemPool.length) {
        this.itemPool.push({ cluster: c, band: 0, glassDoor: 0 });
      }
      const item = this.itemPool[poolIdx++]!;
      item.cluster = c;
      const cx = Math.max(c.minX, Math.min(eyeX, c.maxX)) - eyeX;
      const cy = Math.max(c.minY, Math.min(eyeY, c.maxY)) - eyeY;
      const cz = Math.max(c.minZ, Math.min(eyeZ, c.maxZ)) - eyeZ;
      item.band = ((cx * cx + cy * cy + cz * cz) * 2.0) | 0;
      item.glassDoor =
        penthouse &&
        glassPortalVisible &&
        ((eyeZ < 4.0 && c.maxZ > 4.0) || (eyeZ > 4.0 && c.minZ < 4.0))
          ? 1
          : 0;

      if (c.layer === LAYER_SKY) {
        if (!penthouse || canSeeOutside) this.skyQueue.push(item);
      } else if (
        c.layer === LAYER_OUTSIDE_FAR ||
        (penthouse && (inLiving || inBedroom) && c.zone === ZONE_OUTSIDE)
      ) {
        // When inside, draw ALL exterior deck props & skyline AFTER interior walls/ceiling
        // so HiZ rejects occluded deck plants, railings, roof slab and towers.
        this.farQueue.push(item);
      } else if (c.layer === LAYER_FG) {
        this.fgQueue.push(item);
      } else if (c.layer === LAYER_ENCLOSURE) {
        this.encQueue.push(item);
      }
    }

    this.sortFrontToBack(this.fgQueue);
    this.sortFrontToBack(this.encQueue);
    this.sortFrontToBack(this.farQueue);

    const t = penthouse ? Math.max(0, Math.min(2, room.time)) : 0;
    const lamps = smoothstep(0.25, 1.75, t);
    const glow = sky.glow ? sky.glow.amount : 0;
    const blink = 1 - room.blink;
    const spillScale = penthouse ? glow * (0.03 + 1.69 * lamps) : glow;

    // Precompute all time-of-day colors once per eye (matches src/penthouse.glsl timed()).
    if (penthouse) {
      timed3(t, 0.86, 0.93, 1.0, 1.0, 0.56, 0.35, 0.19, 0.2, 0.37, this.horizonRgb);
      const fogMul = 0.72 - 0.23 * lamps;
      this.fogRgb[0] = this.horizonRgb[0]! * fogMul;
      this.fogRgb[1] = this.horizonRgb[1]! * fogMul;
      this.fogRgb[2] = this.horizonRgb[2]! * fogMul;
      timed3(t, 0.35, 0.47, 0.57, 0.27, 0.2, 0.32, 0.032, 0.047, 0.093, this.towerWallRgb);
      timed3(t, 0.25, 0.32, 0.36, 0.52, 0.24, 0.17, 0.042, 0.064, 0.12, this.towerReflRgb);
      timed3(t, 0.39, 0.44, 0.48, 0.95, 0.46, 0.23, 0.02, 0.02, 0.02, this.towerBandRgb);
      timed3(t, 0.19, 0.23, 0.28, 0.16, 0.12, 0.19, 0.022, 0.03, 0.062, this.asphaltRgb);
      timed3(t, 0.41, 0.49, 0.54, 0.38, 0.26, 0.29, 0.052, 0.07, 0.115, this.tileRgb);
    }

    this.curMesh = mesh;
    this.curPenthouse = penthouse;
    this.curScr = scr;
    const sc = this.eyeScalars;
    sc[0] = eyeX;
    sc[1] = eyeY;
    sc[2] = eyeZ;
    sc[3] = t;
    sc[4] = sky.shade;
    sc[5] = lamps;
    sc[6] = glow;
    sc[7] = blink;
    sc[8] = spillScale;
    this.curBoundProg = null;

    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.frontFace(gl.CCW);
    gl.bindVertexArray(mesh.vao);

    // Pre-bind texture units once per eye:
    // 0=film, 1=staticMap, 2=skyRgbCube, 3=hashMain, 4=deckAo, 5=deckTeak, 6=walnutLut, 7=marbleField.
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, filmTex);
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, baked.staticMap.texture);
    if (penthouse) {
      if (baker.activeSkyCube) {
        gl.activeTexture(gl.TEXTURE2);
        gl.bindTexture(gl.TEXTURE_CUBE_MAP, baker.activeSkyCube);
      }
      if (baker.hashMainTex) {
        gl.activeTexture(gl.TEXTURE3);
        gl.bindTexture(gl.TEXTURE_2D, baker.hashMainTex.texture);
      }
      if (baker.deckAoTex) {
        gl.activeTexture(gl.TEXTURE4);
        gl.bindTexture(gl.TEXTURE_2D, baker.deckAoTex.texture);
      }
      if (baker.deckTeakTex) {
        gl.activeTexture(gl.TEXTURE5);
        gl.bindTexture(gl.TEXTURE_2D, baker.deckTeakTex.texture);
      }
      if (baker.walnutLutTex) {
        gl.activeTexture(gl.TEXTURE6);
        gl.bindTexture(gl.TEXTURE_2D, baker.walnutLutTex.texture);
      }
      if (baker.marbleFieldTex) {
        gl.activeTexture(gl.TEXTURE7);
        gl.bindTexture(gl.TEXTURE_2D, baker.marbleFieldTex.texture);
      }
    }

    // 1. Foreground props (furniture, rugs, screen, divider) write depth first.
    this.drawQueue(this.fgQueue, true);
    // 2. Building floors/walls/ceiling (HiZ-rejected behind furniture; writes depth in penthouse for skyline).
    this.drawQueue(this.encQueue, penthouse);
    // 3. Distant skyline & streets (HiZ-rejected behind ALL floors/walls/furniture!).
    this.drawQueue(this.farQueue, true);
    // 4. SkyDome LAST (HiZ-rejected everywhere except open sky, no depth writes).
    this.drawQueue(this.skyQueue, false);

    gl.bindVertexArray(null);
    gl.disable(gl.CULL_FACE);
    gl.depthMask(true);
  }

  dispose(): void {
    const gl = this.gl;
    const seen = new Set<WebGLProgram>();
    const del = (p: WebGLProgram) => {
      if (!seen.has(p)) {
        seen.add(p);
        gl.deleteProgram(p);
      }
    };
    del(this.cinemaSolid.prog);
    del(this.cinemaRim.prog);
    del(this.cinemaDetail.prog);
    for (const pair of [
      this.penthouseSolid,
      this.penthouseMetal,
      this.penthouseGloss,
      this.penthouseDeckFloor,
      this.penthouseTeakWood,
      this.penthouseOakFloor,
      this.penthouseOak,
      this.penthouseStone,
      this.penthouseExtTextile,
      this.penthouseTextile,
      this.penthouseWool,
      this.penthousePad,
      this.penthouseBedding,
      this.penthousePrint,
    ]) {
      del(pair[0].prog);
      del(pair[1].prog);
    }
    del(this.emissiveCinema.prog);
    del(this.flatColor[0].prog);
    del(this.flatColor[1].prog);
    del(this.cinemaLens.prog);
    del(this.cinemaCurtain.prog);
    del(this.tower[0].prog);
    del(this.tower[1].prog);
    del(this.streets[0].prog);
    del(this.streets[1].prog);
    del(this.bezel[0].prog);
    del(this.bezel[1].prog);
    del(this.dome[0].prog);
    del(this.dome[1].prog);
  }
}
