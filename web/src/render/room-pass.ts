//! Room rendering pass over VRM3 meshes, 1024x1024 smooth lightmaps (RGBA:
//! irradiance + spillScalar), single-source procedural/LUT albedo shaders,
//! pre-baked RGB sky cubemap, frustum + 2D/Y portal culling, front-to-back
//! sorting, and a single shared per-eye std140 UBO (zero per-draw uniform calls).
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

// Shared per-eye std140 UBO (18 vec4s = 72 floats = 288 bytes), matching scripts/sync/rooms.ts.
const EYE_UBO_DECL = `layout(std140) uniform EyeUbo {
  vec4 uClip[4];
  vec4 uParams;
  vec4 uEye;
  vec4 uHorizon;
  vec4 uScreen;
  vec4 uOrientation;
  vec4 uLight;
  vec4 uFogColor;
  vec4 uTowerWall;
  vec4 uTowerRefl;
  vec4 uTowerBand;
  vec4 uAsphalt;
  vec4 uTile;
  vec4 uBeaconColor;
  vec4 uLedColor;
};`;

const CINEMA_SOLID_VERT = `#version 300 es
precision highp float;
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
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
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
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
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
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
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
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
${EYE_UBO_DECL}
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
void main() {
  vec4 st = texture(uStaticMap, vAtlasUv);
  vec3 lit = st.rgb * st.rgb * 2.0;
  float spS = st.a * st.a * 2.0 * uParams.x;
  if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * vSpillTint * spS;
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const CINEMA_RIM_FRAG = `#version 300 es
precision highp float;
${EYE_UBO_DECL}
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
in vec3 vView;
in vec3 vN;
in float vAo;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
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
        vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uOrientation.w);
        if (max(abs(guv.x), abs(guv.y)) < 1.0) refl = textureLod(uFilm, 0.5 + guv * vec2(0.5, -0.5), 0.0).rgb * uParams.w;
      }
      lit = mix(lit, refl, 0.074 + 0.28 * pow(1.0 - abs(Vg.z), 3.0));
    }
  }
#endif`;

const PENTHOUSE_SOLID_FRAG = `#version 300 es
precision highp float;
${EYE_UBO_DECL}
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vSpillTint;
in vec3 vAt;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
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
${EYE_UBO_DECL}
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vAt;
in vec3 vN;
in float vAo;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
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
${EYE_UBO_DECL}
in vec2 vAtlasUv;
in vec2 vFilmUv;
in vec3 vAt;
in vec3 vN;
in float vAo;
flat in int vMat;
layout(location=0) out vec4 color;
uniform sampler2D uStaticMap;
uniform sampler2D uFilm;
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
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
layout(location=4) in vec4 meta;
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
${EYE_UBO_DECL}
flat in int vMat;
layout(location=0) out vec4 color;
void main() {
  vec3 base = vMat == 5 ? vec3(1.0, 0.8, 0.51) : vec3(0.96, 0.51, 0.19);
  color = vec4(clamp(base * uEye.w, 0.0, 1.0), 1.0);
}`;

const FLAT_COLOR_FRAG = `#version 300 es
precision highp float;
${EYE_UBO_DECL}
in vec3 vAt;
flat in int vMat;
#ifdef GLASS_DOOR
uniform sampler2D uFilm;
#endif
layout(location=0) out vec4 color;
void main() {
  vec3 lit = vMat == 16 ? uBeaconColor.rgb : uLedColor.rgb;
  ${GLASS_DOOR_SNIPPET}
  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);
}`;

const DOME_VERT = `#version 300 es
precision highp float;
${EYE_UBO_DECL}
layout(location=0) in vec3 position;
out vec3 at;
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  at = position;
}`;

const STATIC_SAMPLERS: ReadonlyArray<[string, number]> = [
  ["film", 0],
  ["uFilm", 0],
  ["uStaticMap", 1],
  ["uSkyRgbCube", 2],
  ["uHashMain", 3],
  ["uDeckAo", 4],
  ["uDeckTeak", 5],
  ["uWalnutLut", 6],
  ["uMarbleField", 7],
];

