//! Exports room plans, UV-packed `VRM2` meshes and GLSL ES 3.00 shaders from
//! the Rust source into web/generated. Skips work when inputs are unchanged.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const WEB = resolve(dirname(import.meta.path), "../..");
const ROOT = resolve(WEB, "..");
const SRC = join(ROOT, "src");
const OUT = join(WEB, "generated");
const STAMP = join(OUT, ".rooms-stamp.json");

const ROOM_SOURCES = [
  "src/environment/world.rs",
  "src/environment/world/cinema.rs",
  "src/environment/world/penthouse.rs",
  "src/environment/world/penthouse/interior.rs",
  "src/environment/world/export.rs",
];

const SHADER_SOURCES = [
  "src/world.vert",
  "src/world.frag",
  "src/penthouse.glsl",
  "src/eye.vert",
  "src/eye.frag",
  "src/environment.glsl",
  "src/glow.glsl",
  "src/sheet.vert",
  "src/sheet.frag",
  "src/model.vert",
  "src/model.frag",
  "src/iris.frag",
  "src/glass.comp",
  "src/lighting.comp",
  "src/environment.comp",
  "src/swatch.comp",
];

const ROOM_OUTPUTS = [
  "worlds.json",
  "cinema.bin",
  "deck.bin",
  "living.bin",
  "bedroom.bin",
];

const SHADER_OUTPUTS = ["shaders.ts"];

function hashFiles(paths: string[]): string {
  const hash = createHash("sha256");
  for (const rel of paths) {
    hash.update(rel);
    hash.update("\0");
    hash.update(readFileSync(join(ROOT, rel)));
    hash.update("\0");
  }
  return hash.digest("hex");
}

function inlineIncludes(source: string, seen = new Set<string>()): string {
  return source.replace(/^\s*#include\s+"([^"]+)"\s*$/gm, (_, file: string) => {
    if (seen.has(file)) return "";
    seen.add(file);
    const body = readFileSync(join(SRC, file), "utf8");
    return `// --- ${file} ---\n${inlineIncludes(body, seen)}\n// --- end ${file} ---`;
  });
}

function rewritePushConstants(source: string): string {
  return source.replace(
    /layout\s*\(\s*push_constant\s*\)\s*uniform\s+(\w+)\s*\{([\s\S]*?)\}\s*(\w+)\s*;/g,
    (_, typeName: string, body: string, varName: string) =>
      `struct ${typeName} {${body}};\nuniform ${typeName} ${varName};`,
  );
}

/** Transforms a Vulkan GLSL 450 vertex or fragment shader to GLSL ES 3.00. */
export function glsl450ToEs3(file: string, stage: "vert" | "frag"): string {
  let code = readFileSync(join(SRC, file), "utf8");
  code = code.replace(/^\s*#version\s+450\b[^\n]*$/m, "");
  code = inlineIncludes(code);
  code = rewritePushConstants(code);
  code = code.replace(/layout\s*\(\s*binding\s*=\s*\d+\s*\)\s*/g, "");
  if (stage === "vert") {
    code = code.replace(
      /layout\s*\(\s*location\s*=\s*\d+\s*\)\s*((?:flat\s+|smooth\s+|centroid\s+)*out\b)/g,
      "$1",
    );
    code = code.replace(/\bgl_VertexIndex\b/g, "gl_VertexID");
  } else {
    code = code.replace(
      /layout\s*\(\s*location\s*=\s*\d+\s*\)\s*((?:flat\s+|smooth\s+|centroid\s+)*in\b)/g,
      "$1",
    );
  }
  const header = [
    "#version 300 es",
    "precision highp float;",
    "precision highp int;",
    "precision highp sampler2D;",
  ].join("\n");
  return `${header}\n${code.trimStart()}`;
}

/**
 * Transforms a Vulkan GLSL 450 2D image-writing compute kernel into a
 * fullscreen GLSL ES 3.00 fragment shader.
 */
export function computeToFragmentEs3(file: string): string {
  let code = readFileSync(join(SRC, file), "utf8");
  code = code.replace(/^\s*#version\s+450\b[^\n]*$/m, "");
  code = inlineIncludes(code);
  code = rewritePushConstants(code);
  code = code.replace(/^\s*layout\s*\(\s*local_size_[^\)]+\)\s*in\s*;\s*$/gm, "");
  code = code.replace(
    /^\s*layout\s*\([^)]*\)\s*writeonly\s+uniform\s+image2D\s+(\w+)\s*;\s*$/gm,
    "uniform ivec2 uTargetSize;\nlayout(location=0) out vec4 uTargetColor;",
  );
  code = code.replace(/layout\s*\(\s*binding\s*=\s*\d+\s*\)\s*/g, "");
  code = code.replace(/\bgl_GlobalInvocationID\.xy\b/g, "gl_FragCoord.xy");
  code = code.replace(/\bimageSize\s*\(\s*\w+\s*\)/g, "uTargetSize");
  code = code.replace(
    /\bimageStore\s*\(\s*\w+\s*,\s*[^,]+\s*,([\s\S]*?)\)\s*;/g,
    (_, expr: string) => `uTargetColor = (${expr.trim()});`,
  );
  code = code.replace(/\b(pc\.(?:thumbnail|scene))\s*==\s*(\d+)\b/g, "$1==$2u");
  const header = [
    "#version 300 es",
    "precision highp float;",
    "precision highp int;",
    "precision highp sampler2D;",
  ].join("\n");
  return `${header}\n${code.trimStart()}`;
}

