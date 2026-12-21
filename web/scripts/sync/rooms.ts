//! Exports room plans, room meshes and GLSL ES 3.00 shaders from the Rust
//! source into web/generated. Skips work when inputs are unchanged.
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
  // Strip layout(binding=N) on samplers.
  code = code.replace(/layout\s*\(\s*binding\s*=\s*\d+\s*\)\s*/g, "");
  if (stage === "vert") {
    // Keep layout(location=N) on vertex `in`, strip on `out`.
    code = code.replace(
      /layout\s*\(\s*location\s*=\s*\d+\s*\)\s*((?:flat\s+|smooth\s+|centroid\s+)*out\b)/g,
      "$1",
    );
    code = code.replace(/\bgl_VertexIndex\b/g, "gl_VertexID");
  } else {
    // Keep layout(location=N) on fragment `out`, strip on `in`.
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
  // Convert `imageStore(target, coord, expr);` to `uTargetColor = expr;`
  code = code.replace(
    /\bimageStore\s*\(\s*\w+\s*,\s*[^,]+\s*,([\s\S]*?)\)\s*;/g,
    (_, expr: string) => `uTargetColor = (${expr.trim()});`,
  );
  // Strict GLSL ES 3.00 requires unsigned literals when comparing uint fields.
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

  // Extract inner 16-tap loop body from before barrier.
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

  // Transform post-barrier section to sample from `tiles` texture.
  let blurBody = after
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

function buildShadersModule(): string {
  const eyeVert = glsl450ToEs3("eye.vert", "vert").replace(
    /gl_Position=vec4\(uv\*2\.-1\.,1\.,1\.\);/,
    // WebGL2 NDC has +Y up; keep uv.y = 0 at the top of the frame.
    "gl_Position=vec4(uv.x*2.-1.,1.-uv.y*2.,0.,1.);",
  );
  const swatch = swatchToTwoPassEs3();
  const map: Record<string, string> = {
    worldVert: glsl450ToEs3("world.vert", "vert"),
    worldFrag: glsl450ToEs3("world.frag", "frag"),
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