function createRoomProgram(
  gl: WebGL2RenderingContext,
  vs: string,
  fs: string,
  name: string,
): WebGLProgram {
  const prog = linkProgram(gl, vs, fs, name);
  const blockIdx = gl.getUniformBlockIndex(prog, "EyeUbo");
  if (blockIdx !== gl.INVALID_INDEX) {
    gl.uniformBlockBinding(prog, blockIdx, 0);
  }
  gl.useProgram(prog);
  for (let i = 0; i < STATIC_SAMPLERS.length; i++) {
    const [uname, unit] = STATIC_SAMPLERS[i]!;
    const loc = gl.getUniformLocation(prog, uname);
    if (loc) gl.uniform1i(loc, unit);
  }
  gl.useProgram(null);
  return prog;
}

function withGlassDefine(src: string): string {
  return src.replace("#version 300 es\n", "#version 300 es\n#define GLASS_DOOR\n");
}

function smoothstep(e0: number, e1: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - e0) / (e1 - e0)));
  return t * t * (3 - 2 * t);
}

function writeTimed3(
  t: number,
  d0: number, d1: number, d2: number,
  u0: number, u1: number, u2: number,
  n0: number, n1: number, n2: number,
  out: Float32Array,
  off: number,
): void {
  const a = Math.min(1, Math.max(0, t));
  const b = Math.max(0, Math.min(1, t - 1));
  const m0 = d0 + (u0 - d0) * a;
  const m1 = d1 + (u1 - d1) * a;
  const m2 = d2 + (u2 - d2) * a;
  out[off] = m0 + (n0 - m0) * b;
  out[off + 1] = m1 + (n1 - m1) * b;
  out[off + 2] = m2 + (n2 - m2) * b;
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
  c: MeshCluster,
): boolean {
  let n0x = -(p0z - ez);
  let n0z = p0x - ex;
  if (n0x * (p1x - ex) + n0z * (p1z - ez) < 0) {
    n0x = -n0x;
    n0z = -n0z;
  }
  const mx0 = n0x >= 0 ? c.maxX : c.minX;
  const mz0 = n0z >= 0 ? c.maxZ : c.minZ;
  if (n0x * (mx0 - ex) + n0z * (mz0 - ez) < 0) return false;

  let n1x = -(p1z - ez);
  let n1z = p1x - ex;
  if (n1x * (p0x - ex) + n1z * (p0z - ez) < 0) {
    n1x = -n1x;
    n1z = -n1z;
  }
  const mx1 = n1x >= 0 ? c.maxX : c.minX;
  const mz1 = n1z >= 0 ? c.maxZ : c.minZ;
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
  private readonly eyeUbo: WebGLBuffer;
  // 18 vec4s = 72 floats = 288 bytes (uploaded once per eye via gl.bufferSubData).
  private readonly uboData = new Float32Array(72);

  // Direct lookup tables indexed by (kind * 2 + glassDoor) -> WebGLProgram!
  private readonly cinemaProgs: WebGLProgram[] = [];
  private readonly penthouseProgs: WebGLProgram[] = [];
  private readonly allProgs: WebGLProgram[] = [];

  private readonly seen = new Float32Array(12);
  private readonly planes = new Float32Array(24);
  private readonly fgQueue: DrawItem[] = [];
  private readonly encQueue: DrawItem[] = [];
  private readonly farQueue: DrawItem[] = [];
  private readonly skyQueue: DrawItem[] = [];
  private readonly itemPool: DrawItem[] = [];

  private curMesh: RoomGpuMesh | null = null;
  private curPenthouse = false;
  private curBoundProg: WebGLProgram | null = null;

  private lastSeenTime = -999;
  private moveStreak = 0;

  constructor(gl: WebGL2RenderingContext, reversedZ: boolean) {
    this.gl = gl;
    this.reversedZ = reversedZ;

    this.eyeUbo = gl.createBuffer()!;
    gl.bindBuffer(gl.UNIFORM_BUFFER, this.eyeUbo);
    gl.bufferData(gl.UNIFORM_BUFFER, this.uboData.byteLength, gl.DYNAMIC_DRAW);
    gl.bindBuffer(gl.UNIFORM_BUFFER, null);

    const makeSingle = (vs: string, fs: string, name: string): WebGLProgram => {
      const p = createRoomProgram(gl, vs, fs, name);
      this.allProgs.push(p);
      return p;
    };
    const makePair = (
      vs: string,
      fs: string,
      fsGlass: string,
      name: string,
    ): [WebGLProgram, WebGLProgram] => [
      makeSingle(vs, fs, name),
      makeSingle(vs, fsGlass, `${name}-glass`),
    ];

    const setSingle = (table: WebGLProgram[], kind: number, p: WebGLProgram) => {
      table[kind * 2] = p;
      table[kind * 2 + 1] = p;
    };
    const setPair = (
      table: WebGLProgram[],
      kind: number,
      pair: [WebGLProgram, WebGLProgram],
    ) => {
      table[kind * 2] = pair[0];
      table[kind * 2 + 1] = pair[1];
    };

    // Cinema programs
    setSingle(this.cinemaProgs, KIND_BAKED_SOLID, makeSingle(CINEMA_SOLID_VERT, CINEMA_SOLID_FRAG, "cinema-solid"));
    setSingle(this.cinemaProgs, KIND_BAKED_RIM, makeSingle(CINEMA_RIM_VERT, CINEMA_RIM_FRAG, "cinema-rim"));
    setSingle(this.cinemaProgs, KIND_CINEMA_DETAIL, makeSingle(DETAIL_WORLD_VERT, cinemaDetailFrag, "cinema-detail"));
    setSingle(this.cinemaProgs, KIND_EMISSIVE_CINEMA, makeSingle(EMISSIVE_VERT, EMISSIVE_CINEMA_FRAG, "emissive-cinema"));
    setSingle(this.cinemaProgs, KIND_CINEMA_LENS, makeSingle(vrm2WorldVert, cinemaLensFrag, "cinema-lens"));
    setSingle(this.cinemaProgs, KIND_CINEMA_CURTAIN, makeSingle(cinemaCurtainVert, cinemaCurtainFrag, "cinema-curtain"));

    // Penthouse programs (plain + glass-door variants)
    setPair(this.penthouseProgs, KIND_BAKED_SOLID, makePair(PENTHOUSE_SOLID_VERT, PENTHOUSE_SOLID_FRAG, withGlassDefine(PENTHOUSE_SOLID_FRAG), "ph-solid"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_METAL, makePair(DETAIL_WORLD_VERT, PENTHOUSE_METAL_FRAG, withGlassDefine(PENTHOUSE_METAL_FRAG), "ph-metal"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_GLOSS, makePair(DETAIL_WORLD_VERT, PENTHOUSE_GLOSS_FRAG, withGlassDefine(PENTHOUSE_GLOSS_FRAG), "ph-gloss"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_DECK_FLOOR, makePair(DETAIL_WORLD_VERT, penthouseDeckFloorFrag, penthouseDeckFloorGlassFrag, "ph-deck-floor"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_TEAK_WOOD, makePair(DETAIL_WORLD_VERT, penthouseTeakWoodFrag, penthouseTeakWoodGlassFrag, "ph-teak-wood"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_OAK_FLOOR, makePair(DETAIL_WORLD_VERT, penthouseOakFloorFrag, penthouseOakFloorGlassFrag, "ph-oak-floor"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_OAK, makePair(DETAIL_WORLD_VERT, penthouseOakFrag, penthouseOakGlassFrag, "ph-oak"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_STONE, makePair(DETAIL_WORLD_VERT, penthouseStoneFrag, penthouseStoneGlassFrag, "ph-stone"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_EXT_TEXTILE, makePair(DETAIL_WORLD_VERT, penthouseExtTextileFrag, penthouseExtTextileGlassFrag, "ph-ext-textile"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_TEXTILE, makePair(DETAIL_WORLD_VERT, penthouseTextileFrag, penthouseTextileGlassFrag, "ph-textile"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_WOOL, makePair(DETAIL_WORLD_VERT, penthouseWoolFrag, penthouseWoolGlassFrag, "ph-wool"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_PAD, makePair(DETAIL_WORLD_VERT, penthousePadFrag, penthousePadGlassFrag, "ph-pad"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_BEDDING, makePair(DETAIL_WORLD_VERT, penthouseBeddingFrag, penthouseBeddingGlassFrag, "ph-bedding"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_PRINT, makePair(DETAIL_WORLD_VERT, penthousePrintFrag, penthousePrintGlassFrag, "ph-print"));

    const flatPair = makePair(EMISSIVE_VERT, FLAT_COLOR_FRAG, withGlassDefine(FLAT_COLOR_FRAG), "flat-color");
    setPair(this.penthouseProgs, KIND_PENTHOUSE_BEACON, flatPair);
    setPair(this.penthouseProgs, KIND_PENTHOUSE_LED, flatPair);

    setPair(this.penthouseProgs, KIND_PENTHOUSE_BEZEL, makePair(vrm2WorldVert, bezelFrag, bezelGlassFrag, "bezel"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_TOWER, makePair(towerVert, towerFrag, towerGlassFrag, "tower"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_STREETS, makePair(vrm2WorldVert, streetsFrag, streetsGlassFrag, "streets"));
    setPair(this.penthouseProgs, KIND_PENTHOUSE_DOME, makePair(DOME_VERT, domeRuntimeFrag, domeRuntimeGlassFrag, "dome"));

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

  private drawQueue(queue: DrawItem[], depthWrite: boolean): void {
    const len = queue.length;
    if (len === 0) return;
    const gl = this.gl;
    const mesh = this.curMesh!;
    const progs = this.curPenthouse ? this.penthouseProgs : this.cinemaProgs;
    const indexType = mesh.indexType;
    gl.depthMask(depthWrite);

    for (let i = 0; i < len; i++) {
      const item = queue[i]!;
      const c = item.cluster;
      const prog = progs[(c.kind << 1) | item.glassDoor]!;
      if (this.curBoundProg !== prog) {
        this.curBoundProg = prog;
        gl.useProgram(prog);
      }
      gl.drawElements(gl.TRIANGLES, c.indexCount, indexType, c.indexByteOffset);
    }
  }

  /** Renders all visible clusters of `mesh` for one eye with 1 UBO upload & 0 uniform calls per draw. */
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
    const u = this.uboData;

    // Write clip matrix directly into UBO slots 0..15.
    clipMatrix(viewPose, fov, room.frame, this.reversedZ, u, this.seen);
    within(viewPose, room.frame, this.seen);
    const eyeX = this.seen[3]!;
    const eyeY = this.seen[7]!;
    const eyeZ = this.seen[11]!;

    extractFrustumPlanes(u, this.reversedZ, this.planes);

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
    const planes = this.planes;
    const insideSuite = inLiving || inBedroom;
    const dzInv = insideSuite ? 1.0 / (eyeZ - 4.0) : 0;

    for (let i = 0; i < clusters.length; i++) {
      const c = clusters[i]!;
      if (penthouse) {
        if (c.zone === ZONE_OUTSIDE) {
          if (!canSeeOutside) continue;
          if (insideSuite && c.maxZ <= 4.02) {
            const tFar = (eyeZ - c.minZ) * dzInv;
            const yTop = eyeY + (2.48 - eyeY) * tFar;
            const yBot = eyeY + (-1.05 - eyeY) * tFar;
            if (c.minY > yTop || c.maxY < yBot) continue;
          }
          if (
            inLiving &&
            !aabbInPortalXZ(eyeX, eyeZ, -7.15, 4.0, 2.15, 4.0, c) &&
            (!doorPortalVisible || !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c))
          ) {
            continue;
          }
          if (
            inBedroom &&
            !aabbInPortalXZ(eyeX, eyeZ, 1.85, 4.0, 7.15, 4.0, c) &&
            (!doorPortalVisible || !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c))
          ) {
            continue;
          }
        } else if (c.zone === ZONE_LIVING) {
          if (!canSeeLiving) continue;
          if (inBedroom && !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c)) continue;
          if (inDeck && !aabbInPortalXZ(eyeX, eyeZ, -7.15, 4.0, 2.15, 4.0, c)) continue;
        } else if (c.zone === ZONE_BEDROOM) {
          if (!canSeeBedroom) continue;
          if (inLiving && !aabbInPortalXZ(eyeX, eyeZ, 2.0, 5.0, 2.0, 6.5, c)) continue;
          if (inDeck && !aabbInPortalXZ(eyeX, eyeZ, 1.85, 4.0, 7.15, 4.0, c)) continue;
        }
      }
      if (
        c.kind !== KIND_PENTHOUSE_DOME &&
        !aabbInFrustum(planes, c.minX, c.minY, c.minZ, c.maxX, c.maxY, c.maxZ)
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
      } else if (c.layer === LAYER_OUTSIDE_FAR || (penthouse && insideSuite && c.zone === ZONE_OUTSIDE)) {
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
    const shade = sky.shade;
    const glow = sky.glow ? sky.glow.amount : 0;
    const blink = 1 - room.blink;
    const spillScale = penthouse ? glow * (0.03 + 1.69 * lamps) : glow;

    // Pack all eye & time-of-day uniforms into the single 288-byte UBO.
    u[16] = spillScale; u[17] = blink; u[18] = scr.center[2]; u[19] = glow;
    u[20] = eyeX; u[21] = eyeY; u[22] = eyeZ; u[23] = (0.66 + 0.42 * shade) * blink;
    u[28] = scr.center[0]; u[29] = scr.center[1]; u[30] = scr.center[2]; u[31] = scr.half[0];
    u[32] = scr.angles[0]; u[33] = scr.angles[1]; u[34] = scr.angles[2]; u[35] = scr.half[1];
    u[36] = shade; u[37] = glow; u[38] = blink; u[39] = t;

    if (penthouse) {
      writeTimed3(t, 0.86, 0.93, 1.0, 1.0, 0.56, 0.35, 0.19, 0.2, 0.37, u, 24);
      u[27] = lamps;
      const fogMul = 0.72 - 0.23 * lamps;
      u[40] = u[24]! * fogMul; u[41] = u[25]! * fogMul; u[42] = u[26]! * fogMul; u[43] = 0;
      writeTimed3(t, 0.35, 0.47, 0.57, 0.27, 0.2, 0.32, 0.032, 0.047, 0.093, u, 44);
      writeTimed3(t, 0.25, 0.32, 0.36, 0.52, 0.24, 0.17, 0.042, 0.064, 0.12, u, 48);
      writeTimed3(t, 0.39, 0.44, 0.48, 0.95, 0.46, 0.23, 0.02, 0.02, 0.02, u, 52);
      writeTimed3(t, 0.19, 0.23, 0.28, 0.16, 0.12, 0.19, 0.022, 0.03, 0.062, u, 56);
      writeTimed3(t, 0.41, 0.49, 0.54, 0.38, 0.26, 0.29, 0.052, 0.07, 0.115, u, 60);
      u[64] = 0.49 + (1.0 - 0.49) * lamps;
      u[65] = 0.52 + (0.53 - 0.52) * lamps;
      u[66] = 0.59 + (0.26 - 0.59) * lamps;
      u[67] = scr.half[1];
      const ledS = 0.69 + 0.54 * shade;
      u[68] = (0.83 + (1.0 - 0.83) * lamps) * ledS;
      u[69] = (0.82 + (0.69 - 0.82) * lamps) * ledS;
      u[70] = (0.72 + (0.34 - 0.72) * lamps) * ledS;
      u[71] = scr.half[1];
    }

    gl.bindBuffer(gl.UNIFORM_BUFFER, this.eyeUbo);
    gl.bufferSubData(gl.UNIFORM_BUFFER, 0, u);
    gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, this.eyeUbo);

    this.curMesh = mesh;
    this.curPenthouse = penthouse;
    this.curBoundProg = null;

    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.frontFace(gl.CCW);
    gl.bindVertexArray(mesh.vao);

    // Pre-bind texture units once per eye (static sampler uniforms bound at startup):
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
    // 3. Exterior deck props (when inside) & distant skyline/streets (HiZ-rejected behind room!).
    this.drawQueue(this.farQueue, true);
    // 4. SkyDome LAST (HiZ-rejected everywhere except open sky, no depth writes).
    this.drawQueue(this.skyQueue, false);

    gl.bindVertexArray(null);
    gl.disable(gl.CULL_FACE);
    gl.depthMask(true);
  }

  dispose(): void {
    const gl = this.gl;
    gl.deleteBuffer(this.eyeUbo);
    for (let i = 0; i < this.allProgs.length; i++) {
      gl.deleteProgram(this.allProgs[i]!);
    }
    this.allProgs.length = 0;
  }
}