/**
 * Splits src/swatch.comp at its workgroup barrier into two WebGL2 fragment
 * passes: a 16x12 stratified tile average and the 32x18 Gaussian irradiance
 * field.
 */
export function swatchToTwoPassEs3(): { reduce: string; blur: string } {
  const raw = readFileSync(join(SRC, "swatch.comp"), "utf8");
  const barrier = raw.indexOf("barrier();");
  if (barrier < 0) throw new Error("swatch.comp missing barrier()");
  const before = raw.slice(0, barrier);
  const after = raw.slice(barrier + "barrier();".length);

  const loopMatch = before.match(
    /(vec3 samples=vec3\(0\.\);[\s\S]*?)\btiles\[k\]\s*=\s*([^;]+);/,
  );
  if (!loopMatch) throw new Error("swatch.comp tile loop not recognized");
  const reduce = [
    "#version 300 es",
    "precision highp float;",
    "precision highp int;",
    "precision highp sampler2D;",
    "uniform sampler2D picture;",
    "layout(location=0) out vec4 uTargetColor;",
    "void main(){",
    "    vec2 tile=floor(gl_FragCoord.xy);",
    `    ${loopMatch[1]!.trim()}`,
    `    uTargetColor=vec4(${loopMatch[2]!.trim()},1.);`,
    "}",
  ].join("\n");

  const blurBody = after
    .replace(/\bgl_GlobalInvocationID\.xy\b/g, "gl_FragCoord.xy")
    .replace(/\bimageSize\s*\(\s*\w+\s*\)/g, "uTargetSize")
    .replace(/\btiles\[y\*16\+x\]/g, "texelFetch(tiles,ivec2(x,y),0).rgb")
    .replace(
      /\bimageStore\s*\(\s*\w+\s*,\s*[^,]+\s*,([\s\S]*?)\)\s*;/g,
      (_, expr: string) => `uTargetColor=(${expr.trim()});`,
    );
  const blur = [
    "#version 300 es",
    "precision highp float;",
    "precision highp int;",
    "precision highp sampler2D;",
    "uniform sampler2D tiles;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uTargetColor;",
    "void main(){",
    blurBody,
  ].join("\n");
  return { reduce, blur };
}

/**
 * Derives specialized UV-lightmap bake shaders, single-source procedural
 * albedo shaders, hoisted skyline/street shaders, and RGB sky cubemap shaders
 * directly from src/world.vert, src/world.frag, and src/penthouse.glsl.
 */
