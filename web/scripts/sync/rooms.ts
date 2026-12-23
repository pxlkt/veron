//! Exports room plans, Stillwater's mesh and GLSL ES 3.00 shaders from the
//! Rust source into web/generated. Skips work when inputs are unchanged.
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
  "src/environment/world/lake.rs",
  "src/environment/world/cabin.rs",
  "src/environment/world/file.rs",
  "src/environment/world/walk.rs",
  "src/environment/world/waves.rs",
  "src/environment/world/splash.rs",
  "src/environment/world/finish.rs",
  "worlds/wave-pool.json",
  "rooms/wave-pool/prints.json",
  "src/environment/world/export.rs",
  "src/environment/world/bake.rs",
];

const SHADER_SOURCES = [
  "src/room.vert",
  "src/room.frag",
  "src/room.glsl",
  "src/surface.glsl",
  "src/rates.glsl",
  "src/ripples.glsl",
  "src/worlds.glsl",
  "src/waves.glsl",
  "src/water.glsl",
  "src/water.vert",
  "src/water.frag",
  "src/splash.glsl",
  "src/drops.vert",
  "src/drops.frag",
  "src/model.vert",
  "src/model.frag",
  "src/room-light.comp",
  "src/room-way.comp",
  "src/room-round.comp",
  "src/lake.vert",
  "src/eye.vert",
  "src/eye.frag",
  "src/environment.glsl",
  "src/glow.glsl",
  "src/sheet.vert",
  "src/sheet.frag",
  "src/figure.vert",
  "src/figure.frag",
  "src/iris.frag",
  "src/glass.comp",
  "src/lighting.comp",
  "src/environment.comp",
  "src/swatch.comp",
  "src/drained.glsl",
  "src/valley.glsl",
  "src/deck.glsl",
  "src/lake.glsl",
  "src/lake.frag",
  "src/environment/valley.rs",
  "src/heavens.comp",
  "src/aurora.comp",
  "src/mirror.comp",
];

const ROOM_OUTPUTS = ["worlds.json", "lake.bin", "items.bin"];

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
    "precision highp sampler2DArray;",
  ].join("\n");
  return `${header}\n${code.trimStart()}`;
}

/**
 * Transforms a Vulkan GLSL 450 2D image-writing compute kernel into a
 * fullscreen GLSL ES 3.00 fragment shader.
 */
export function computeToFragmentEs3(file: string, alter = (source: string) => source): string {
  let code = alter(readFileSync(join(SRC, file), "utf8"));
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
    "precision highp sampler2DArray;",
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
 * Stillwater is drawn by veron's own shaders. Water, the flames and what is
 * beyond them get a program each, in which nothing else is left to choose.
 * The deck is lit at its vertices, of which there are far fewer than pixels.
 */
function lakeShaders(): { times: number[][]; made: number[]; shaders: Record<string, string> } {
  const lakeVert = glsl450ToEs3("lake.vert", "vert").replace(
    must("layout(location=2) in vec2 surface;"),
    "layout(location=2) in vec2 aPacked;\n#define surface vec2(round(aPacked.x*255.),aPacked.y)",
  );
  const nearVert = lakeVert
    .replace(must("out vec3 at;"), "out vec3 at;\nout vec3 given;\nout vec3 givenBehind;")
    .replace(
      must("uniform Params p;"),
      `uniform Params p;\nuniform sampler2D aurora;\n${inlineIncludes('#include "valley.glsl"\n#include "deck.glsl"')}`,
    )
    .replace(must(/\}\s*$/), "    given=lighted(at,n);\n    givenBehind=lighted(at,-n);\n}");
  // All rooms share one stack of materials here, in which they are elsewhere.
  const valley = readFileSync(join(SRC, "environment/valley.rs"), "utf8").match(/const MADE: \[u8; \d+\] = \[([\d, ]+)\];/);
  if (!valley) throw new Error("valley.rs: what the deck is made of was not found");
  const made = valley[1]!.split(",").map(Number);
  const all = glsl450ToEs3("lake.frag", "frag").replace(must(/const int DECK=0,[^;]*;/), (line) =>
    line.replace(/=(\d+)/g, (_, i: string) => `=${made[Number(i)]!}`),
  );
  const only = (name: string) =>
    all.replace(must("flat in int material;"), `const int material=${name};`);
  const numbers = readFileSync(join(SRC, "lake.glsl"), "utf8");
  const number = (name: string) => {
    const found = numbers.match(new RegExp(`\\b${name}=(\\d+)`));
    if (!found) throw new Error(`lake.glsl: ${name} was not found`);
    return found[1]!;
  };
  const shaders: Record<string, string> = {
    lakeVert,
    lakeNearVert: nearVert,
    lakeNearFrag: all
      .replace(must("in vec3 relative;"), "in vec3 relative;\nin vec3 given;\nin vec3 givenBehind;")
      .replace(must("vec3 lit=lighted(at,N);"), "vec3 lit=dot(n,v)>0.?givenBehind:given;")
      .replace(must("if(material==DOME)return scenery(v);"), "")
      .replace(must("if(material==WATER)return water(at);"), "")
      .replace(must("if(material==FLAME)return coals(normalize(n));"), ""),
    lakeFlameFrag: only(number("FLAME")),
    lakeWaterFrag: only(number("WATER")),
    lakeBeyondFrag: only(number("DOME")),
    lakeFireFrag: glsl450ToEs3("fire.frag", "frag"),
    heavensFrag: computeToFragmentEs3("heavens.comp"),
    // The aurora is blended over what is there. Its noise is as strong once
    // that is done.
    auroraFrag: computeToFragmentEs3("aurora.comp", (source) =>
      source
        .replace(must("layout(binding=1) uniform sampler2D previous;"), "")
        .replace(must(/vec3 old=textureLod\(previous[^;]*;/), "")
        .replace(must("vec4(mix(old,next,p.fresh)+grain/255.,1.)"), "vec4(next+grain/255./p.fresh,p.fresh)"),
    ),
    mirrorFrag: computeToFragmentEs3("mirror.comp"),
  };

  // What depends on the time of day alone is worked out once a frame, not in
  // every pixel: three colors each, by day, at sunset and by night.
  const times: number[][] = [];
  const timed = (code: string) => {
    const at = times.findIndex((t) => t.join() === numbersIn(code).join());
    return `uTimes[${at >= 0 ? at : times.push(numbersIn(code)) - 1}]`;
  };
  const numbersIn = (code: string) =>
    [...code.matchAll(/vec3\(([^)]*)\)/g)].flatMap((color) => {
      const parts = color[1]!.split(",").map(Number);
      return parts.length === 1 ? [parts[0]!, parts[0]!, parts[0]!] : parts;
    });
  const color = /vec3\([\d.,\s]*\)/.source;
  const literal = new RegExp(`\\btimed\\(\\s*${color}\\s*,\\s*${color}\\s*,\\s*${color}\\s*\\)`, "g");
  const phase = timed("vec3(1.,0.,0.),vec3(0.,1.,0.),vec3(0.,0.,1.)");
  for (const name of Object.keys(shaders)) {
    if (!shaders[name]!.includes("vec3 timed(")) continue;
    shaders[name] = shaders[name]!
      .replace(must(/vec3 timed\([^}]*\}/), "")
      .replace(must(/float day\(\)\{[^}]*\}/), `float day(){return ${phase}.x;}`)
      .replace(must(/float dusk\(\)\{[^}]*\}/), `float dusk(){return ${phase}.y;}`)
      .replace(must(/float night\(\)\{[^}]*\}/), `float night(){return ${phase}.z;}`)
      .replace(literal, timed);
    if (/\btimed\(/.test(shaders[name]!)) throw new Error(`${name}: a time of day is not three colors`);
  }
  for (const name of Object.keys(shaders)) {
    if (!shaders[name]!.includes("uTimes[")) continue;
    shaders[name] = shaders[name]!.replace(must("uniform Params p;"), `uniform Params p;\nuniform vec3 uTimes[${times.length}];`);
  }
  return { times, made, shaders };
}

