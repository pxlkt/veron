//! Ultra-lean room rendering pass over `VRM2` meshes and GPU-baked atlases:
//! 6-plane frustum culling, penthouse portal culling, front-to-back sorting,
//! foreground depth-write + enclosure no-depth-write, and zero allocations.
import type { Matrix, Room, Sky } from "../contract.ts";
import {
  bezelFrag,
  bezelGlassFrag,
  cinemaLensFrag,
  domeRuntimeFrag,
  domeRuntimeGlassFrag,
  streetsFrag,
  streetsGlassFrag,
  towerFrag,
  towerGlassFrag,
  vrm2WorldVert,
} from "../../generated/shaders.ts";
import type { BakedRoomTextures, RoomBaker } from "./baker.ts";
import { linkProgram } from "./gl.ts";
import { clipMatrix, within } from "./math.ts";
import {
  type MeshCluster,
  type RoomGpuMesh,
  KIND_BAKED_DECK_FLOOR,
  KIND_BAKED_RIM,
  KIND_CINEMA_LENS,
  KIND_EMISSIVE_CINEMA,
  KIND_PENTHOUSE_BEACON,
  KIND_PENTHOUSE_BEZEL,
  KIND_PENTHOUSE_DOME,
  KIND_PENTHOUSE_LED,
  KIND_PENTHOUSE_STREETS,
  KIND_PENTHOUSE_TOWER,
  LAYER_ENCLOSURE,
  LAYER_FG,
  LAYER_SKY,
  WORLDS,
  ZONE_BEDROOM,
  ZONE_LIVING,
  ZONE_OUTSIDE,
} from "./mesh.ts";
import type { Fov } from "./math.ts";

// --- Ultra-lean runtime baked shaders ---

function buildBakedVert(needWorld: boolean, needRimSpill: boolean): string {
  const defs = [
    "#version 300 es",
    "precision highp float;",
    needWorld ? "#define NEED_WORLD" : "",
    needRimSpill ? "#define NEED_RIM_SPILL" : "",
  ].join("\n");
  return `${defs}
layout(location=0) in vec3 position;
layout(location=1) in vec4 normAux;
layout(location=2) in vec2 atlasUv;
layout(location=3) in vec2 filmUv;
layout(location=4) in vec4 meta;
uniform vec4 uClip[4];
#ifdef NEED_RIM_SPILL
uniform vec4 uScreen;
uniform vec4 uScreenHalf;
#endif
out vec2 vAtlasUv;
out vec2 vFilmUv;
#ifdef NEED_WORLD
out vec3 vAt;
out vec3 vN;
out float vAo;
flat out int vMat;
#endif
#ifdef NEED_RIM_SPILL
out float vRimSpill;
#endif
void main() {
  vec4 v = vec4(position, 1.0);
  gl_Position = vec4(dot(uClip[0], v), dot(uClip[1], v), dot(uClip[2], v), dot(uClip[3], v));
  vAtlasUv = atlasUv;
  vFilmUv = filmUv;
  #ifdef NEED_WORLD
  vAt = position;
  vN = normAux.xyz;
  vAo = normAux.w * 2.0;
  vMat = int(floor(meta.x * 255.0 + 0.5));
  #endif
  #ifdef NEED_RIM_SPILL
  vec3 rel = position - uScreen.xyz;
  vec2 hs = uScreenHalf.xy;
  vec2 loc = clamp(rel.xy / hs, -1.0, 1.0);
  vec3 delta = vec3(0.83 * hs * loc, 0.0) - rel;
  float d2 = dot(delta, delta);
  float falloff = 1.0 / (1.0 + 0.075 * d2);
  float wrap = max(0.0, 0.28 + 0.72 * dot(normalize(normAux.xyz), delta * inversesqrt(0.6 + d2)));
  vRimSpill = 0.64 * falloff * (0.26 + 1.16 * wrap) * (normAux.w * 2.0);
  #endif
}`;
}