function deriveWorldVariants(worldVertEs3: string, worldFragEs3: string) {
  const worldVertSrc = readFileSync(join(SRC, "world.vert"), "utf8");
  const worldFragSrc = readFileSync(join(SRC, "world.frag"), "utf8");
  const penthouseSrc = readFileSync(join(SRC, "penthouse.glsl"), "utf8");

  const mustMatch = (src: string, re: RegExp, label: string): RegExpMatchArray => {
    const m = src.match(re);
    if (!m) throw new Error(`Failed to extract ${label} from shader source`);
    return m;
  };

  const paletteDecl = mustMatch(
    worldVertSrc,
    /const vec3 palette\[\]=vec3\[\]\([\s\S]*?\);/,
    "world.vert palette",
  )[0];
  const matDeclsCinema = mustMatch(
    worldFragSrc,
    /const int VELVET=[\s\S]*?FLUTING=13;/,
    "world.frag cinema material constants",
  )[0];
  const matDeclsPenthouse = mustMatch(
    penthouseSrc,
    /const int DOME=[\s\S]*?PILLOW=37;/,
    "penthouse.glsl material constants",
  )[0];
  const hashNoise = penthouseSrc.slice(0, penthouseSrc.indexOf("vec3 timed("));
  const timedHorizon = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 timed("),
    penthouseSrc.indexOf("vec3 heavens("),
  );
  const heavensFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 heavens(vec3 ray){"),
    penthouseSrc.indexOf("\nvec3 city("),
  );
  const seamFn = penthouseSrc.slice(
    penthouseSrc.indexOf("float seam(float distance"),
    penthouseSrc.indexOf("vec3 textile("),
  );
  const textileFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 textile("),
    penthouseSrc.indexOf("vec3 walnut("),
  );
  const walnutFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 walnut("),
    penthouseSrc.indexOf("vec3 marble("),
  );
  const marbleFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 marble("),
    penthouseSrc.indexOf("vec3 surfaceColor("),
  );
  const landscapeFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 landscape("),
    penthouseSrc.indexOf("float contact("),
  );
  const glassFn = penthouseSrc.slice(penthouseSrc.indexOf("vec3 penthouse(){"));

  // VRM3 vertex adapter for worldVert (unpacks normAux/meta into world.vert inputs).
  const vrm2WorldVert = worldVertEs3
    .replace(
      /layout\(location=1\)\s+in\s+vec3\s+normal;\s*\nlayout\(location=2\)\s+in\s+vec2\s+surface;/,
      [
        "layout(location=1) in vec4 normAux;",
        "layout(location=2) in vec2 atlasUv;",
        "layout(location=3) in vec2 filmUv;",
        "layout(location=4) in vec4 meta;",
      ].join("\n"),
    )
    .replace(
      /void main\(\)\{/,
      [
        "void main(){",
        "    vec3 normal = normAux.xyz;",
        "    vec2 surface = vec2(floor(meta.x * 255.0 + 0.5), normAux.w * 2.0);",
      ].join("\n"),
    );

  // UV-space baker vertex shader: rasterizes each chart into its atlas rect,
  // with optional sub-texel jitter so border texel centers are never missed by
  // top-left rasterization tie-breaking.
  const bakeWorldVert = vrm2WorldVert
    .replace(
      "uniform Params p;",
      "uniform Params p;\nuniform vec2 uBakeJitter;",
    )
    .replace(
      /gl_Position=vec4\(dot\(p\.clip\[0\],v\),dot\(p\.clip\[1\],v\),dot\(p\.clip\[2\],v\),dot\(p\.clip\[3\],v\)\);/,
      "gl_Position=vec4(atlasUv * 2.0 - 1.0 + uBakeJitter, 0.0, 1.0);",
    );

  // --- 1. Cinema smooth lightmap + spillScalar baker ---
  // For CARPET & QUILT, bake pure smooth irradiance (base=1); for PLASTER, skip
  // starfield (runs at runtime); for all others bake smooth static lighting.
  // Alpha outputs 1.0 + spillScalar (valid-texel dilation mask + exact spill).
  const quiltCarpetRe = /if\(material==QUILT \|\| material==CARPET\) \{[\s\S]*?\n    \}/;
  const plasterStarRe = /if\(material==PLASTER\) \{[\s\S]*?\n    \}/;
  const quiltCarpetBlock = mustMatch(worldFragSrc, quiltCarpetRe, "world.frag QUILT/CARPET")[0];
  const plasterStarBlock = mustMatch(worldFragSrc, plasterStarRe, "world.frag PLASTER stars")[0];

  const bakeCinemaFrag = worldFragEs3
    .replace(/\/\/ --- penthouse\.glsl ---[\s\S]*?\/\/ --- end penthouse\.glsl ---/, "")
    .replace(/if\(material>=DOME\)\{[\s\S]*?\}/, "")
    .replace(quiltCarpetRe, "if(material==QUILT || material==CARPET){base=vec3(1.);}")
    .replace(plasterStarRe, "")
    .replace(
      /vec2 uv=\.5\+vec2\(\.36,-\.34\)\*local\*sqrt\(falloff\);[\s\S]*$/,
      [
        "float spillScalar = material==BLACK ? 0.0 : falloff*(.26+1.16*wrap)*finish.a;",
        "    color = vec4(lit*finish.a, 1.0 + spillScalar);",
        "}",
      ].join("\n"),
    );

  // --- 2. Penthouse pure smooth irradiance + spillScalar baker ---
  // Keeps ALL contact-shadow AO from src/penthouse.glsl (except time-varying deck
  // sun shadow, which runs per-pixel on the deck floor for exact easing), sets
  // base=vec3(1.0) so RGB is pure smooth irradiance, and packs 1.0+spillScalar in
  // alpha on the p.light.y>0.5 pass (or 1.0/2.0 outside/inside flag otherwise).
  const deckContactAo = mustMatch(
    penthouseSrc,
    /if\(at\.y<-\.99\)\{[\s\S]*?\n        \}/,
    "penthouse.glsl deck contact AO",
  )[0].replace(/if\(p\.screen\.z<4\.\)ao\*=1\.-\.36\*shadow\*\(1\.-lamps\);/, "");

  const interiorContactAo = mustMatch(
    penthouseSrc,
    /if\(inside && at\.y<-\.95 && N\.y>\.5\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl interior contact AO",
  )[0];

  const lightingCore = mustMatch(
    penthouseSrc,
    /vec3 light=timed\(vec3\(\.86[\s\S]*?if\(inside\)lit=base\*interiorLight\(N,lamps\);/,
    "penthouse.glsl lighting core",
  )[0];

  const spillPartCore = mustMatch(
    penthouseSrc,
    /vec2 halfSize=vec2\(p\.screen\.w,p\.orientation\.w\);[\s\S]*?if\(p\.screen\.z>4\.\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl spill & partition mask",
  )[0]
    .replace(/vec2 uv=\.5\+vec2\(\.41,-\.39\)\*local\*sqrt\(falloff\);\s*\n\s*vec3 spill=textureLod\(film,uv,0\.\)\.rgb\*falloff\*p\.light\.y;/, "float partMask=1.0;")
    .replace(/\bspill\*=/g, "partMask*=");

  const penthouseBakeBody = [
    "vec4 bakePenthouse(){",
    "    vec3 N=normalize(n);",
    "    float lamps=smoothstep(.25,1.75,p.light.w);",
    "    bool inside=at.z>4.02;",
    "    float ao=finish.a;",
    "    if(material==TEAK){",
    `        ${deckContactAo}`,
    "    }",
    `    ${interiorContactAo}`,
    "    vec3 base=vec3(1.);",
    `    ${lightingCore}`,
    `    ${spillPartCore}`,
    "    float spillScalar=falloff*(.29+wrap)*partMask*ao;",
    "    float a = p.light.y > 0.5 ? (1.0 + spillScalar) : (inside ? 2.0 : 1.0);",
    "    return vec4(lit*ao, a);",
    "}",
  ].join("\n");

  const bakePenthouseFrag = worldFragEs3
    .replace(
      /vec3 surfaceColor\(\)\{[\s\S]*?vec3 penthouse\(\)\{[\s\S]*?\n\}/,
      penthouseBakeBody,
    )
    .replace(/void main\(\)\{[\s\S]*$/, "void main(){color=bakePenthouse();}\n");

  // --- 3. Cinema runtime detail shader (CARPET, QUILT, PLASTER) ---
  const cinemaDetailFrag = [
    "#version 300 es",
    "precision highp float;",
    "in vec2 vAtlasUv;",
    "in vec2 vFilmUv;",
    "in vec3 vAt;",
    "in vec3 vN;",
    "in float vAo;",
    "flat in int vMat;",
    "layout(location=0) out vec4 color;",
    "uniform sampler2D uStaticMap;",
    "uniform sampler2D uFilm;",
    "uniform vec4 uParams; // x=spillScale, y=blink",
    "uniform vec4 uEye;",
    paletteDecl,
    matDeclsCinema,
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 2.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = palette[material];",
    "    vec3 sheen = vec3(0.31 + 0.34 * max(N.y, 0.0));",
    "    vec3 lit;",
    "    if (material == PLASTER) {",
    "        vec3 starLit = vec3(0.0);",
    `        ${plasterStarBlock.replace("lit+=", "starLit+=")}`,
    "        lit = irr + starLit * vAo;",
    "    } else {",
    `        ${quiltCarpetBlock}`,
    "        lit = base * irr;",
    "        if (material == QUILT) {",
    "            float rim = 1.0 - abs(dot(N, normalize(at - uEye.xyz)));",
    "            float r2 = rim * rim;",
    "            sheen += 0.64 * r2;",
    "            lit += vec3(0.077, 0.028, 0.018) * (r2 * vAo);",
    "        }",
    "    }",
    "    if (spS > 0.0) {",
    "        lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + sheen) * spS;",
    "    }",
    "    color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

  // --- 4. Penthouse runtime procedural-albedo shaders (single-source from penthouse.glsl) ---
  const glassDoorTail = [
    "#ifdef GLASS_DOOR",
    "    if ((at.z - 4.0) * (uEye.z - 4.0) < 0.0) {",
    "        vec3 Vg = normalize(at - uEye.xyz);",
    "        vec3 pane = uEye.xyz + Vg * ((4.0 - uEye.z) / Vg.z);",
    "        if (abs(pane.x) <= 7.0 && pane.y >= -1.0 && pane.y <= 2.44) {",
    "            vec3 refl = uHorizon.rgb * 0.36;",
    "            if (Vg.z > 0.0 && uParams.z < 4.0) {",
    "                vec2 hit = pane.xy + Vg.xy * ((pane.z - uParams.z) / Vg.z);",
    "                vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uExtra.w);",
    "                if (max(abs(guv.x), abs(guv.y)) < 1.0) refl = textureLod(uFilm, 0.5 + guv * vec2(0.5, -0.5), 0.0).rgb * uParams.w;",
    "            }",
    "            lit = mix(lit, refl, 0.074 + 0.28 * pow(1.0 - abs(Vg.z), 3.0));",
    "        }",
    "    }",
    "#endif",
    "    color = vec4(clamp(lit * uParams.y, 0.0, 1.0), 1.0);",
  ].join("\n");

  const penthouseHeader = [
    "#version 300 es",
    "precision highp float;",
    "in vec2 vAtlasUv;",
    "in vec2 vFilmUv;",
    "in vec3 vAt;",
    "in vec3 vN;",
    "in float vAo;",
    "flat in int vMat;",
    "layout(location=0) out vec4 color;",
    "uniform sampler2D uStaticMap;",
    "uniform sampler2D uFilm;",
    "uniform vec4 uParams;  // x=spillScale, y=blink, z=screenZ, w=glow",
    "uniform vec4 uEye;",
    "uniform vec4 uHorizon; // rgb=horizon(), w=lamps",
    "uniform vec4 uScreen;  // xyz=screenCenter, w=screenHalfW",
    "uniform vec4 uExtra;   // w=screenHalfH",
    matDeclsPenthouse,
  ].join("\n");

  const withGlass = (src: string) =>
    src.replace("#version 300 es\n", "#version 300 es\n#define GLASS_DOOR\n");

  // 4a. TEAK & SLATS (grain, board lines, deck sun shadow & deck screen reflection).
  const teakGrainBlock = mustMatch(
    penthouseSrc,
    /vec2 q=material==TEAK[\s\S]*?fwidth\(q\.y\)\)\);/,
    "penthouse.glsl TEAK/SLATS grain",
  )[0];
  const deckSunShadow = mustMatch(
    penthouseSrc,
    /float reach=at\.z\+4\.8;[\s\S]*?1\.-smoothstep\(3\.,4\.,reach\)\);/,
    "penthouse.glsl deck sun shadow",
  )[0];
  const penthouseTeakFrag = [
    penthouseHeader,
    hashNoise.replace(matDeclsPenthouse, ""),
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base;",
    `    ${teakGrainBlock}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    "    if (material == TEAK && at.y < -0.99 && uParams.z < 4.0) {",
    "        float lamps = uHorizon.w;",
    `        ${deckSunShadow}`,
    "        float sunVis = 1.0 - 0.36 * shadow * (1.0 - lamps);",
    "        if (uParams.w > 0.0 && lamps > 0.0) {",
    "            vec3 rel = at - uScreen.xyz;",
    "            vec3 locEye = uEye.xyz - uScreen.xyz;",
    "            vec3 r = reflect(rel - locEye, vec3(0.0, 1.0, 0.0));",
    "            if (r.z < -0.001 && rel.z > 0.0) {",
    "                vec2 ruv = (rel.xy - r.xy * rel.z / r.z) / vec2(uScreen.w, uExtra.w);",
    "                float shine = 1.0 - smoothstep(0.65, 1.48, max(abs(ruv.x), abs(ruv.y)));",
    "                if (shine > 0.0) {",
    "                    float ao = vAo;",
    `                    ${deckContactAo.replace(/^if\(at\.y<-\.99\)\{/, "").replace(/\}\s*$/, "")}`,
    "                    lit += textureLod(uFilm, clamp(0.5 + ruv * vec2(0.5, -0.5), 0.0, 1.0), 0.0).rgb * (shine * lamps * 0.38 * uParams.w * ao);",
    "                }",
    "            }",
    "        }",
    "        lit *= sunVis;",
    "    }",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4b. OAK (walnut grain, floor boards, living floor warm media-wall strip).
  const oakBlock = mustMatch(
    penthouseSrc,
    /if\(material==OAK\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl OAK block",
  )[0];
  const oakFloorStrip = mustMatch(
    penthouseSrc,
    /if\(inside && material==OAK && at\.y<-\.99\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl OAK floor strip",
  )[0];
  const penthouseOakFrag = [
    penthouseHeader,
    hashNoise.replace(matDeclsPenthouse, ""),
    walnutFn,
    "void main(){",
    "    int material = OAK;",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    bool inside = at.z > 4.02;",
    "    float lamps = uHorizon.w;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base;",
    `    ${oakBlock}`,
    "    vec3 lit = base * irr;",
    `    ${oakFloorStrip.replace("lit+=", "lit+=vAo*")}`,
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4c. STONE & PRINT (interior marble, exterior limestone noise, print landscape).
  const stoneBlock = mustMatch(
    penthouseSrc,
    /if\(inside && material==STONE\)base=marble\([^;]+;\s*\n\s*else if\(material==STONE\)base=[^;]+;/,
    "penthouse.glsl STONE block",
  )[0];
  const penthouseStonePrintFrag = [
    penthouseHeader,
    hashNoise.replace(matDeclsPenthouse, ""),
    seamFn,
    landscapeFn.replace(/\bat\b/g, "vAt"),
    marbleFn,
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    bool inside = at.z > 4.02;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = vec3(1.0);",
    "    if (material == PRINT) base = landscape();",
    `    ${stoneBlock}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4d. TEXTILE (LINEN, JADE, WOOL, MIST, PAD, THROW, CUFF, PILLOW).
  const linenSelvedgeBlock = mustMatch(
    penthouseSrc,
    /if\(!inside && material==LINEN && at\.y<-\.45\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl exterior LINEN selvedge",
  )[0];
  const woolBlock = mustMatch(
    penthouseSrc,
    /if\(material==WOOL\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl WOOL rug",
  )[0];
  const textileBranchBlock = mustMatch(
    penthouseSrc,
    /if\(inside && \(material==LINEN[\s\S]*?sin\(weave\.y\*6\.28\);\s*\n\s*\}/,
    "penthouse.glsl textile branch",
  )[0];
  const textileBaseAssigns = mustMatch(
    penthouseSrc,
    /if\(material==LINEN\)base=[^;]+;[\s\S]*?if\(material==PILLOW\)base=[^;]+;/,
    "penthouse.glsl textile base palette",
  )[0];
  // textileFn uses global `at` and `material` — wrap as local args or declare module vars.
  const penthouseTextileFrag = [
    penthouseHeader,
    hashNoise.replace(matDeclsPenthouse, ""),
    seamFn,
    textileFn
      .replace("vec3 textile(vec3 base,vec3 N,float rim){", "vec3 textile(vec3 base,vec3 N,float rim,vec3 at,int material){"),
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec3 V = normalize(at - uEye.xyz);",
    "    float rim = 1.0 - abs(dot(N, V));",
    "    bool inside = at.z > 4.02;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = vec3(0.90, 0.85, 0.76);",
    `    ${textileBaseAssigns}`,
    `    ${woolBlock}`,
    `    ${textileBranchBlock.replace("textile(base,N,rim)", "textile(base,N,rim,at,material)")}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");
  // Sanity-ensure exterior linen selvedge is present (already inside textileBaseAssigns!).
  if (!penthouseTextileFrag.includes("selvedges")) {
    throw new Error(`Expected exterior linen selvedge in penthouseTextileFrag (${linenSelvedgeBlock.length})`);
  }

  // --- 5. Hoisted Tower & Streets shaders (derived directly from src/penthouse.glsl) ---
  const cityFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 city("),
    penthouseSrc.indexOf("// Two rows of rooftops"),
  );
  const streetsFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 streets("),
    penthouseSrc.indexOf("// Intersect a reflected ray"),
  );
  // Extract exact timed() call expressions for Tower & Streets to ensure single-source.
  const towerVert = [
    "#version 300 es",
    "precision highp float;",
    "layout(location=0) in vec3 position;",
    "layout(location=1) in vec4 normAux;",
    "layout(location=2) in vec2 atlasUv;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "uniform vec3 uTowerWall;",
    "out vec3 at;",
    "out vec3 n;",
    "out vec2 vQ;",
    "out vec3 vWallBase;",
    "out vec3 vWinColor;",
    "out float vSide;",
    "out float vFog;",
    "flat out float seed;",
    "void main(){",
    "    vec4 v = vec4(position, 1.0);",
    "    gl_Position = vec4(dot(p.clip[0], v), dot(p.clip[1], v), dot(p.clip[2], v), dot(p.clip[3], v));",
    "    at = position;",
    "    n = normalize(normAux.xyz);",
    "    float style = (floor(atlasUv.x * 65535.0 + 0.5) * 65536.0 + floor(atlasUv.y * 65535.0 + 0.5)) / 4294967295.0;",
    "    seed = style;",
    "    float side = 0.57 + 0.25 * n.z - 0.18 * n.x;",
    "    vSide = side;",
    "    vQ = vec2(at.x + at.z, at.y) / vec2(1.7 + 1.2 * style, 3.1 + 0.8 * style);",
    "    vWallBase = uTowerWall * (0.46 + side * style) * mix(vec3(0.58, 0.82, 1.0), vec3(1.12, 0.99, 0.78), style);",
    "    float lamps = smoothstep(0.25, 1.75, p.light.w);",
    "    vWinColor = lamps * mix(vec3(1.0, 0.64, 0.29), vec3(0.50, 0.77, 1.0), step(0.66, style));",
    "    vFog = exp2(-length(at.xz) * 0.0034);",
    "}",
  ].join("\n");

  const towerCityBody = cityFn
    .replace(
      /vec2 q=vec2\(at\.x\+at\.z,at\.y\)\/vec2\(1\.7\+1\.2\*style,3\.1\+\.8\*style\);/,
      "vec2 q=vQ;",
    )
    .replace(/float side=[^;]+;/, "float side=vSide;")
    .replace(
      /vec3 wall=timed\([^;]+;\s*\n\s*vec3 reflection=timed\([^;]+;\s*\n\s*wall\*=mix\([^;]+;/,
      "vec3 wall=vWallBase;\n    vec3 reflection=uTowerRefl;",
    )
    .replace(/timed\(vec3\(\.39,\.44,\.48\),vec3\(\.95,\.46,\.23\),vec3\(\.02\)\)/, "uTowerBand")
    .replace(
      /lamps\*occupied\*mix\(vec3\(1\.,\.64,\.29\),vec3\(\.50,\.77,1\.\),step\(\.66,style\)\)/,
      "occupied*vWinColor",
    )
    .replace(/float fog=exp2\(-length\(at\.xz\)\*\.0034\);/, "float fog=vFog;")
    .replace(/horizon\(\)\*\(\.72-\.23\*lamps\)/, "uFogColor");

  const towerFragBase = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "in vec3 n;",
    "in vec2 vQ;",
    "in vec3 vWallBase;",
    "in vec3 vWinColor;",
    "in float vSide;",
    "in float vFog;",
    "flat in float seed;",
    "layout(location=0) out vec4 color;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "uniform sampler2D film;",
    "uniform vec3 uTowerRefl;",
    "uniform vec3 uTowerBand;",
    "uniform vec3 uFogColor;",
    "uniform vec3 uHorizonRgb;",
    hashNoise.replace(matDeclsPenthouse, ""),
    "vec3 horizon(){return uHorizonRgb;}",
    towerCityBody,
    "#ifdef GLASS_DOOR",
    glassFn.replace("surfaceColor()", "city(normalize(at-p.eye.xyz),normalize(n),smoothstep(.25,1.75,p.light.w))"),
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=city(normalize(at-p.eye.xyz),normalize(n),smoothstep(.25,1.75,p.light.w));",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  const streetsBody = streetsFn
    .replace(/vec3 asphalt=timed\([^;]+;/, "vec3 asphalt=uAsphalt;")
    .replace(/vec3 tile=timed\([^;]+;/, "vec3 tile=uTile;")
    .replace(/horizon\(\)\*\(\.72-\.23\*lamps\)/, "uFogColor");

  const streetsFragBase = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "layout(location=0) out vec4 color;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "uniform sampler2D film;",
    "uniform vec3 uAsphalt;",
    "uniform vec3 uTile;",
    "uniform vec3 uFogColor;",
    "uniform vec3 uHorizonRgb;",
    hashNoise.replace(matDeclsPenthouse, ""),
    "vec3 horizon(){return uHorizonRgb;}",
    streetsBody,
    "#ifdef GLASS_DOOR",
    glassFn.replace("surfaceColor()", "streets(smoothstep(.25,1.75,p.light.w))"),
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=streets(smoothstep(.25,1.75,p.light.w));",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  // Constant-folded Bezel shader directly from src/world.frag / penthouse.glsl.
  const foldPenthouse = (matName: string, glassDoor: boolean): string => {
    let s = worldFragEs3
      .replace(/flat\s+in\s+int\s+material\s*;/, "")
      .replace(/PILLOW=\d+;/, (m) => `${m}\nconst int material=${matName};`)
      .replace(/void main\(\)\{[\s\S]*$/, "void main(){color=shown(penthouse()*p.light.z);}\n");
    if (!glassDoor) {
      s = s.replace(
        /vec3 penthouse\(\)\{[\s\S]*?\n\}/,
        "vec3 penthouse(){return surfaceColor();}",
      );
    }
    return s;
  };

  // Cinema lens + rear projection booth fascia (exact from src/world.frag).
  const cinemaLensFrag = worldFragEs3
    .replace(/\/\/ --- penthouse\.glsl ---[\s\S]*?\/\/ --- end penthouse\.glsl ---/, "")
    .replace(/if\(material>=DOME\)\{[\s\S]*?\}/, "");

  // --- 6. SkyDome static mask cubemap -> pre-baked RGB sky cubemap -> 1-sample runtime ---
  const nightBlock = mustMatch(heavensFn, /if\(night>0\.\)\{([\s\S]*?)\n    \}/, "heavens night")[1]!;
  const cloudBlock = mustMatch(heavensFn, /vec2 q=[\s\S]*?float cloud=[^;]+;/, "heavens cloud")[0];
  const cloudMaskExpr = mustMatch(
    heavensFn,
    /smoothstep\([^)]+cloud\)\*smoothstep\([^)]+h\)/,
    "heavens cloud mask",
  )[0];
  const nebColor = mustMatch(heavensFn, /band\*(vec3\([^)]+\))\*nebula/, "heavens nebula color")[1]!;
  const starColor = mustMatch(heavensFn, /sky\+=night\*(vec3\([^)]+\))\*\(\(\.88/, "heavens star color")[1]!;

  // Bake smooth cloudMask (R), night nebula (G), and moon disc+halo (B) into
  // skyMaskCube; pinpoint stars run procedurally at night in domeRuntimeFrag so
  // single-pixel stars stay 100% sharp with zero cubemap softening.
  const nightBake = nightBlock
    .replace(/sky\+=night\*band\*vec3\([^)]+\)\*nebula\*nebula;/, "nebVal = band * nebula * nebula;")
    .replace(
      /sky\+=night\*vec3\([^)]+\)\*\(([\s\S]*?\+\.21\*exp2\(-12\.\*m\))[\s\S]*?\);/,
      "moonVal = ($1);",
    );
  const domeBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform vec3 uRight;",
    "uniform vec3 uUp;",
    "uniform vec3 uForward;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uOut;",
    hashNoise,
    "void main(){",
    "    vec2 fuv = (gl_FragCoord.xy / vec2(uTargetSize)) * 2.0 - 1.0;",
    "    vec3 ray = normalize(uForward + uRight * fuv.x + uUp * fuv.y);",
    "    float h = max(ray.y, 0.0);",
    "    float nebVal = 0.0;",
    "    float moonVal = 0.0;",
    nightBake,
    `    ${cloudBlock}`,
    `    float cloudMask = ${cloudMaskExpr};`,
    "    uOut = vec4(cloudMask, clamp(nebVal * 0.5, 0.0, 1.0), clamp(moonVal * 0.5, 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

  const heavensFromMaskFn = heavensFn
    .replace(
      "float h=max(ray.y,0.);",
      "float h=max(ray.y,0.);\n    vec3 baked=texture(uSkyMaskCube,ray).rgb;",
    )
    .replace(
      /(vec3 sun=[\s\S]*?exp2\(-27\.\*d\)\);)/,
      "if(night<1.){\n    $1\n    }",
    )
    .replace(
      /if\(night>0\.\)\{[\s\S]*?\n    \}/,
      `if(night>0.){\n        sky+=night*(${nebColor}*(baked.g*2.0)+${starColor}*(baked.b*2.0));\n    }`,
    )
    .replace(cloudBlock, "")
    .replace(cloudMaskExpr, "baked.r");

  // Bakes time-dependent final RGB sky (gradient + sun + moon + nebula + clouds)
  // into a cubemap (runs only when time changes!).
  const domeBakeRgbFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform samplerCube uSkyMaskCube;",
    "uniform vec3 uRight;",
    "uniform vec3 uUp;",
    "uniform vec3 uForward;",
    "uniform ivec2 uTargetSize;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "layout(location=0) out vec4 uOut;",
    timedHorizon,
    heavensFromMaskFn,
    "void main(){",
    "    vec2 fuv = (gl_FragCoord.xy / vec2(uTargetSize)) * 2.0 - 1.0;",
    "    vec3 ray = normalize(uForward + uRight * fuv.x + uUp * fuv.y);",
    "    uOut = vec4(clamp(heavens(ray), 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

  const starUvBlock = mustMatch(
    nightBlock,
    /vec2 uv=ray\.xz\/\(1\.\+h\)\*310\.;[\s\S]*?float band=exp2\([^;]+;/,
    "heavens star field",
  )[0];
  const starExpr = mustMatch(
    nightBlock,
    /smoothstep\(\.967-\.09\*band,1\.,star\)\*\(1\.-smoothstep\(\.015,\.23,spot\)\)\*smoothstep\(\.06,\.35,h\)/,
    "heavens star expr",
  )[0];
  const domeEvalFn = [
    "vec3 skySample(vec3 ray){",
    "    vec3 c = texture(uSkyRgbCube, ray).rgb;",
    "    float night = max(0.0, p.light.w - 1.0);",
    "    if (night > 0.0) {",
    "        float h = max(ray.y, 0.0);",
    `        ${starUvBlock}`,
    `        float starVal = ${starExpr};`,
    "        // Attenuate stars under clouds identically to heavens() final mix.",
    "        float cloudMask = texture(uSkyMaskCube, ray).r;",
    "        float starAtten = 1.0 - cloudMask * (0.81 - 0.51 * night);",
    `        c += night * ${starColor} * starVal * starAtten;`,
    "    }",
    "    return c;",
    "}",
  ].join("\n");

  const domeGlassFn = glassFn.replace("surfaceColor()", "skySample(normalize(at-p.eye.xyz))");

  // Runtime SkyDome: 1 cubemap fetch during day/sunset; + crisp procedural stars at night!
  const domeRuntimeFrag = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "layout(location=0) out vec4 color;",
    "uniform samplerCube uSkyRgbCube;",
    "uniform samplerCube uSkyMaskCube;",
    "uniform sampler2D film;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    hashNoise.replace(matDeclsPenthouse, ""),
    domeEvalFn,
    "#ifdef GLASS_DOOR",
    "uniform vec3 uHorizonRgb;",
    "vec3 horizon(){return uHorizonRgb;}",
    domeGlassFn,
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=skySample(normalize(at-p.eye.xyz));",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  return {
    vrm2WorldVert,
    bakeWorldVert,
    bakeCinemaFrag,
    bakePenthouseFrag,
    cinemaDetailFrag,
    penthouseTeakFrag,
    penthouseTeakGlassFrag: withGlass(penthouseTeakFrag),
    penthouseOakFrag,
    penthouseOakGlassFrag: withGlass(penthouseOakFrag),
    penthouseStonePrintFrag,
    penthouseStonePrintGlassFrag: withGlass(penthouseStonePrintFrag),
    penthouseTextileFrag,
    penthouseTextileGlassFrag: withGlass(penthouseTextileFrag),
    cinemaLensFrag,
    towerVert,
    towerFrag: towerFragBase,
    towerGlassFrag: withGlass(towerFragBase),
    streetsFrag: streetsFragBase,
    streetsGlassFrag: withGlass(streetsFragBase),
    bezelFrag: foldPenthouse("BEZEL", false),
    bezelGlassFrag: foldPenthouse("BEZEL", true),
    domeBakeFrag,
    domeBakeRgbFrag,
    domeRuntimeFrag,
    domeRuntimeGlassFrag: withGlass(domeRuntimeFrag),
  };
}

function buildShadersModule(): string {
  const eyeVert = glsl450ToEs3("eye.vert", "vert").replace(
    /gl_Position=vec4\(uv\*2\.-1\.,1\.,1\.\);/,
    "gl_Position=vec4(uv.x*2.-1.,1.-uv.y*2.,0.,1.);",
  );
  const worldVert = glsl450ToEs3("world.vert", "vert");
  const worldFrag = glsl450ToEs3("world.frag", "frag");
  const derived = deriveWorldVariants(worldVert, worldFrag);
  const swatch = swatchToTwoPassEs3();

  const map: Record<string, string> = {
    worldVert,
    worldFrag,
    ...derived,
    eyeVert,
    eyeFrag: glsl450ToEs3("eye.frag", "frag"),
    sheetVert: glsl450ToEs3("sheet.vert", "vert"),
    sheetFrag: glsl450ToEs3("sheet.frag", "frag"),
    modelVert: glsl450ToEs3("model.vert", "vert"),
    modelFrag: glsl450ToEs3("model.frag", "frag"),
    irisFrag: glsl450ToEs3("iris.frag", "frag"),
    glassFrag: computeToFragmentEs3("glass.comp"),
    lightingFrag: computeToFragmentEs3("lighting.comp"),
    environmentFrag: computeToFragmentEs3("environment.comp"),
    swatchReduceFrag: swatch.reduce,
    swatchBlurFrag: swatch.blur,
  };
  const lines = [
    "//! Generated by scripts/sync/rooms.ts from src/*.{vert,frag,glsl,comp}. Do not edit.",
    "",
  ];
  for (const [name, src] of Object.entries(map)) {
    lines.push(`export const ${name} = ${JSON.stringify(src)};`);
  }
  lines.push("");
  return lines.join("\n");
}

function readStamp(): { rooms?: string; shaders?: string } {
  if (!existsSync(STAMP)) return {};
  try {
    return JSON.parse(readFileSync(STAMP, "utf8"));
  } catch {
    return {};
  }
}

function allExist(files: string[]): boolean {
  return files.every((f) => existsSync(join(OUT, f)));
}

export async function sync(): Promise<void> {
  mkdirSync(OUT, { recursive: true });
  const prev = readStamp();
  const selfPath = "web/scripts/sync/rooms.ts";
  const roomsHash = hashFiles([...ROOM_SOURCES, selfPath]);
  const shadersHash = hashFiles([...SHADER_SOURCES, selfPath]);

  const needRooms = prev.rooms !== roomsHash || !allExist(ROOM_OUTPUTS);
  const needShaders = prev.shaders !== shadersHash || !allExist(SHADER_OUTPUTS);

  if (needRooms) {
    const proc = Bun.spawn(
      [
        "cargo",
        "test",
        "--bin",
        "veron",
        "environment::world::export::export_web_rooms",
        "--",
        "--ignored",
        "--exact",
        "--nocapture",
      ],
      {
        cwd: ROOT,
        env: { ...process.env, VERON_WEB_EXPORT_DIR: OUT },
        stdout: "inherit",
        stderr: "inherit",
      },
    );
    const code = await proc.exited;
    if (code !== 0) {
      throw new Error(`Room export failed with exit code ${code}`);
    }
  }

  if (needShaders) {
    writeFileSync(join(OUT, "shaders.ts"), buildShadersModule());
  }

  if (needRooms || needShaders) {
    writeFileSync(
      STAMP,
      JSON.stringify({ rooms: roomsHash, shaders: shadersHash }, null, 2) + "\n",
    );
  }
}
