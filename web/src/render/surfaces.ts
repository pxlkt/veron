//! Glass desktop surfaces: caches 2D canvas ink per `revision` and composites
//! veron's exact blur and hover highlight from src/glass.comp.
import type { Matrix, Screen, Sky, Surface } from "../contract.ts";
import { glassFrag } from "../../generated/shaders.ts";
import {
  type RenderTarget2D,
  FULLSCREEN_VERT,
  createRenderTarget2D,
  createTexture2D,
  disposeRenderTarget2D,
  linkProgram,
} from "./gl.ts";
import {
  PIXELS_PER_METER,
  copyMatrix,
  identityMatrix,
  matrixEquals,
  within,
} from "./math.ts";
import type { BackdropPipeline } from "./backdrop.ts";

interface GlassUniforms {
  targetSize: WebGLUniformLocation | null;
  ink: WebGLUniformLocation | null;
  sky: WebGLUniformLocation | null;
  client: WebGLUniformLocation | null;
  origin: WebGLUniformLocation | null;
  right: WebGLUniformLocation | null;
  up: WebGLUniformLocation | null;
  center: WebGLUniformLocation | null;
  xaxis: WebGLUniformLocation | null;
  yaxis: WebGLUniformLocation | null;
  normal: WebGLUniformLocation | null;
  button: WebGLUniformLocation | null;
}

interface SurfaceEntry {
  width: number;
  height: number;
  canvas: OffscreenCanvas | HTMLCanvasElement;
  ctx: OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D;
  inkTex: WebGLTexture;
  glassRt: RenderTarget2D;
  revision: string;
  // Last rendered glass parameters to skip redundant blur passes.
  backdropGen: number;
  screenGen: number;
  lastSeenFrame: number;
  pose: Matrix;
  skyFrame: Matrix;
  sizeW: number;
  sizeH: number;
  hasScreen: boolean;
  screenAlpha: number;
  screenPose: Matrix;
  screenW: number;
  screenH: number;
  hiAmount: number;
  hiRadius: number;
  hiX: number;
  hiY: number;
  hiW: number;
  hiH: number;
}

function makeCanvas(
  w: number,
  h: number,
): [
  OffscreenCanvas | HTMLCanvasElement,
  OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D,
] {
  if (typeof OffscreenCanvas !== "undefined") {
    const c = new OffscreenCanvas(w, h);
    const ctx = c.getContext("2d");
    if (ctx) return [c, ctx];
  }
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d");
  if (!ctx) throw new Error("Failed to acquire 2D canvas context for surface");
  return [c, ctx];
}

export class SurfaceManager {
  private readonly gl: WebGL2RenderingContext;
  private readonly emptyVao: WebGLVertexArrayObject;
  private readonly glassProg: WebGLProgram;
  private readonly u: GlassUniforms;
  private readonly entries = new Map<string, SurfaceEntry>();
  private readonly scratchMat = new Float32Array(12);
  private frameCounter = 0;

  constructor(gl: WebGL2RenderingContext, emptyVao: WebGLVertexArrayObject) {
    this.gl = gl;
    this.emptyVao = emptyVao;
    this.glassProg = linkProgram(gl, FULLSCREEN_VERT, glassFrag, "glass");
    this.u = {
      targetSize: gl.getUniformLocation(this.glassProg, "uTargetSize"),
      ink: gl.getUniformLocation(this.glassProg, "ink"),
      sky: gl.getUniformLocation(this.glassProg, "sky"),
      client: gl.getUniformLocation(this.glassProg, "client"),
      origin: gl.getUniformLocation(this.glassProg, "p.origin"),
      right: gl.getUniformLocation(this.glassProg, "p.right"),
      up: gl.getUniformLocation(this.glassProg, "p.up"),
      center: gl.getUniformLocation(this.glassProg, "p.center"),
      xaxis: gl.getUniformLocation(this.glassProg, "p.xaxis"),
      yaxis: gl.getUniformLocation(this.glassProg, "p.yaxis"),
      normal: gl.getUniformLocation(this.glassProg, "p.normal"),
      button: gl.getUniformLocation(this.glassProg, "p.button"),
    };
  }