function buildBakedFrag(opts: {
  mode: "solid" | "rim" | "textile" | "metal" | "gloss" | "deckFloor";
  glassDoor: boolean;
  easing: boolean;
}): string {
  const needWorld = opts.mode !== "solid" || opts.glassDoor;
  const lines = [
    "#version 300 es",
    "precision highp float;",
    "in vec2 vAtlasUv;",
    "in vec2 vFilmUv;",
  ];
  if (needWorld) {
    lines.push("in vec3 vAt;", "in vec3 vN;", "in float vAo;", "flat in int vMat;");
  }
  if (opts.mode === "rim") {
    lines.push("in float vRimSpill;");
  }
  lines.push("layout(location=0) out vec4 color;");
  if (opts.easing) {
    lines.push(
      "uniform sampler2D uEnvA;",
      "uniform sampler2D uEnvB;",
      "uniform sampler2D uLampMap;",
      "uniform vec4 uEase; // x=frac, y=lampExt, z=lampInt",
    );
  } else {
    lines.push("uniform sampler2D uStaticMap;");
  }
  lines.push(
    "uniform sampler2D uSpillMap;",
    "uniform sampler2D uFilm;",
    // x = spillScale, y = blink, z = screenZ, w = glow
    "uniform vec4 uParams;",
  );
  if (needWorld) {
    lines.push(
      "uniform vec4 uEye;",
      "uniform vec4 uHorizon;", // rgb = horizon(), w = lamps
      "uniform vec4 uScreen;",  // xyz = screen center, w = screen halfW
      "uniform vec4 uExtra;",   // rgb = textileRimLight, w = screen halfH
    );
  }

  lines.push("void main() {");
  if (opts.easing) {
    lines.push(
      "  vec3 ea = texture(uEnvA, vAtlasUv).rgb;",
      "  vec3 eb = texture(uEnvB, vAtlasUv).rgb;",
      "  vec4 lm = texture(uLampMap, vAtlasUv);",
      "  vec3 lit = mix(ea * ea * 2.0, eb * eb * 2.0, uEase.x) + (lm.rgb * lm.rgb * 2.0) * mix(uEase.y, uEase.z, lm.a);",
    );
  } else {
    lines.push(
      "  vec3 s = texture(uStaticMap, vAtlasUv).rgb;",
      "  vec3 lit = s * s * 2.0;",
    );
  }
  lines.push(
    "  vec3 filmRgb = uParams.x > 0.0 ? textureLod(uFilm, vFilmUv, 0.0).rgb : vec3(0.0);",
    "  if (uParams.x > 0.0) {",
    "    vec3 sp = texture(uSpillMap, vAtlasUv).rgb;",
    "    lit += (sp * sp * 2.0) * filmRgb * uParams.x;",
    "  }",
  );

  if (opts.mode === "rim") {
    lines.push(
      "  vec3 N = normalize(vN);",
      "  float rim = 1.0 - abs(dot(N, normalize(vAt - uEye.xyz)));",
      "  float r2 = rim * rim;",
      "  lit += vec3(0.077, 0.028, 0.018) * (r2 * vAo) + filmRgb * (vRimSpill * r2 * uParams.x);",
    );
  } else if (opts.mode === "textile") {
    lines.push(
      "  vec3 N = normalize(vN);",
      "  float rim = 1.0 - abs(dot(N, normalize(vAt - uEye.xyz)));",
      "  lit += uExtra.rgb * (0.055 * rim * rim * vAo);",
    );
  } else if (opts.mode === "metal") {
    lines.push(
      "  vec3 N = normalize(vN);",
      "  float rim = 1.0 - abs(dot(N, normalize(vAt - uEye.xyz)));",
      "  lit += uHorizon.rgb * ((0.08 + 0.39 * rim * rim) * vAo);",
    );
  } else if (opts.mode === "gloss") {
    lines.push(
      "  vec3 V = normalize(vAt - uEye.xyz);",
      "  vec3 N = normalize(vN);",
      "  float rim = 1.0 - abs(dot(N, V));",
      "  float gleam = pow(max(0.0, dot(reflect(V, N), normalize(vec3(0.34, 0.87, -0.4)))), 18.0);",
      "  lit += vec3(0.89, 0.61, 0.37) * ((0.37 * gleam + 0.11 * rim * rim) * vAo);",
      "  if (vMat == 31) lit += uExtra.rgb * (0.22 * rim * vAo);",
    );
  } else if (opts.mode === "deckFloor") {
    lines.push(
      "  if (uParams.z < 4.0 && uParams.w > 0.0 && uHorizon.w > 0.0) {",
      "    vec3 rel = vAt - uScreen.xyz;",
      "    vec3 locEye = uEye.xyz - uScreen.xyz;",
      "    vec3 r = reflect(rel - locEye, vec3(0.0, 1.0, 0.0));",
      "    if (r.z < -0.001 && rel.z > 0.0) {",
      "      vec2 ruv = (rel.xy - r.xy * rel.z / r.z) / vec2(uScreen.w, uExtra.w);",
      "      float shine = 1.0 - smoothstep(0.65, 1.48, max(abs(ruv.x), abs(ruv.y)));",
      "      lit += textureLod(uFilm, clamp(0.5 + ruv * vec2(0.5, -0.5), 0.0, 1.0), 0.0).rgb * (shine * uHorizon.w * 0.38 * uParams.w * vAo);",
      "    }",
      "  }",
    );
  }

  if (opts.glassDoor) {
    lines.push(
      "  if ((vAt.z - 4.0) * (uEye.z - 4.0) < 0.0) {",
      "    vec3 Vg = normalize(vAt - uEye.xyz);",
      "    vec3 pane = uEye.xyz + Vg * ((4.0 - uEye.z) / Vg.z);",
      "    if (abs(pane.x) <= 7.0 && pane.y >= -1.0 && pane.y <= 2.44) {",
      "      vec3 refl = uHorizon.rgb * 0.36;",
      "      if (Vg.z > 0.0 && uParams.z < 4.0) {",
      "        vec2 hit = pane.xy + Vg.xy * ((pane.z - uParams.z) / Vg.z);",
      "        vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uExtra.w);",
      "        if (max(abs(guv.x), abs(guv.y)) < 1.0) refl = textureLod(uFilm, 0.5 + guv * vec2(0.5, -0.5), 0.0).rgb * uParams.w;",
      "      }",
      "      lit = mix(lit, refl, 0.074 + 0.28 * pow(1.0 - abs(Vg.z), 3.0));",
      "    }",
      "  }",
    );
  }

  lines.push("  color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);", "}");
  return lines.join("\n");
}

