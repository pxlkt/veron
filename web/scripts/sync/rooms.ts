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
 * Derives specialized UV-bake and constant-folded material variants directly
 * from src/world.vert and src/world.frag (zero hand-copied shader math).
 */
function deriveWorldVariants(worldVertEs3: string, worldFragEs3: string) {
  // VRM2 vertex adapter for worldVert (unpacks normAux/meta into world.vert inputs).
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

  // UV-space baker vertex shader: rasterizes each chart into its atlas rect.
  const bakeWorldVert = vrm2WorldVert.replace(
    /gl_Position=vec4\(dot\(p\.clip\[0\],v\),dot\(p\.clip\[1\],v\),dot\(p\.clip\[2\],v\),dot\(p\.clip\[3\],v\)\);/,
    "gl_Position=vec4(atlasUv * 2.0 - 1.0, 0.0, 1.0);",
  );

  // Unclamped HDR fragment baker with view-independent eye (at + N => rim=0, no glass reflection).
  const stripForBake = (src: string): string =>
    src
      .replace(
        /vec4 shown\(vec3 c\)\{return vec4\(clamp\(c,0\.,1\.\),1\.\);\}/,
        "vec4 shown(vec3 c){return vec4(c,1.);}",
      )
      .replace(/\bp\.eye\.xyz\b/g, "(at+normalize(n))")
      .replace(
        /vec3 penthouse\(\)\{[\s\S]*?\n\}/,
        "vec3 penthouse(){return surfaceColor();}",
      )
      // Dynamic deck teak screen reflection is added per-pixel at runtime.
      .replace(
        /if\(material==TEAK && at\.y<-\.99 && p\.screen\.z<4\.\)\{[\s\S]*?\n    \}/,
        "",
      )
      // Dynamic interior bronze/clay specular gleam & rim are added at runtime.
      .replace(
        /if\(inside && \(material==BRONZE \|\| material==CLAY\)\)\{[\s\S]*?\n    \}/,
        "",
      )
      // Dynamic metal horizon fresnel is added at runtime.
      .replace(
        /if\(material==METAL\)lit\+=horizon\(\)\*\(\.08\+\.39\*rim\*rim\);/,
        "",
      );

  const bakeCinemaFrag = stripForBake(worldFragEs3)
    .replace(/\/\/ --- penthouse\.glsl ---[\s\S]*?\/\/ --- end penthouse\.glsl ---/, "")
    .replace(/if\(material>=DOME\)\{[\s\S]*?\}/, "");

  const bakePenthouseFrag = stripForBake(worldFragEs3).replace(
    /void main\(\)\{[\s\S]*$/,
    "void main(){color=vec4(penthouse()*p.light.z, at.z>4.02 ? 2.0 : 1.0);}\n",
  );

  // Constant-folded unbaked material shaders directly from src/world.frag / penthouse.glsl.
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

  // Static SkyDome cloud & nebula cubemap baker + fast runtime shader derived
  // directly from heavens() and penthouse() in src/penthouse.glsl.
  const penthouseSrc = readFileSync(join(SRC, "penthouse.glsl"), "utf8");
  const hashNoise = penthouseSrc.slice(0, penthouseSrc.indexOf("vec3 timed("));
  const timedHorizon = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 timed("),
    penthouseSrc.indexOf("vec3 heavens("),
  );
  const heavensFn = penthouseSrc.slice(
    penthouseSrc.indexOf("vec3 heavens(vec3 ray){"),
    penthouseSrc.indexOf("\nvec3 city("),
  );
  const nightBlock = heavensFn.match(/if\(night>0\.\)\{([\s\S]*?)\n    \}/)?.[1];
  const cloudBlock = heavensFn.match(/vec2 q=[\s\S]*?float cloud=[^;]+;/)?.[0];
  const cloudMaskExpr = heavensFn.match(/smoothstep\([^)]+cloud\)\*smoothstep\([^)]+h\)/)?.[0];
  const glassFn = penthouseSrc.slice(penthouseSrc.indexOf("vec3 penthouse(){"));
  if (!nightBlock || !cloudBlock || !cloudMaskExpr) {
    throw new Error("Could not extract night/cloud expressions from src/penthouse.glsl");
  }
  // Bake static cloudMask (R), night nebula+moon+stars RGB? Better: night terms are
  // only two fixed tints (nebula * vec3(.113,.091,.19) + moonStars * vec3(.72,.84,1.)),
  // so R=cloudMask, G=nebula*0.5, B=moonStars*0.5 reproduces heavens() with 0 noise/hash!
  const nightBake = nightBlock
    .replace(/sky\+=night\*band\*vec3\([^)]+\)\*nebula\*nebula;/, "nebVal = band * nebula * nebula;")
    .replace(/sky\+=night\*vec3\([^)]+\)\*([\s\S]*?);/, "moonStarVal = $1;");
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

  const nebColor = heavensFn.match(/band\*(vec3\([^)]+\))\*nebula/)?.[1];
  const starColor = heavensFn.match(/sky\+=night\*(vec3\([^)]+\))\*\(\(\.88/)?.[1];
  if (!nebColor || !starColor) {
    throw new Error("Could not extract night tint colors from src/penthouse.glsl");
  }
  const heavensRuntimeFn = heavensFn
    .replace(
      "float h=max(ray.y,0.);",
      "float h=max(ray.y,0.);\n    vec3 baked=texture(uSkyCube,ray).rgb;",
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

  const domeGlassFn = glassFn
    .replace("surfaceColor()", "heavens(normalize(at-p.eye.xyz))");

  const domeRuntimeFrag = [
    "#version 300 es",
    "precision highp float;",
    "in vec3 at;",
    "layout(location=0) out vec4 color;",
    "uniform samplerCube uSkyCube;",
    "uniform sampler2D film;",
    "struct Params { vec4 clip[4]; vec4 light; vec4 screen; vec4 eye; vec4 orientation; };",
    "uniform Params p;",
    hashNoise,
    timedHorizon,
    heavensRuntimeFn,
    "#ifdef GLASS_DOOR",
    domeGlassFn,
    "#endif",
    "void main(){",
    "    #ifdef GLASS_DOOR",
    "    vec3 c=penthouse();",
    "    #else",
    "    vec3 c=heavens(normalize(at-p.eye.xyz));",
    "    #endif",
    "    color=vec4(clamp(c*p.light.z,0.,1.),1.);",
    "}",
  ].join("\n");

  return {
    vrm2WorldVert,
    bakeWorldVert,
    bakeCinemaFrag,
    bakePenthouseFrag,
    cinemaLensFrag,
    towerFrag: foldPenthouse("TOWER", false),
    towerGlassFrag: foldPenthouse("TOWER", true),
    streetsFrag: foldPenthouse("STREETS", false),
    streetsGlassFrag: foldPenthouse("STREETS", true),
    bezelFrag: foldPenthouse("BEZEL", false),
    bezelGlassFrag: foldPenthouse("BEZEL", true),
    domeBakeFrag,
    domeRuntimeFrag,
    domeRuntimeGlassFrag: domeRuntimeFrag.replace(
      "#version 300 es\n",
      "#version 300 es\n#define GLASS_DOOR\n",
    ),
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