  /** Updates ink and glass textures for all active surfaces. */
  update(
    surfaces: readonly Surface[],
    sky: Sky,
    screen: Screen | null,
    backdrop: BackdropPipeline,
    forceGlass = false,
  ): void {
    this.frameCounter++;
    const gl = this.gl;
    const hasScreen = Boolean(screen && screen.alpha > 0 && backdrop.hasPicture);
    const screenAlpha = hasScreen ? screen!.alpha : 0;
    const screenW = hasScreen ? screen!.place.size[0] : 1;
    const screenH = hasScreen ? screen!.place.size[1] : 1;

    let glassStateBound = false;

    for (let i = 0; i < surfaces.length; i++) {
      const s = surfaces[i]!;
      const sharp = PIXELS_PER_METER / (s.scale ?? 1);
      const w = Math.max(1, Math.round(s.place.size[0] * sharp));
      const h = Math.max(1, Math.round(s.place.size[1] * sharp));
      let entry = this.entries.get(s.key);
      let resized = false;
      if (!entry || entry.width !== w || entry.height !== h) {
        if (entry) this.disposeEntry(entry);
        const [canvas, ctx] = makeCanvas(w, h);
        const inkTex = createTexture2D(gl, w, h, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.NEAREST);
        const glassRt = createRenderTarget2D(gl, w, h, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR);
        entry = {
          width: w,
          height: h,
          canvas,
          ctx,
          inkTex,
          glassRt,
          revision: "\0__uninitialized__",
          backdropGen: -1,
          screenGen: -1,
          lastSeenFrame: this.frameCounter,
          pose: identityMatrix(),
          skyFrame: identityMatrix(),
          sizeW: -1,
          sizeH: -1,
          hasScreen: false,
          screenAlpha: -1,
          screenPose: identityMatrix(),
          screenW: -1,
          screenH: -1,
          hiAmount: -1,
          hiRadius: -1,
          hiX: 0,
          hiY: 0,
          hiW: 0,
          hiH: 0,
        };
        this.entries.set(s.key, entry);
        resized = true;
      }
      entry.lastSeenFrame = this.frameCounter;

      let inkDirty = resized || entry.revision !== s.revision;
      if (inkDirty) {
        entry.ctx.setTransform(1, 0, 0, 1, 0, 0);
        entry.ctx.clearRect(0, 0, w, h);
        s.draw(entry.ctx);
        gl.bindTexture(gl.TEXTURE_2D, entry.inkTex);
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
        // Cairo ARgb32 ink in veron is premultiplied; premultiply Canvas2D on upload.
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, entry.canvas);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        gl.bindTexture(gl.TEXTURE_2D, null);
        entry.revision = s.revision;
      }

      const hi = s.highlight;
      const hiAmount = hi ? hi.amount : 0;
      const hiRadius = hi ? hi.radius : 0;
      const hiX = hi ? hi.rect[0] : 0;
      const hiY = hi ? hi.rect[1] : 0;
      const hiW = hi ? hi.rect[2] : 0;
      const hiH = hi ? hi.rect[3] : 0;

      const screenChanged =
        entry.hasScreen !== hasScreen ||
        (hasScreen &&
          (entry.screenGen !== backdrop.screenGeneration ||
            entry.screenAlpha !== screenAlpha ||
            entry.screenW !== screenW ||
            entry.screenH !== screenH ||
            !matrixEquals(entry.screenPose, screen!.place.pose)));

      const glassDirty =
        forceGlass ||
        inkDirty ||
        entry.backdropGen !== backdrop.generation ||
        screenChanged ||
        entry.sizeW !== s.place.size[0] ||
        entry.sizeH !== s.place.size[1] ||
        entry.hiAmount !== hiAmount ||
        entry.hiRadius !== hiRadius ||
        entry.hiX !== hiX ||
        entry.hiY !== hiY ||
        entry.hiW !== hiW ||
        entry.hiH !== hiH ||
        !matrixEquals(entry.pose, s.place.pose) ||
        !matrixEquals(entry.skyFrame, sky.frame);

      if (!glassDirty || s.plain) continue;

      if (!glassStateBound) {
        gl.disable(gl.DEPTH_TEST);
        gl.disable(gl.BLEND);
        gl.disable(gl.CULL_FACE);
        gl.useProgram(this.glassProg);
        gl.bindVertexArray(this.emptyVao);
        glassStateBound = true;
      }

      // Compute surface pose in sky.frame (matching src/ui/glass.rs).
      within(s.place.pose, sky.frame, this.scratchMat);
      const sm = this.scratchMat;
      const sw = s.place.size[0];
      const sh = s.place.size[1];

      gl.bindFramebuffer(gl.FRAMEBUFFER, entry.glassRt.fbo);
      gl.viewport(0, 0, w, h);
      gl.uniform2i(this.u.targetSize, w, h);

      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, entry.inkTex);
      gl.uniform1i(this.u.ink, 0);

      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, backdrop.skyTexture);
      gl.uniform1i(this.u.sky, 1);

      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, hasScreen ? backdrop.screenTex : backdrop.skyTexture);
      gl.uniform1i(this.u.client, 2);

      gl.uniform4f(this.u.origin, sm[3]!, sm[7]!, sm[11]!, 0);
      gl.uniform4f(this.u.right, sm[0]! * sw, sm[4]! * sw, sm[8]! * sw, hiAmount);
      gl.uniform4f(this.u.up, sm[1]! * sh, sm[5]! * sh, sm[9]! * sh, hiRadius);
      gl.uniform4f(this.u.button, hiX, hiY, hiW, hiH);

      if (hasScreen) {
        within(screen!.place.pose, sky.frame, this.scratchMat);
        const invW = 1 / screenW;
        const invH = 1 / screenH;
        gl.uniform4f(this.u.center, sm[3]!, sm[7]!, sm[11]!, 0);
        gl.uniform4f(this.u.xaxis, sm[0]! * invW, sm[4]! * invW, sm[8]! * invW, 0);
        gl.uniform4f(this.u.yaxis, sm[1]! * invH, sm[5]! * invH, sm[9]! * invH, 0);
        gl.uniform4f(this.u.normal, sm[2]!, sm[6]!, sm[10]!, screenAlpha);
      } else {
        gl.uniform4f(this.u.center, 0, 0, 0, 0);
        gl.uniform4f(this.u.xaxis, 0, 0, 0, 0);
        gl.uniform4f(this.u.yaxis, 0, 0, 0, 0);
        gl.uniform4f(this.u.normal, 0, 0, 0, 0);
      }

      gl.drawArrays(gl.TRIANGLES, 0, 3);

      entry.backdropGen = backdrop.generation;
      entry.screenGen = backdrop.screenGeneration;
      entry.sizeW = sw;
      entry.sizeH = sh;
      copyMatrix(s.place.pose, entry.pose);
      copyMatrix(sky.frame, entry.skyFrame);
      entry.hasScreen = hasScreen;
      entry.screenAlpha = screenAlpha;
      if (hasScreen) {
        copyMatrix(screen!.place.pose, entry.screenPose);
        entry.screenW = screenW;
        entry.screenH = screenH;
      }
      entry.hiAmount = hiAmount;
      entry.hiRadius = hiRadius;
      entry.hiX = hiX;
      entry.hiY = hiY;
      entry.hiW = hiW;
      entry.hiH = hiH;
    }

    if (glassStateBound) {
      gl.bindVertexArray(null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    }

    // Reap stale surfaces that have disappeared for >120 frames (0 alloc in steady state).
    if ((this.frameCounter & 63) === 0 && this.entries.size > surfaces.length) {
      for (const [key, entry] of this.entries) {
        if (this.frameCounter - entry.lastSeenFrame > 120) {
          this.disposeEntry(entry);
          this.entries.delete(key);
        }
      }
    }
  }

  /** `plain` is its picture alone. */
  textureOf({ key, plain }: Surface): WebGLTexture | null {
    const entry = this.entries.get(key);
    return (plain ? entry?.inkTex : entry?.glassRt.texture) ?? null;
  }

  private disposeEntry(entry: SurfaceEntry): void {
    this.gl.deleteTexture(entry.inkTex);
    disposeRenderTarget2D(this.gl, entry.glassRt);
  }

  dispose(): void {
    for (const entry of this.entries.values()) {
      this.disposeEntry(entry);
    }
    this.entries.clear();
    this.gl.deleteProgram(this.glassProg);
  }
}