// Emissive Cinema (Lamp & Cove) and Penthouse (Beacon & Led) shaders (2 ALU ops).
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
uniform vec4 uParams; // x = (.66 + .42 * shade) * blink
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
  envA: WebGLUniformLocation | null;
  envB: WebGLUniformLocation | null;
  lampMap: WebGLUniformLocation | null;
  ease: WebGLUniformLocation | null;
  spillMap: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
  params: WebGLUniformLocation | null;
  eye: WebGLUniformLocation | null;
  horizon: WebGLUniformLocation | null;
  screen: WebGLUniformLocation | null;
  screenHalf: WebGLUniformLocation | null;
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
  skyCube: WebGLUniformLocation | null;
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
    envA: gl.getUniformLocation(prog, "uEnvA"),
    envB: gl.getUniformLocation(prog, "uEnvB"),
    lampMap: gl.getUniformLocation(prog, "uLampMap"),
    ease: gl.getUniformLocation(prog, "uEase"),
    spillMap: gl.getUniformLocation(prog, "uSpillMap"),
    film: gl.getUniformLocation(prog, "uFilm"),
    params: gl.getUniformLocation(prog, "uParams"),
    eye: gl.getUniformLocation(prog, "uEye"),
    horizon: gl.getUniformLocation(prog, "uHorizon"),
    screen: gl.getUniformLocation(prog, "uScreen"),
    screenHalf: gl.getUniformLocation(prog, "uScreenHalf"),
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
    skyCube: gl.getUniformLocation(prog, "uSkyCube"),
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

