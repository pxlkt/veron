//! Exports room plans, UV-packed `VRM3` meshes and GLSL ES 3.00 shaders from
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
  "src/figure.vert",
  "src/figure.frag",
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

/**
 * What a change to a shader rests on. Used in place of a pattern, it has to be
 * there: were it to go missing, the client would quietly keep to the old look.
 */
function must(pattern: string | RegExp) {
  return {
    [Symbol.replace](source: string, to: string | ((...found: string[]) => string)): string {
      const found = typeof pattern === "string" ? source.includes(pattern) : source.search(pattern) >= 0;
      if (!found) {
        throw new Error(
          `A shader in src/ changed where the browser's version alters it. ` +
            `Bring web/scripts/sync/rooms.ts up to date with it. Not found: ${pattern}`,
        );
      }
      return source.replace(pattern as RegExp, to as string);
    },
  };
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
  code = code.replace(/\(\s*std140\s*,\s*binding\s*=\s*\d+\s*\)/g, "(std140)");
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
  if (file === "glass.comp") {
    // Inside a room `sky` is one color. Where no tap reaches the window behind,
    // all of them would find that color, so one fetch does.
    code = code.replace(must(/vec3 sum=vec3\(0\.\);[\s\S]*?vec3 color=sum\/16\.;/), (taps) => {
      const reach = taps.match(/vec2 v=screen\+d\*vec2\(([\d.]+),([\d.]+)\);/);
      if (!reach) throw new Error("glass.comp: how far its taps reach was not found");
      return `vec3 color;
    vec2 reach=vec2(${reach[1]},${reach[2]});
    if(textureSize(sky,0).x==1 && (!behind || any(lessThan(screen,-reach)) || any(greaterThan(screen,1.+reach)))){
        color=texelFetch(sky,ivec2(0),0).rgb;
    }else{
        ${taps.replace("vec3 color=", "color=")}
    }`;
    });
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
    .replace(must(/\bgl_GlobalInvocationID\.xy\b/g), "gl_FragCoord.xy")
    .replace(must(/\bimageSize\s*\(\s*\w+\s*\)/g), "uTargetSize")
    .replace(must(/\btiles\[y\*16\+x\]/g), "texelFetch(tiles,ivec2(x,y),0).rgb")
    .replace(
      must(/\bimageStore\s*\(\s*\w+\s*,\s*[^,]+\s*,([\s\S]*?)\)\s*;/g),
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

  // Shared std140 UBO layout for all runtime room shaders (bound once per eye -> 0 uniform calls per draw!).
  const EYE_UBO_DECL = [
    "layout(std140) uniform EyeUbo {",
    "    vec4 uClip[4];",
    "    vec4 uParams;",
    "    vec4 uEye;",
    "    vec4 uHorizon;",
    "    vec4 uScreen;",
    "    vec4 uOrientation;",
    "    vec4 uLight;",
    "    vec4 uFogColor;",
    "    vec4 uTowerWall;",
    "    vec4 uTowerRefl;",
    "    vec4 uTowerBand;",
    "    vec4 uAsphalt;",
    "    vec4 uTile;",
    "    vec4 uBeaconColor;",
    "    vec4 uLedColor;",
    "};",
  ].join("\n");

  const useEyeUbo = (src: string): string =>
    src
      .replace(/struct Params\s*\{[^}]*\};\s*\n?/g, "")
      .replace(/uniform Params p;\s*\n?/g, "")
      .replace(/uniform vec3 u(?:HorizonRgb|FogColor|TowerWall|TowerRefl|TowerBand|Asphalt|Tile);\s*\n?/g, "")
      .replace(/\bp\.clip\b/g, "uClip")
      .replace(/\bp\.light\b/g, "uLight")
      .replace(/\bp\.screen\b/g, "uScreen")
      .replace(/\bp\.eye\b/g, "uEye")
      .replace(/\bp\.orientation\b/g, "uOrientation")
      .replace(/\buHorizonRgb\b/g, "uHorizon.rgb")
      .replace(/\buFogColor\b/g, "uFogColor.rgb")
      .replace(/\buTowerWall\b/g, "uTowerWall.rgb")
      .replace(/\buTowerRefl\b/g, "uTowerRefl.rgb")
      .replace(/\buTowerBand\b/g, "uTowerBand.rgb")
      .replace(/\buAsphalt\b/g, "uAsphalt.rgb")
      .replace(/\buTile\b/g, "uTile.rgb")
      .replace(must("precision highp float;\n"), `precision highp float;\n${EYE_UBO_DECL}\n`);

  // VRM3 vertex adapter for worldVert (unpacks normAux/meta into world.vert inputs).
  const vrm2WorldVertBake = worldVertEs3
    .replace(
      must(/layout\(location=1\)\s+in\s+vec3\s+normal;\s*\nlayout\(location=2\)\s+in\s+vec2\s+surface;/),
      [
        "layout(location=1) in vec4 normAux;",
        "layout(location=2) in vec2 atlasUv;",
        "layout(location=3) in vec2 filmUv;",
        "layout(location=4) in vec4 meta;",
      ].join("\n"),
    )
    .replace(
      must(/void main\(\)\{/),
      [
        "void main(){",
        "    vec3 normal = normAux.xyz;",
        "    vec2 surface = vec2(floor(meta.x * 255.0 + 0.5), normAux.w * 2.0);",
      ].join("\n"),
    );
  const vrm2WorldVert = useEyeUbo(vrm2WorldVertBake);

  // UV-space baker vertex shader: rasterizes each chart into its atlas rect,
  // with optional sub-texel jitter so border texel centers are never missed by
  // top-left rasterization tie-breaking.
  const bakeWorldVert = vrm2WorldVertBake
    .replace(
      must("uniform Params p;"),
      "uniform Params p;\nuniform vec2 uBakeJitter;",
    )
    .replace(
      must(/gl_Position=vec4\(dot\(p\.clip\[0\],v\),dot\(p\.clip\[1\],v\),dot\(p\.clip\[2\],v\),dot\(p\.clip\[3\],v\)\);/),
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
    .replace(must(/\/\/ --- penthouse\.glsl ---[\s\S]*?\/\/ --- end penthouse\.glsl ---/), "")
    .replace(must(/if\(material>=DOME\)\{[\s\S]*?\}/), "")
    .replace(must(quiltCarpetRe), "if(material==QUILT || material==CARPET){base=vec3(1.);}")
    .replace(must(plasterStarRe), "")
    .replace(
      must(/vec2 uv=\.5\+vec2\(\.36,-\.34\)\*local\*sqrt\(falloff\);[\s\S]*$/),
      [
        "float spillScalar = material==BLACK ? 0.0 : falloff*(.26+1.16*wrap)*finish.a;",
        "    color = vec4(lit*finish.a, 1.0 + spillScalar);",
        "}",
      ].join("\n"),
    );

  // --- 2. Penthouse smooth irradiance lightmap baker (1024x1024) ---
  // CHALK, LEAF, PRINT bake crisp albedo * lighting * ao into staticMap.rgb.
  // All patterned/view-dependent mats (TEAK, SLATS, OAK, STONE, textiles, bedding,
  // metal, clay, bronze) keep base=vec3(1.0) so staticMap.rgb holds pure smooth
  // irradiance while procedural/LUT albedo runs crisp at full display resolution.
  const deckContactAo = mustMatch(
    penthouseSrc,
    /if\(at\.y<-\.99\)\{[\s\S]*?\n        \}/,
    "penthouse.glsl deck contact AO",
  )[0].replace(must(/if\(p\.screen\.z<4\.\)ao\*=1\.-\.36\*shadow\*\(1\.-lamps\);/), "");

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
    .replace(must(/vec2 uv=\.5\+vec2\(\.41,-\.39\)\*local\*sqrt\(falloff\);\s*\n\s*vec3 spill=textureLod\(film,uv,0\.\)\.rgb\*falloff\*p\.light\.y;/), "float partMask=1.0;")
    .replace(must(/\bspill\*=/g), "partMask*=");

  const penthouseBakeBody = [
    "vec4 bakePenthouse(){",
    "    vec3 N=normalize(n);",
    "    float lamps=smoothstep(.25,1.75,p.light.w);",
    "    bool inside=at.z>4.02;",
    "    float ao=finish.a;",
    "    vec3 base=vec3(1.);",
    "    if(material==TEAK || material==SLATS){",
    `        ${deckContactAo}`,
    "    }",
    `    ${interiorContactAo}`,
    "    if(material==CHALK)base=vec3(.88,.845,.79);",
    "    if(material==LEAF)base=vec3(.16,.43,.24)*(.6+ao*.56);",
    `    ${lightingCore}`,
    `    ${spillPartCore}`,
    "    float spillScalar=falloff*(.29+wrap)*partMask*ao;",
    "    float a = p.light.y > 0.5 ? (1.0 + spillScalar) : (inside ? 2.0 : 1.0);",
    "    return vec4(lit*ao, a);",
    "}",
  ].join("\n");

  const bakePenthouseFrag = worldFragEs3
    .replace(
      must(/vec3 surfaceColor\(\)\{[\s\S]*?vec3 penthouse\(\)\{[\s\S]*?\n\}/),
      penthouseBakeBody,
    )
    .replace(must(/void main\(\)\{[\s\S]*$/), "void main(){color=bakePenthouse();}\n");

  // 128x128 R8 (16 KB) L1-resident Deck floor contact-shadow AO map (for night screen reflection).
  const deckAoBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uOut;",
    "void main(){",
    "    vec2 fuv = gl_FragCoord.xy / vec2(uTargetSize);",
    "    vec3 at = vec3(-7.0 + fuv.x * 14.0, -1.0, -5.0 + fuv.y * 9.0);",
    "    float ao = 1.0;",
    `    ${deckContactAo.replace(must(/^if\(at\.y<-\.99\)\{/), "").replace(must(/\}\s*$/), "")}`,
    "    uOut = vec4(ao, 0.0, 0.0, 1.0);",
    "}",
  ].join("\n");

  // 128x4096 R8 (512 KB) Deck TEAK floor grain LUT derived from src/penthouse.glsl.
  const teakGrainExpr = mustMatch(
    penthouseSrc,
    /float grain=noise2\([^;]+;/,
    "penthouse.glsl TEAK grain expr",
  )[0];
  const deckTeakBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uOut;",
    hashNoise.replace(must(matDeclsPenthouse), ""),
    "void main(){",
    "    vec2 fuv = gl_FragCoord.xy / vec2(uTargetSize);",
    "    vec2 q = vec2(-5.0 + fuv.x * 9.0, (-7.0 + fuv.y * 14.0) * 5.8);",
    `    ${teakGrainExpr}`,
    "    uOut = vec4(grain, 0.0, 0.0, 1.0);",
    "}",
  ].join("\n");

  // 128x4096 RG8 (1 MB) Penthouse OAK walnut tone + ring-warp LUT derived from src/penthouse.glsl.
  const walnutBody = walnutFn
    .replace(must("vec3 walnut(vec2 uv){"), "vec2 walnutFields(vec2 uv){")
    .replace(
      must(/float ring=[\s\S]*?\n\}/),
      "    float tone = 0.6 * curl + 0.4 * fiber;\n    float deltaRing = (grain - uv.y) * 93.0 + fiber;\n    return vec2(tone, (deltaRing + 0.6) * 0.25);\n}",
    );
  const walnutLutBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uOut;",
    hashNoise.replace(must(matDeclsPenthouse), ""),
    walnutBody,
    "void main(){",
    "    vec2 fuv = gl_FragCoord.xy / vec2(uTargetSize);",
    "    vec2 uv = vec2(-1.5 + fuv.x * 13.0, -7.5 + fuv.y * 26.0);",
    "    vec2 wf = walnutFields(uv);",
    "    uOut = vec4(wf, 0.0, 1.0);",
    "}",
  ].join("\n");

  // 512x512 RG16F (1 MB) Penthouse interior STONE marble tone + vein-warp LUT from src/penthouse.glsl.
  const marbleFieldsBody = marbleFn
    .replace(must("vec3 marble(vec2 uv){"), "vec2 marbleFields(vec2 uv){")
    .replace(
      must(/float line=uv\.y\*\.82-uv\.x\*\.53\+([^;]+);[\s\S]*?\n\}/),
      "    float warp = $1;\n    return vec2(0.64 * cloud + 0.36 * drift, warp);\n}",
    );
  const marbleFieldBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform ivec2 uTargetSize;",
    "layout(location=0) out vec4 uOut;",
    hashNoise.replace(must(matDeclsPenthouse), ""),
    marbleFieldsBody,
    "void main(){",
    "    vec2 fuv = gl_FragCoord.xy / vec2(uTargetSize);",
    "    vec2 uv = vec2(-8.5 + fuv.x * 19.0, 3.0 + fuv.y * 10.0);",
    "    vec2 mf = marbleFields(uv);",
    "    uOut = vec4(mf, 0.0, 1.0);",
    "}",
  ].join("\n");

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
    EYE_UBO_DECL,
    "uniform sampler2D uStaticMap;",
    "uniform sampler2D uFilm;",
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
    `        ${plasterStarBlock.replace(must("lit+="), "starLit+=")}`,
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
  // Hardware-bilinear R8 hash tables replace 32-ALU noise2() with 1 L2-cached fetch:
  // uHashMain  (1024x512 R8, 512 KB): integer domain [-512..511] x [-146..365]
  // uHashStrip (64x2048  R8, 128 KB): integer domain [-16..47]   x [-620..1427]
  const hashBakeFrag = [
    "#version 300 es",
    "precision highp float;",
    "uniform vec2 uOrigin;",
    "layout(location=0) out vec4 uOut;",
    hashNoise.replace(must(matDeclsPenthouse), ""),
    "void main(){",
    "    vec2 cell = floor(gl_FragCoord.xy) + uOrigin;",
    "    uOut = vec4(hash(cell), 0.0, 0.0, 1.0);",
    "}",
  ].join("\n");

  const hashOnly = hashNoise.slice(
    hashNoise.indexOf("float hash("),
    hashNoise.indexOf("float noise2("),
  );
  const noise2MainHelper = [
    "uniform sampler2D uHashMain;",
    "float noise2(vec2 v){",
    "    vec2 a = floor(v), f = fract(v);",
    "    f = f * f * (3.0 - 2.0 * f);",
    "    return textureLod(uHashMain, (a + f + vec2(512.5, 144.5)) * vec2(1.0 / 1024.0, 1.0 / 512.0), 0.0).r;",
    "}",
  ].join("\n");

  const glassDoorTail = [
    "#ifdef GLASS_DOOR",
    "    if ((at.z - 4.0) * (uEye.z - 4.0) < 0.0) {",
    "        vec3 Vg = normalize(at - uEye.xyz);",
    "        vec3 pane = uEye.xyz + Vg * ((4.0 - uEye.z) / Vg.z);",
    "        if (abs(pane.x) <= 7.0 && pane.y >= -1.0 && pane.y <= 2.44) {",
    "            vec3 refl = uHorizon.rgb * 0.36;",
    "            if (Vg.z > 0.0 && uParams.z < 4.0) {",
    "                vec2 hit = pane.xy + Vg.xy * ((pane.z - uParams.z) / Vg.z);",
    "                vec2 guv = (hit - uScreen.xy) / vec2(uScreen.w, uOrientation.w);",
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
    EYE_UBO_DECL,
    "uniform sampler2D uStaticMap;",
    "uniform sampler2D uFilm;",
    matDeclsPenthouse,
  ].join("\n");

  const withGlass = (src: string) =>
    src.replace(must("#version 300 es\n"), "#version 300 es\n#define GLASS_DOOR\n");

  // 4a. DECK FLOOR (uDeckTeak grain LUT + exact analytic plank seams + sun shadow + uDeckAo reflection).
  const deckSunShadow = mustMatch(
    penthouseSrc,
    /float reach=at\.z\+4\.8;[\s\S]*?1\.-smoothstep\(3\.,4\.,reach\)\);/,
    "penthouse.glsl deck sun shadow",
  )[0];
  const teakPlankTail = mustMatch(
    penthouseSrc,
    /base=vec3\(\.68,\.46,\.29\)[\s\S]*?fwidth\(q\.y\)\)\);/,
    "penthouse.glsl TEAK plank color & seam",
  )[0];
  const penthouseDeckFloorFrag = [
    penthouseHeader,
    "uniform sampler2D uDeckAo;",
    "uniform sampler2D uDeckTeak;",
    hashOnly,
    "void main(){",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec2 q = vec2(at.z, at.x * 5.8);",
    "    float board = floor(q.y);",
    "    float line = abs(fract(q.y) - 0.5);",
    "    float grain = textureLod(uDeckTeak, vec2((at.z + 5.0) * (1.0 / 9.0), (at.x + 7.0) * (1.0 / 14.0)), 0.0).r;",
    "    vec3 base;",
    `    ${teakPlankTail}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    "    if (uParams.z < 4.0) {",
    "        float lamps = uHorizon.w;",
    `        ${deckSunShadow}`,
    "        float sunVis = 1.0 - 0.36 * shadow * (1.0 - lamps);",
    "        if (uParams.w > 0.0 && lamps > 0.0) {",
    "            vec3 rel = at - uScreen.xyz;",
    "            vec3 locEye = uEye.xyz - uScreen.xyz;",
    "            vec3 r = reflect(rel - locEye, vec3(0.0, 1.0, 0.0));",
    "            if (r.z < -0.001 && rel.z > 0.0) {",
    "                vec2 ruv = (rel.xy - r.xy * rel.z / r.z) / vec2(uScreen.w, uOrientation.w);",
    "                float shine = 1.0 - smoothstep(0.65, 1.48, max(abs(ruv.x), abs(ruv.y)));",
    "                if (shine > 0.0) {",
    "                    float ao = textureLod(uDeckAo, vec2((at.x + 7.0) * (1.0 / 14.0), (at.z + 5.0) * (1.0 / 9.0)), 0.0).r;",
    "                    lit += textureLod(uFilm, clamp(0.5 + ruv * vec2(0.5, -0.5), 0.0, 1.0), 0.0).rgb * (shine * lamps * 0.38 * uParams.w * ao);",
    "                }",
    "            }",
    "        }",
    "        lit *= sunVis;",
    "    }",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4b. Non-floor TEAK & SLATS (exact single-source procedural planks/slats).
  const teakSlatsBlock = mustMatch(
    penthouseSrc,
    /vec2 q=material==TEAK[\s\S]*?fwidth\(q\.y\)\)\);/,
    "penthouse.glsl TEAK/SLATS block",
  )[0];
  const penthouseTeakWoodFrag = [
    penthouseHeader,
    hashNoise.replace(must(matDeclsPenthouse), ""),
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base;",
    `    ${teakSlatsBlock}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4c. OAK floor & OAK walls/furniture (uWalnutLut 1-fetch + exact analytic rings & board seams).
  const oakBoardBlock = mustMatch(
    penthouseSrc,
    /float board=uv\.y\*4\.;[\s\S]*?fwidth\(board\)\)\);/,
    "penthouse.glsl OAK floor boards",
  )[0];
  const oakFloorStripExpr = mustMatch(
    penthouseSrc,
    /lit\+=vec3\(\.47,\.245,\.094\)[^;]+;/,
    "penthouse.glsl OAK floor warm strip",
  )[0];

  const penthouseOakFloorFrag = [
    penthouseHeader,
    "uniform sampler2D uWalnutLut;",
    hashOnly,
    "void main(){",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec2 uv = at.zx;",
    "    vec2 wl = textureLod(uWalnutLut, (uv - vec2(-1.5, -7.5)) * vec2(1.0 / 13.0, 1.0 / 26.0), 0.0).rg;",
    "    float ring = uv.y * 93.0 + (wl.g * 4.0 - 0.6);",
    "    float fleck = (1.0 - smoothstep(0.12, 0.48, fwidth(ring))) * sin(ring * 6.28);",
    "    vec3 base = mix(vec3(0.305, 0.15, 0.083), vec3(0.61, 0.394, 0.232), wl.r) * (0.98 + 0.074 * fleck);",
    `    ${oakBoardBlock}`,
    "    vec3 lit = base * irr;",
    "    float lamps = uHorizon.w;",
    "    if (lamps > 0.0) {",
    `        ${oakFloorStripExpr.replace(must("lit+="), "lit+=vAo*")}`,
    "    }",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthouseOakFrag = [
    penthouseHeader,
    "uniform sampler2D uWalnutLut;",
    "void main(){",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec2 uv = abs(N.y) > 0.5 ? at.zx : vec2(at.y, at.x + at.z);",
    "    vec2 wl = textureLod(uWalnutLut, (uv - vec2(-1.5, -7.5)) * vec2(1.0 / 13.0, 1.0 / 26.0), 0.0).rg;",
    "    float ring = uv.y * 93.0 + (wl.g * 4.0 - 0.6);",
    "    float fleck = (1.0 - smoothstep(0.12, 0.48, fwidth(ring))) * sin(ring * 6.28);",
    "    vec3 base = mix(vec3(0.305, 0.15, 0.083), vec3(0.61, 0.394, 0.232), wl.r) * (0.98 + 0.074 * fleck);",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4d. STONE (interior uMarbleField 1-fetch + exact analytic veins/seams; exterior uHashMain).
  const marbleVeinTail = mustMatch(
    penthouseSrc,
    /float vein=abs\(fract\(line\*2\.\)-\.5\);[\s\S]*?return limestone\+[^;]+;/,
    "penthouse.glsl marble vein tail",
  )[0]
    .replace(must(".64*cloud+.36*drift"), "mf.r")
    .replace(must("return limestone+"), "base = limestone+");
  const extStoneExpr = mustMatch(
    penthouseSrc,
    /else if\(material==STONE\)base=([^;]+);/,
    "penthouse.glsl exterior STONE expr",
  )[1]!;
  const penthouseStoneFrag = [
    penthouseHeader,
    "uniform sampler2D uMarbleField;",
    noise2MainHelper,
    seamFn,
    "void main(){",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base;",
    "    if (at.z > 4.02) {",
    "        vec2 uv = vec2(at.x + at.y, at.z + 0.6 * at.y);",
    "        vec2 mf = textureLod(uMarbleField, (uv - vec2(-8.5, 3.0)) * vec2(1.0 / 19.0, 1.0 / 10.0), 0.0).rg;",
    "        float line = uv.y * 0.82 - uv.x * 0.53 + mf.g;",
    `        ${marbleVeinTail}`,
    "    } else {",
    `        base = ${extStoneExpr};`,
    "    }",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  // 4e. Split textiles into 5 low-VGPR shaders for high 2-CU wave occupancy:
  //   - penthouseExtTextileFrag: exterior Deck LINEN & JADE (no noise2, no textile()!)
  //   - penthouseTextileFrag:    interior LINEN, JADE, MIST (pure textile() weave, no seam!)
  //   - penthouseWoolFrag:       interior WOOL rug (WOOL diamonds + textile())
  //   - penthousePadFrag:        interior PAD headboard & sofa backs (PAD channels + textile())
  //   - penthouseBeddingFrag:    interior THROW, CUFF, PILLOW (no PAD VGPRs!)
  const linenSelvedgeBlock = mustMatch(
    penthouseSrc,
    /if\(!inside && material==LINEN && at\.y<-\.45\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl exterior LINEN selvedge",
  )[0];
  const extWeaveBlock = mustMatch(
    penthouseSrc,
    /vec2 weave=vec2\(at\.x,at\.y\+at\.z\)\*230\.;[\s\S]*?sin\(weave\.y\*6\.28\);/,
    "penthouse.glsl exterior textile weave",
  )[0];
  const woolBlock = mustMatch(
    penthouseSrc,
    /if\(material==WOOL\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl WOOL rug",
  )[0].replace(must(/^if\(material==WOOL\)\{/), "").replace(must(/\}\s*$/), "");
  const padBlock = mustMatch(
    penthouseSrc,
    /if\(material==PAD\)\{[\s\S]*?\n    \}/,
    "penthouse.glsl PAD channels",
  )[0].replace(must(/^if\(material==PAD\)\{/), "").replace(must(/\}\s*$/), "");
  // Exact algebraic fast path in textile(): when length(fwidth(at * 114)) >= 0.56,
  // detail is identically 0, so skip sqrt, smoothstep, and all 3 cos() calls.
  const textileFastWeave = (fnSrc: string) =>
    fnSrc.replace(
      must(/vec3 thread=at\*114\.;\s*\n\s*float detail=1\.-smoothstep\(\.14,\.56,length\(fwidth\(thread\)\)\);\s*\n\s*vec3 yarn=cos\(thread\*6\.28\);\s*\n\s*float nap=noise2\(\(at\.xz\+at\.y\*vec2\(\.73,-\.81\)\)\*31\.\);\s*\n\s*base\*=\.91\+\.16\*nap\+\.045\*detail\*dot\(N\*N,yarn\.yzx\*yarn\.zxy\);/),
      [
        "    float nap=noise2((at.xz+at.y*vec2(.73,-.81))*31.);",
        "    vec3 fw=fwidth(at);",
        "    float fw2=dot(fw,fw);",
        "    float weave=0.;",
        "    if(fw2<0.0000241305){",
        "        float detail=1.-smoothstep(.14,.56,114.*sqrt(fw2));",
        "        vec3 yarn=cos(at*(114.*6.28));",
        "        weave=.045*detail*dot(N*N,yarn.yzx*yarn.zxy);",
        "    }",
        "    base*=.91+.16*nap+weave;",
      ].join("\n"),
    );
  const textileCoreOnly = textileFastWeave(
    textileFn.slice(0, textileFn.indexOf("// Padded channels")) + "\n    return base;\n}",
  );
  const textileBeddingOnly = textileFastWeave(
    textileFn.slice(0, textileFn.indexOf("if(material==PAD){")) +
      textileFn.slice(textileFn.indexOf("if(material==THROW){")),
  );

  const penthouseExtTextileFrag = [
    penthouseHeader,
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    bool inside = false;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = material == LINEN ? vec3(0.90, 0.85, 0.76) : vec3(0.09, 0.49, 0.48);",
    `    ${linenSelvedgeBlock}`,
    `    ${extWeaveBlock}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthouseTextileFrag = [
    penthouseHeader,
    noise2MainHelper,
    textileCoreOnly.replace(
      must("vec3 textile(vec3 base,vec3 N,float rim){"),
      "vec3 textile(vec3 base,vec3 N,float rim,vec3 at){",
    ),
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec3 V = normalize(at - uEye.xyz);",
    "    float rim = 1.0 - abs(dot(N, V));",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = material == LINEN ? vec3(0.90, 0.85, 0.76) : (material == JADE ? vec3(0.09, 0.49, 0.48) : vec3(0.61, 0.67, 0.66));",
    "    base = textile(base, N, rim, at);",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthouseWoolFrag = [
    penthouseHeader,
    noise2MainHelper,
    seamFn,
    textileCoreOnly.replace(
      must("vec3 textile(vec3 base,vec3 N,float rim){"),
      "vec3 textile(vec3 base,vec3 N,float rim,vec3 at){",
    ),
    "void main(){",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec3 V = normalize(at - uEye.xyz);",
    "    float rim = 1.0 - abs(dot(N, V));",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base;",
    `    ${woolBlock}`,
    "    base = textile(base, N, rim, at);",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthousePadFrag = [
    penthouseHeader,
    noise2MainHelper,
    seamFn,
    textileCoreOnly.replace(
      must("vec3 textile(vec3 base,vec3 N,float rim){"),
      "vec3 textile(vec3 base,vec3 N,float rim,vec3 at){",
    ),
    "void main(){",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec3 V = normalize(at - uEye.xyz);",
    "    float rim = 1.0 - abs(dot(N, V));",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = textile(vec3(0.38, 0.51, 0.53), N, rim, at);",
    `    ${padBlock}`,
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthouseBeddingFrag = [
    penthouseHeader,
    noise2MainHelper,
    seamFn,
    textileBeddingOnly.replace(
      must("vec3 textile(vec3 base,vec3 N,float rim){"),
      "vec3 textile(vec3 base,vec3 N,float rim,vec3 at,int material){",
    ),
    "void main(){",
    "    int material = vMat;",
    "    vec3 at = vAt;",
    "    vec3 N = normalize(vN);",
    "    vec3 V = normalize(at - uEye.xyz);",
    "    float rim = 1.0 - abs(dot(N, V));",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = material == THROW ? vec3(0.075, 0.445, 0.453) : (material == CUFF ? vec3(0.79, 0.78, 0.7) : vec3(0.92, 0.87, 0.78));",
    "    base = textile(base, N, rim, at, material);",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

  const penthousePrintFrag = [
    penthouseHeader,
    noise2MainHelper,
    landscapeFn.replace(must("vec3 landscape(){"), "vec3 landscape(vec3 at){"),
    "void main(){",
    "    vec3 at = vAt;",
    "    vec4 st = texture(uStaticMap, vAtlasUv);",
    "    vec3 irr = st.rgb * st.rgb * 3.0;",
    "    float spS = st.a * st.a * 2.0 * uParams.x;",
    "    vec3 base = landscape(at);",
    "    vec3 lit = base * irr;",
    "    if (spS > 0.0) lit += textureLod(uFilm, vFilmUv, 0.0).rgb * (base + 0.43) * spS;",
    glassDoorTail,
    "}",
  ].join("\n");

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
    "out vec2 vQ;",
    "out vec3 vWallBase;",
    "out vec3 vWinColor;",
    "out float vSide;",
    "out float vFog;",
    "out float vRayY;",
    "flat out float vNotRoof;",
    "flat out float seed;",
    "void main(){",
    "    vec4 v = vec4(position, 1.0);",
    "    gl_Position = vec4(dot(p.clip[0], v), dot(p.clip[1], v), dot(p.clip[2], v), dot(p.clip[3], v));",
    "    at = position;",
    "    vec3 n = normalize(normAux.xyz);",
    "    vNotRoof = 1.0 - abs(n.y);",
    "    float style = (floor(atlasUv.x * 65535.0 + 0.5) * 65536.0 + floor(atlasUv.y * 65535.0 + 0.5)) / 4294967295.0;",
    "    seed = style;",
    "    float side = 0.57 + 0.25 * n.z - 0.18 * n.x;",
    "    vSide = side;",
    "    vQ = vec2(at.x + at.z, at.y) / vec2(1.7 + 1.2 * style, 3.1 + 0.8 * style);",
    "    vWallBase = uTowerWall * (0.46 + side * style) * mix(vec3(0.58, 0.82, 1.0), vec3(1.12, 0.99, 0.78), style);",
    "    float lamps = smoothstep(0.25, 1.75, p.light.w);",
    "    vWinColor = lamps * mix(vec3(1.0, 0.64, 0.29), vec3(0.50, 0.77, 1.0), step(0.66, style));",
    "    vFog = exp2(-length(at.xz) * 0.0034);",
    "    vRayY = normalize(at - p.eye.xyz).y;",
    "}",
  ].join("\n");

  const towerCityBody = cityFn
    .replace(must("vec3 city(vec3 ray,vec3 N,float lamps){"), "vec3 city(float rayY,float lamps){")
    .replace(
      must(/vec2 q=vec2\(at\.x\+at\.z,at\.y\)\/vec2\(1\.7\+1\.2\*style,3\.1\+\.8\*style\);/),
      "vec2 q=vQ;",
    )
    .replace(must(/float light=hash\(cell\+floor\(style\*900\.\)\);/), "")
    .replace(must(/\(1\.-abs\(N\.y\)\)/), "vNotRoof")
    .replace(must(/float side=[^;]+;/), "float side=vSide;")
    .replace(
      must(/vec3 wall=timed\([^;]+;\s*\n\s*vec3 reflection=timed\([^;]+;\s*\n\s*wall\*=mix\([^;]+;/),
      "vec3 wall=vWallBase;\n    vec3 reflection=uTowerRefl;",
    )
    .replace(must(/\bray\.y\b/g), "rayY")
    .replace(must(/timed\(vec3\(\.39,\.44,\.48\),vec3\(\.95,\.46,\.23\),vec3\(\.02\)\)/), "uTowerBand")
    .replace(
      must(/float occupied=mix\(\.21,step\(\.91,light\+\.26\*block\),detail\);\s*\n\s*wall\+=glass\*lamps\*occupied\*mix\(vec3\(1\.,\.64,\.29\),vec3\(\.50,\.77,1\.\),step\(\.66,style\)\)\*\(\.35\+\.62\*block\);/),
      "if(lamps>0.0){float light=hash(cell+floor(style*900.));float occupied=mix(.21,step(.91,light+.26*block),detail);wall+=glass*occupied*vWinColor*(.35+.62*block);}",
    )
    .replace(must(/float fog=exp2\(-length\(at\.xz\)\*\.0034\);/), "float fog=vFog;")
    .replace(must(/horizon\(\)\*\(\.72-\.23\*lamps\)/), "uFogColor");

  const towerFragBase = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "in vec2 vQ;",
    "in vec3 vWallBase;",
    "in vec3 vWinColor;",
    "in float vSide;",
    "in float vFog;",
    "in float vRayY;",
    "flat in float vNotRoof;",
    "flat in float seed;",
    "layout(location=0) out vec4 color;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "uniform sampler2D film;",
    "uniform vec3 uTowerRefl;",
    "uniform vec3 uTowerBand;",
    "uniform vec3 uFogColor;",
    "uniform vec3 uHorizonRgb;",
    hashNoise.replace(must(matDeclsPenthouse), ""),
    "vec3 horizon(){return uHorizonRgb;}",
    towerCityBody,
    "#ifdef GLASS_DOOR",
    glassFn.replace(must("surfaceColor()"), "city(vRayY,smoothstep(.25,1.75,p.light.w))"),
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=city(vRayY,smoothstep(.25,1.75,p.light.w));",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  const streetsBody = streetsFn
    .replace(must(/vec3 asphalt=timed\([^;]+;/), "vec3 asphalt=uAsphalt;")
    .replace(must(/vec3 tile=timed\([^;]+;/), "vec3 tile=uTile;")
    .replace(must(/horizon\(\)\*\(\.72-\.23\*lamps\)/), "uFogColor");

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
    hashNoise.replace(must(matDeclsPenthouse), ""),
    "vec3 horizon(){return uHorizonRgb;}",
    streetsBody,
    "#ifdef GLASS_DOOR",
    glassFn.replace(must("surfaceColor()"), "streets(smoothstep(.25,1.75,p.light.w))"),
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

  // Minimal constant-folded Bezel shader derived directly from src/penthouse.glsl.
  const bezelBody = mustMatch(
    penthouseSrc,
    /if\(material==BEZEL\)\{([\s\S]*?)\n    \}/,
    "penthouse.glsl BEZEL block",
  )[1]!;
  const bezelFragBase = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "in vec3 n;",
    "layout(location=0) out vec4 color;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "uniform sampler2D film;",
    "uniform vec3 uHorizonRgb;",
    "vec3 horizon(){return uHorizonRgb;}",
    "vec3 bezelColor(){",
    "    vec3 V=normalize(at-p.eye.xyz), N=normalize(n);",
    bezelBody,
    "}",
    "#ifdef GLASS_DOOR",
    glassFn.replace(must("surfaceColor()"), "bezelColor()"),
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=bezelColor();",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  // Cinema lens + rear projection booth fascia (exact from src/world.frag).
  const cinemaLensFrag = worldFragEs3
    .replace(must(/\/\/ --- penthouse\.glsl ---[\s\S]*?\/\/ --- end penthouse\.glsl ---/), "")
    .replace(must(/if\(material>=DOME\)\{[\s\S]*?\}/), "");

  // Per-vertex Gouraud pleated Cinema curtain shader derived directly from src/world.frag:
  // vertices are spaced 1.5 cm along every pleat, so evaluating lamp/cove/spill per vertex
  // cuts fragment cost to a 3-line film lookup (~10x faster, identical picture).
  const cinemaLampBlock = mustMatch(
    worldFragSrc,
    /vec3 lamp=[\s\S]*?vec3 lit=base\*\(house\+vec3\([^;]+;/,
    "world.frag cinema lamp/cove block",
  )[0];
  const cinemaCurtainVert = [
    "#version 300 es",
    "precision highp float;",
    "layout(location=0) in vec3 position;",
    "layout(location=1) in vec4 normAux;",
    "layout(location=3) in vec2 filmUv;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    paletteDecl,
    "out vec3 vStaticLit;",
    "out vec3 vSpillCoeff;",
    "out vec2 vFilmUv;",
    "void main(){",
    "    vec4 v = vec4(position, 1.0);",
    "    gl_Position = vec4(dot(p.clip[0], v), dot(p.clip[1], v), dot(p.clip[2], v), dot(p.clip[3], v));",
    "    vec3 at = position;",
    "    vec3 N = normalize(normAux.xyz);",
    "    float ao = normAux.w * 2.0;",
    "    vec3 base = palette[6];",
    `    ${cinemaLampBlock}`,
    "    vStaticLit = lit * ao * p.light.z;",
    "    vec3 rel = at - p.screen.xyz;",
    "    vec2 halfSize = vec2(p.screen.w, p.orientation.w);",
    "    vec2 local = clamp(rel.xy / halfSize, -1.0, 1.0);",
    "    vec3 delta = vec3(0.83 * halfSize * local, 0.0) - rel;",
    "    float d2 = dot(delta, delta);",
    "    float falloff = 1.0 / (1.0 + 0.075 * d2);",
    "    float wrap = max(0.0, 0.28 + 0.72 * dot(N, delta * inversesqrt(0.6 + d2)));",
    "    vec3 sheen = vec3(0.31 + 0.34 * max(N.y, 0.0));",
    "    vSpillCoeff = (base + sheen) * (falloff * (0.26 + 1.16 * wrap) * ao * p.light.y * p.light.z);",
    "    vFilmUv = filmUv;",
    "}",
  ].join("\n");

  const cinemaCurtainFrag = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 vStaticLit;",
    "in vec3 vSpillCoeff;",
    "in vec2 vFilmUv;",
    "uniform sampler2D film;",
    "layout(location=0) out vec4 color;",
    "void main(){",
    "    vec3 lit = vStaticLit + textureLod(film, vFilmUv, 0.0).rgb * vSpillCoeff;",
    "    color = vec4(clamp(lit, 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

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

  // Bake cloudMask (R), night nebula (G), and moon+stars (B) into skyMaskCube (1024x1024),
  // then bake final RGB sky into skyRgbCube (1024x1024 steady / 256x256 easing).
  const nightBake = nightBlock
    .replace(must(/sky\+=night\*band\*vec3\([^)]+\)\*nebula\*nebula;/), "nebVal = band * nebula * nebula;")
    .replace(must(/sky\+=night\*vec3\([^)]+\)\*([\s\S]*?);/), "moonStarVal = $1;");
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
    "    float moonStarVal = 0.0;",
    nightBake,
    `    ${cloudBlock}`,
    `    float cloudMask = ${cloudMaskExpr};`,
    "    uOut = vec4(cloudMask, clamp(nebVal * 0.5, 0.0, 1.0), clamp(moonStarVal * 0.5, 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

  const heavensFromMaskFn = heavensFn
    .replace(
      must("float h=max(ray.y,0.);"),
      "float h=max(ray.y,0.);\n    vec3 baked=texture(uSkyMaskCube,ray).rgb;",
    )
    .replace(
      must(/(vec3 sun=[\s\S]*?exp2\(-27\.\*d\)\);)/),
      "if(night<1.){\n    $1\n    }",
    )
    .replace(
      must(/if\(night>0\.\)\{[\s\S]*?\n    \}/),
      `if(night>0.){\n        sky+=night*(${nebColor}*(baked.g*2.0)+${starColor}*(baked.b*2.0));\n    }`,
    )
    .replace(must(cloudBlock), "")
    .replace(must(cloudMaskExpr), "baked.r");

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
    // The sun is brighter than white, and the glass door dims it: kept at half, in 10 bits.
    "    uOut = vec4(clamp(0.5 * heavens(ray), 0.0, 1.0), 1.0);",
    "}",
  ].join("\n");

  const domeGlassFn = glassFn.replace(must("surfaceColor()"), "2.*texture(uSkyRgbCube,normalize(at-p.eye.xyz)).rgb");

  // Runtime SkyDome: literally 1 cubemap fetch at day, sunset AND night!
  const domeRuntimeFrag = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "layout(location=0) out vec4 color;",
    "uniform samplerCube uSkyRgbCube;",
    "uniform sampler2D film;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    "#ifdef GLASS_DOOR",
    "uniform vec3 uHorizonRgb;",
    "vec3 horizon(){return uHorizonRgb;}",
    domeGlassFn,
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=2.*texture(uSkyRgbCube,normalize(at-p.eye.xyz)).rgb;",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  return {
    vrm2WorldVert,
    bakeWorldVert,
    bakeCinemaFrag,
    bakePenthouseFrag,
    hashBakeFrag,
    deckAoBakeFrag,
    deckTeakBakeFrag,
    walnutLutBakeFrag,
    marbleFieldBakeFrag,
    cinemaDetailFrag,
    cinemaCurtainVert: useEyeUbo(cinemaCurtainVert),
    cinemaCurtainFrag,
    penthouseDeckFloorFrag,
    penthouseDeckFloorGlassFrag: withGlass(penthouseDeckFloorFrag),
    penthouseTeakWoodFrag,
    penthouseTeakWoodGlassFrag: withGlass(penthouseTeakWoodFrag),
    penthouseOakFloorFrag,
    penthouseOakFloorGlassFrag: withGlass(penthouseOakFloorFrag),
    penthouseOakFrag,
    penthouseOakGlassFrag: withGlass(penthouseOakFrag),
    penthouseStoneFrag,
    penthouseStoneGlassFrag: withGlass(penthouseStoneFrag),
    penthouseExtTextileFrag,
    penthouseExtTextileGlassFrag: withGlass(penthouseExtTextileFrag),
    penthouseTextileFrag,
    penthouseTextileGlassFrag: withGlass(penthouseTextileFrag),
    penthouseWoolFrag,
    penthouseWoolGlassFrag: withGlass(penthouseWoolFrag),
    penthousePadFrag,
    penthousePadGlassFrag: withGlass(penthousePadFrag),
    penthouseBeddingFrag,
    penthouseBeddingGlassFrag: withGlass(penthouseBeddingFrag),
    penthousePrintFrag,
    penthousePrintGlassFrag: withGlass(penthousePrintFrag),
    cinemaLensFrag: useEyeUbo(cinemaLensFrag),
    towerVert: useEyeUbo(towerVert),
    towerFrag: useEyeUbo(towerFragBase),
    towerGlassFrag: useEyeUbo(withGlass(towerFragBase)),
    streetsFrag: useEyeUbo(streetsFragBase),
    streetsGlassFrag: useEyeUbo(withGlass(streetsFragBase)),
    bezelFrag: useEyeUbo(bezelFragBase),
    bezelGlassFrag: useEyeUbo(withGlass(bezelFragBase)),
    domeBakeFrag,
    domeBakeRgbFrag,
    domeRuntimeFrag: useEyeUbo(domeRuntimeFrag),
    domeRuntimeGlassFrag: useEyeUbo(withGlass(domeRuntimeFrag)),
  };
}

function buildShadersModule(): string {
  const eyeVert = glsl450ToEs3("eye.vert", "vert").replace(
    must(/gl_Position=vec4\(uv\*2\.-1\.,1\.,1\.\);/),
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
    figureVert: glsl450ToEs3("figure.vert", "vert"),
    figureFrag: glsl450ToEs3("figure.frag", "frag"),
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