export function buildShadersModule(): string {
  const eyeVert = glsl450ToEs3("eye.vert", "vert").replace(
    must(/gl_Position=vec4\(uv\*2\.-1\.,1\.,1\.\);/),
    "gl_Position=vec4(uv.x*2.-1.,1.-uv.y*2.,0.,1.);",
  );
  const swatch = swatchToTwoPassEs3();
  const lake = lakeShaders();

  // The browser says which room it is as it compiles these.
  const inRoom = (code: string) => code.replace(must(/layout\(constant_id=0\) const int ROOM=0;\n/), "");
  const map: Record<string, string> = {
    roomVert: inRoom(glsl450ToEs3("room.vert", "vert")),
    roomFrag: inRoom(glsl450ToEs3("room.frag", "frag")),
    waterVert: inRoom(glsl450ToEs3("water.vert", "vert")),
    waterFrag: inRoom(glsl450ToEs3("water.frag", "frag")),
    dropsVert: inRoom(glsl450ToEs3("drops.vert", "vert")),
    dropsFrag: inRoom(glsl450ToEs3("drops.frag", "frag")),
    // What is worn of a room's has its colors at its corners here.
    modelVert: glsl450ToEs3("model.vert", "vert")
      .replace(must("in vec2 texcoord;"), "in vec4 texcoord;")
      .replace(must("out vec2 uv;"), "out vec4 uv;"),
    modelFrag: glsl450ToEs3("model.frag", "frag")
      .replace(must("in vec2 uv;"), "in vec4 uv;")
      .replace(must("uniform sampler2D skin;"), "")
      .replace(must("texture(skin,uv).rgb"), "uv.rgb"),
    roomLightFrag: computeToFragmentEs3("room-light.comp"),
    roomWayFrag: computeToFragmentEs3("room-way.comp"),
    roomRoundFrag: computeToFragmentEs3("room-round.comp"),
    ...lake.shaders,
    eyeVert,
    eyeFrag: glsl450ToEs3("eye.frag", "frag"),
    sheetVert: glsl450ToEs3("sheet.vert", "vert"),
    sheetFrag: glsl450ToEs3("sheet.frag", "frag"),
    figureVert: glsl450ToEs3("figure.vert", "vert"),
    figureFrag: glsl450ToEs3("figure.frag", "frag"),
    irisFrag: glsl450ToEs3("iris.frag", "frag"),
    glassFrag: computeToFragmentEs3("glass.comp"),
    lightingFrag: computeToFragmentEs3("lighting.comp"),
    environmentFrag: computeToFragmentEs3("environment.comp"),
    drainedFrag: [
      "#version 300 es",
      "precision highp float;",
      "uniform sampler2D picture;",
      "uniform ivec2 corner;",
      "uniform float much;",
      "out vec4 color;",
      readFileSync(join(ROOT, "src/drained.glsl"), "utf8"),
      "void main(){color=texelFetch(picture,ivec2(gl_FragCoord.xy)-corner,0);color.rgb=drained(color.rgb,much);}",
      "",
    ].join("\n"),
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
  lines.push(`export const lakeTimes = ${JSON.stringify(lake.times)};`);
  lines.push(`export const lakeMade = ${JSON.stringify(lake.made)};`, "");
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
    for (const name of ["lake.bin", "items.bin"]) {
      const mesh = join(OUT, name);
      writeFileSync(mesh, Bun.gzipSync(readFileSync(mesh), { level: 9 }));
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