/** Extracts 6 frustum planes `[a, b, c, d]` from row-major 4x4 `clip` matrix. */
function extractFrustumPlanes(
  clip: Float32Array,
  reversedZ: boolean,
  planes: Float32Array,
): void {
  const r00 = clip[0]!, r01 = clip[1]!, r02 = clip[2]!, r03 = clip[3]!;
  const r10 = clip[4]!, r11 = clip[5]!, r12 = clip[6]!, r13 = clip[7]!;
  const r20 = clip[8]!, r21 = clip[9]!, r22 = clip[10]!, r23 = clip[11]!;
  const r30 = clip[12]!, r31 = clip[13]!, r32 = clip[14]!, r33 = clip[15]!;

  // Left: r3 + r0 >= 0
  planes[0] = r30 + r00; planes[1] = r31 + r01; planes[2] = r32 + r02; planes[3] = r33 + r03;
  // Right: r3 - r0 >= 0
  planes[4] = r30 - r00; planes[5] = r31 - r01; planes[6] = r32 - r02; planes[7] = r33 - r03;
  // Bottom: r3 + r1 >= 0
  planes[8] = r30 + r10; planes[9] = r31 + r11; planes[10] = r32 + r12; planes[11] = r33 + r13;
  // Top: r3 - r1 >= 0
  planes[12] = r30 - r10; planes[13] = r31 - r11; planes[14] = r32 - r12; planes[15] = r33 - r13;
  if (reversedZ) {
    // Near: r3 - r2 >= 0; Front: r3 >= 0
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
  // Plane 0: ray eye -> p0, inward normal toward p1.
  let n0x = -(p0z - ez);
  let n0z = p0x - ex;
  if (n0x * (p1x - ex) + n0z * (p1z - ez) < 0) {
    n0x = -n0x;
    n0z = -n0z;
  }
  const mx0 = n0x >= 0 ? maxX : minX;
  const mz0 = n0z >= 0 ? maxZ : minZ;
  if (n0x * (mx0 - ex) + n0z * (mz0 - ez) < 0) return false;

  // Plane 1: ray eye -> p1, inward normal toward p0.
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
  distSq: number;
  glassDoor: boolean;
}

export class RoomRenderer {
  private readonly gl: WebGL2RenderingContext;
  private readonly reversedZ: boolean;

  // Baked shader programs: [kind][glassDoor ? 1 : 0][easing ? 1 : 0]
  private readonly bakedProgs: BakedProgInfo[][][] = [];
  private readonly emissiveCinema: FlatProgInfo;
  private readonly flatColor: [FlatProgInfo, FlatProgInfo];
  private readonly cinemaLens: WorldProgInfo;
  private readonly tower: [WorldProgInfo, WorldProgInfo];
  private readonly streets: [WorldProgInfo, WorldProgInfo];
  private readonly bezel: [WorldProgInfo, WorldProgInfo];
  private readonly dome: [WorldProgInfo, WorldProgInfo];

  // Pre-allocated scratch buffers (zero per-frame allocations).
  private readonly clip = new Float32Array(16);
  private readonly seen = new Float32Array(12);
  private readonly planes = new Float32Array(24);
  private readonly horizonRgb = new Float32Array(3);
  private readonly rimLightRgb = new Float32Array(3);
  private readonly fgQueue: DrawItem[] = [];
  private readonly encQueue: DrawItem[] = [];
  private readonly skyQueue: DrawItem[] = [];
  private readonly itemPool: DrawItem[] = [];

  // Track last timeOfDay per room to distinguish steady-state vs active easing.
  private lastSeenTime = -999;
  private steadyCount = 0;

  constructor(gl: WebGL2RenderingContext, reversedZ: boolean) {
    this.gl = gl;
    this.reversedZ = reversedZ;

    const vertSimple = buildBakedVert(false, false);
    const vertWorld = buildBakedVert(true, false);
    const vertRim = buildBakedVert(true, true);

    const modes = ["solid", "rim", "textile", "metal", "gloss", "deckFloor"] as const;
    for (let k = 0; k < modes.length; k++) {
      const mode = modes[k]!;
      const vs = mode === "rim" ? vertRim : mode === "solid" ? vertSimple : vertWorld;
      const vsGlass = mode === "rim" ? vertRim : vertWorld;
      const byGlass: BakedProgInfo[][] = [];
      for (let g = 0; g < 2; g++) {
        const glassDoor = g === 1;
        const byEase: BakedProgInfo[] = [];
        for (let e = 0; e < 2; e++) {
          const easing = e === 1;
          // Cinema-only rim never needs glassDoor or penthouse easing.
          if (mode === "rim" && (glassDoor || easing)) {
            byEase.push(g === 0 ? byEase[0]! : byGlass[0]![0]!);
            continue;
          }
          const prog = linkProgram(
            gl,
            glassDoor ? vsGlass : vs,
            buildBakedFrag({ mode, glassDoor, easing }),
            `baked-${mode}-g${g}-e${e}`,
          );
          byEase.push(getBakedUniforms(gl, prog));
        }
        byGlass.push(byEase);
      }
      this.bakedProgs.push(byGlass);
    }

    this.emissiveCinema = getFlatUniforms(
      gl,
      linkProgram(gl, EMISSIVE_VERT, EMISSIVE_CINEMA_FRAG, "emissive-cinema"),
    );
    this.flatColor = [
      getFlatUniforms(gl, linkProgram(gl, EMISSIVE_VERT, FLAT_COLOR_FRAG, "flat-color")),
      getFlatUniforms(
        gl,
        linkProgram(
          gl,
          EMISSIVE_VERT,
          FLAT_COLOR_FRAG.replace("#version 300 es\n", "#version 300 es\n#define GLASS_DOOR\n"),
          "flat-color-glass",
        ),
      ),
    ];

    this.cinemaLens = getWorldUniforms(
      gl,
      linkProgram(gl, vrm2WorldVert, cinemaLensFrag, "cinema-lens"),
    );
    this.tower = [
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, towerFrag, "tower")),
      getWorldUniforms(gl, linkProgram(gl, vrm2WorldVert, towerGlassFrag, "tower-glass")),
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
      this.itemPool.push({ cluster: null as unknown as MeshCluster, distSq: 0, glassDoor: false });
    }
  }

  /**
   * Decides whether to composite `baked.staticMap` (steady state) or use the
   * direct basis-blend shader (zero atlas work while time-of-day eases!).
   */
  prepareFrame(
    baker: RoomBaker,
    baked: BakedRoomTextures,
    room: Room,
    shade: number,
  ): boolean {
    if (!baked.penthouse) {
      baker.updateStaticMap(baked, 0, shade, true);
      return false;
    }
    const t = Math.max(0, Math.min(2, room.time));
    const moved = Math.abs(t - this.lastSeenTime) > 1e-4;
    this.lastSeenTime = t;
    if (moved) {
      this.steadyCount = 0;
      baker.ensureBasisMipmaps(baked);
      return true; // Easing: blend pre-mipmapped basis maps directly!
    }
    this.steadyCount++;
    // Once steady (or already matching staticMap), ensure mipmapped staticMap is ready.
    if (
      Math.abs(baked.lastTime - t) < 1e-4 &&
      Math.abs(baked.lastShade - shade) < 1e-4 &&
      baked.hasMipmaps
    ) {
      return false;
    }
    baker.updateStaticMap(baked, t, shade, true);
    return false;
  }

  private sortFrontToBack(list: DrawItem[]): void {
    for (let i = 1; i < list.length; i++) {
      const cur = list[i]!;
      let j = i - 1;
      while (j >= 0 && list[j]!.distSq > cur.distSq) {
        list[j + 1] = list[j]!;
        j--;
      }
      list[j + 1] = cur;
    }
  }

  /** Renders all visible clusters of `mesh` for one eye. */
  draw(
    mesh: RoomGpuMesh,
    baked: BakedRoomTextures,
    baker: RoomBaker,
    sky: Sky,
    room: Room,
    viewPose: Matrix,
    fov: Fov,
    filmTex: WebGLTexture,
    useEasingShader: boolean,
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

    // Penthouse exact frustum + 2D portal checks.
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
    this.skyQueue.length = 0;
    let poolIdx = 0;

    const clusters = mesh.clusters;
    for (let i = 0; i < clusters.length; i++) {
      const c = clusters[i]!;
      if (penthouse) {
        if (c.zone === ZONE_OUTSIDE) {
          if (!canSeeOutside) continue;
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
        this.itemPool.push({ cluster: c, distSq: 0, glassDoor: false });
      }
      const item = this.itemPool[poolIdx++]!;
      item.cluster = c;
      // Distance squared from eye to nearest point on AABB (accurate front-to-back order).
      const cx = Math.max(c.minX, Math.min(eyeX, c.maxX)) - eyeX;
      const cy = Math.max(c.minY, Math.min(eyeY, c.maxY)) - eyeY;
      const cz = Math.max(c.minZ, Math.min(eyeZ, c.maxZ)) - eyeZ;
      item.distSq = cx * cx + cy * cy + cz * cz;
      // Only run the glass-door reflection shader when the sliding glass at z=4 is in view!
      item.glassDoor =
        penthouse &&
        glassPortalVisible &&
        ((eyeZ < 4.0 && c.maxZ > 4.0) || (eyeZ > 4.0 && c.minZ < 4.0));

      if (c.layer === LAYER_FG) this.fgQueue.push(item);
      else if (c.layer === LAYER_ENCLOSURE) this.encQueue.push(item);
      else if (c.layer === LAYER_SKY) {
        if (!penthouse || canSeeOutside) this.skyQueue.push(item);
      }
    }

    this.sortFrontToBack(this.fgQueue);
    this.sortFrontToBack(this.encQueue);

    const t = penthouse ? Math.max(0, Math.min(2, room.time)) : 0;
    const lamps = smoothstep(0.25, 1.75, t);
    const glow = sky.glow ? sky.glow.amount : 0;
    const blink = 1 - room.blink;
    const spillScale = penthouse ? glow * (0.03 + 1.69 * lamps) : glow;

    // Precompute horizon & interior textile rim light tint once per eye.
    timed3(t, 0.86, 0.93, 1.0, 1.0, 0.56, 0.35, 0.19, 0.2, 0.37, this.horizonRgb);
    // Approximate average interior light (matches interiorLight ambient + warm at mid-room).
    timed3(t, 0.48, 0.49, 0.53, 0.31, 0.24, 0.32, 0.105, 0.112, 0.18, this.rimLightRgb);
    const warmFac = (0.28 + 0.72 * lamps) * (0.43 + sky.shade) * 0.45;
    this.rimLightRgb[0] = this.rimLightRgb[0]! + warmFac * 1.0;
    this.rimLightRgb[1] = this.rimLightRgb[1]! + warmFac * 0.62;
    this.rimLightRgb[2] = this.rimLightRgb[2]! + warmFac * 0.32;

    const easeFrac = t <= 1 ? t : t - 1;
    const lampExt = lamps * (0.6 + sky.shade);
    const lampInt = (0.28 + 0.72 * lamps) * (0.43 + sky.shade);

    gl.enable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.enable(gl.CULL_FACE);
    gl.cullFace(gl.BACK);
    gl.frontFace(gl.CCW);
    gl.bindVertexArray(mesh.vao);

    // Pre-bind common texture units so cluster switches do zero redundant binds!
    // Unit 0: film swatch
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, filmTex);
    // Unit 1: spillMap
    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, baked.spill.texture);
    // Unit 2: staticMap OR envA
    if (!useEasingShader) {
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, baked.staticMap.texture);
    } else {
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, t <= 1 ? baked.day!.texture : baked.dusk!.texture);
      gl.activeTexture(gl.TEXTURE3);
      gl.bindTexture(gl.TEXTURE_2D, t <= 1 ? baked.dusk!.texture : baked.night!.texture);
      gl.activeTexture(gl.TEXTURE4);
      gl.bindTexture(gl.TEXTURE_2D, baked.lamp!.texture);
    }
    if (penthouse && baker.skyCube) {
      gl.activeTexture(gl.TEXTURE5);
      gl.bindTexture(gl.TEXTURE_CUBE_MAP, baker.skyCube);
    }

    let boundProg: WebGLProgram | null = null;

    const drawQueue = (queue: DrawItem[], depthWrite: boolean) => {
      if (queue.length === 0) return;
      gl.depthMask(depthWrite);

      for (let i = 0; i < queue.length; i++) {
        const item = queue[i]!;
        const c = item.cluster;
        const gIdx = item.glassDoor ? 1 : 0;

        if (c.kind <= KIND_BAKED_DECK_FLOOR) {
          const eIdx = useEasingShader && c.kind !== KIND_BAKED_RIM ? 1 : 0;
          const gUse = c.kind === KIND_BAKED_RIM ? 0 : gIdx;
          const bp = this.bakedProgs[c.kind]![gUse]![eIdx]!;
          if (boundProg !== bp.prog) {
            boundProg = bp.prog;
            gl.useProgram(bp.prog);
            gl.uniform4fv(bp.clip, this.clip);
            gl.uniform1i(bp.film, 0);
            gl.uniform1i(bp.spillMap, 1);
            if (eIdx === 0) {
              gl.uniform1i(bp.staticMap, 2);
            } else {
              gl.uniform1i(bp.envA, 2);
              gl.uniform1i(bp.envB, 3);
              gl.uniform1i(bp.lampMap, 4);
              gl.uniform4f(bp.ease, easeFrac, lampExt, lampInt, 0);
            }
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
            if (bp.screenHalf) {
              gl.uniform4f(bp.screenHalf, scr.half[0], scr.half[1], 0, 0);
            }
            if (bp.extra) {
              gl.uniform4f(
                bp.extra,
                this.rimLightRgb[0]!,
                this.rimLightRgb[1]!,
                this.rimLightRgb[2]!,
                scr.half[1],
              );
            }
          }
          gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
          continue;
        }

        if (c.kind === KIND_EMISSIVE_CINEMA) {
          const fp = this.emissiveCinema;
          if (boundProg !== fp.prog) {
            boundProg = fp.prog;
            gl.useProgram(fp.prog);
            gl.uniform4fv(fp.clip, this.clip);
            gl.uniform4f(fp.params, (0.66 + 0.42 * sky.shade) * blink, 0, 0, 0);
          }
          gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
          continue;
        }

        if (c.kind === KIND_PENTHOUSE_BEACON || c.kind === KIND_PENTHOUSE_LED) {
          const fp = this.flatColor[gIdx]!;
          if (boundProg !== fp.prog) {
            boundProg = fp.prog;
            gl.useProgram(fp.prog);
            gl.uniform4fv(fp.clip, this.clip);
            gl.uniform4f(fp.params, spillScale, blink, scr.center[2], glow);
            if (fp.eye) gl.uniform4f(fp.eye, eyeX, eyeY, eyeZ, 0);
            if (fp.horizon) {
              gl.uniform4f(fp.horizon, this.horizonRgb[0]!, this.horizonRgb[1]!, this.horizonRgb[2]!, lamps);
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
            const s = 0.69 + 0.54 * sky.shade;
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
        else if (c.kind === KIND_PENTHOUSE_TOWER) wp = this.tower[gIdx]!;
        else if (c.kind === KIND_PENTHOUSE_STREETS) wp = this.streets[gIdx]!;
        else if (c.kind === KIND_PENTHOUSE_BEZEL) wp = this.bezel[gIdx]!;
        else wp = this.dome[gIdx]!;

        if (boundProg !== wp.prog) {
          boundProg = wp.prog;
          gl.useProgram(wp.prog);
          gl.uniform4fv(wp.clip, this.clip);
          if (wp.film) gl.uniform1i(wp.film, 0);
          if (wp.skyCube) gl.uniform1i(wp.skyCube, 5);
          if (wp.light) gl.uniform4f(wp.light, sky.shade, glow, blink, t);
          if (wp.screen) gl.uniform4f(wp.screen, scr.center[0], scr.center[1], scr.center[2], scr.half[0]);
          if (wp.eye) gl.uniform4f(wp.eye, eyeX, eyeY, eyeZ, 0);
          if (wp.orientation) {
            gl.uniform4f(wp.orientation, scr.angles[0], scr.angles[1], scr.angles[2], scr.half[1]);
          }
        }
        gl.drawElements(gl.TRIANGLES, c.indexCount, mesh.indexType, c.indexByteOffset);
      }
    };

    // 1. Foreground overlapping 3D props (writes depth, front-to-back).
    drawQueue(this.fgQueue, true);
    // 2. Outer non-overlapping enclosure walls/ceiling (HiZ rejects occluded pixels, NO depth writes!).
    drawQueue(this.encQueue, false);
    // 3. SkyDome LAST (HiZ rejects all occluded pixels, NO depth writes!).
    drawQueue(this.skyQueue, false);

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
    for (const g of this.bakedProgs) {
      for (const e of g) {
        for (const p of e) del(p.prog);
      }
    }
    del(this.emissiveCinema.prog);
    del(this.flatColor[0].prog);
    del(this.flatColor[1].prog);
    del(this.cinemaLens.prog);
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
