//! Film screen texture, 32x18 irradiance swatch (src/swatch.comp) and
//! 1024x512 glass backdrop panorama (src/environment.comp, src/lighting.comp).
import type { Environment, Screen, Sky } from "../contract.ts";
import {
  environmentFrag,
  lightingFrag,
  swatchBlurFrag,
  swatchReduceFrag,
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
import { WORLDS } from "./worlds.ts";

const UPDATE_INTERVAL_MS = 32;
const PANO_W = 1024;
const PANO_H = 512;

export function envIndex(e: Environment): number {
  switch (e) {
    case "Sclimmer": return 0;
    case "Undertow": return 1;
    case "Orrery": return 2;
    case "Lanterns": return 3;
    case "Black": return 4;
    case "Passthrough": return 5;
  }
}

export function envAnimated(e: Environment): boolean {
  return e !== "Black" && e !== "Passthrough";
}

export function skyDark(sky: Sky): boolean {
  const darkEnv = !envAnimated(sky.environment);
  const darkPrev = sky.fade >= 1 || !envAnimated(sky.previous);
  return darkEnv && darkPrev && sky.glow === null;
}

interface SwatchUniforms {
  reducePicture: WebGLUniformLocation | null;
  blurTiles: WebGLUniformLocation | null;
  blurTargetSize: WebGLUniformLocation | null;
}

interface EnvUniforms {
  targetSize: WebGLUniformLocation | null;
  seconds: WebGLUniformLocation | null;
  scene: WebGLUniformLocation | null;
  thumbnail: WebGLUniformLocation | null;
}

interface LightingUniforms {
  targetSize: WebGLUniformLocation | null;
  scene: WebGLUniformLocation | null;
  previous: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
  shade: WebGLUniformLocation | null;
  fade: WebGLUniformLocation | null;
  glow: WebGLUniformLocation | null;
  room: WebGLUniformLocation | null;
  center: WebGLUniformLocation | null;
  extent: WebGLUniformLocation | null;
  timeOfDay: WebGLUniformLocation | null;
}

interface SavedSkyState {
  env: Environment;
  prev: Environment;
  fade: number;
  shade: number;
  immersion: number;
  timeOfDay: number;
  glowAmount: number;
  glowCx: number;
  glowCy: number;
  glowEx: number;
  glowEy: number;
  hasGlow: boolean;
}

export class BackdropPipeline {
  private readonly gl: WebGL2RenderingContext;
  private readonly emptyVao: WebGLVertexArrayObject;

  // Screen picture texture (uploaded directly from HTMLVideoElement / HTMLCanvasElement).
  readonly screenTex: WebGLTexture;
  private screenWidth = 1;
  private screenHeight = 1;
  private screenAllocated = true;
  private hasScreenPicture = false;
  private lastVideoEl: HTMLVideoElement | null = null;
  private videoFrameDirty = true;
  private videoFrameReady = false;
  private videoFrameHandle = 0;
  private lastVideoTime = -1;
  private lastCanvasEl: HTMLCanvasElement | null = null;
  private lastFrame: VideoFrame | null = null;
  private canvasAlwaysUpload = true;

  // 2-pass swatch (16x12 intermediate -> 32x18 RGBA8).
  private readonly swatchReduceProg: WebGLProgram;
  private readonly swatchBlurProg: WebGLProgram;
  private readonly swatchU: SwatchUniforms;
  private readonly tilesRt: RenderTarget2D;
  readonly filmRt: RenderTarget2D;
  private lastSwatchMs = -Infinity;
  private swatchDirty = true;
  private filmHasContent = false;

  // Panorama & lighting for glass blur.
  private readonly envProg: WebGLProgram;
  private readonly envU: EnvUniforms;
  private readonly lightingProg: WebGLProgram;
  private readonly lightingU: LightingUniforms;
  private currentPano: RenderTarget2D;
  private previousPano: RenderTarget2D;
  private litPano: RenderTarget2D;
  private litTiny: RenderTarget2D;
  private useTinyPano = false;
  private lastPanoMs = -Infinity;
  private lastPanoScreenGen = -1;
  private hasPano = false;
  private readonly lastSky: SavedSkyState = {
    env: "Black",
    prev: "Black",
    fade: 1,
    shade: 1,
    immersion: 0,
    timeOfDay: -1,
    glowAmount: 0,
    glowCx: 0,
    glowCy: 0,
    glowEx: 0,
    glowEy: 0,
    hasGlow: false,
  };

  generation = 0;
  screenGeneration = 0;

  constructor(
    gl: WebGL2RenderingContext,
    emptyVao: WebGLVertexArrayObject,
    caps: Caps,
  ) {
    this.gl = gl;
    this.emptyVao = emptyVao;

    // 1x1 black screen texture initially.
    this.screenTex = createTexture2D(gl, 1, 1, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR);
    gl.bindTexture(gl.TEXTURE_2D, this.screenTex);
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

    // Swatch programs & targets.
    this.swatchReduceProg = linkProgram(gl, FULLSCREEN_VERT, swatchReduceFrag, "swatch-reduce");
    this.swatchBlurProg = linkProgram(gl, FULLSCREEN_VERT, swatchBlurFrag, "swatch-blur");
    this.swatchU = {
      reducePicture: gl.getUniformLocation(this.swatchReduceProg, "picture"),
      blurTiles: gl.getUniformLocation(this.swatchBlurProg, "tiles"),
      blurTargetSize: gl.getUniformLocation(this.swatchBlurProg, "uTargetSize"),
    };
    const tilesFmt = caps.colorBufferHalfFloat ? gl.RGBA16F : gl.RGBA8;
    const tilesType = caps.colorBufferHalfFloat ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE;
    this.tilesRt = createRenderTarget2D(gl, 16, 12, tilesFmt, gl.RGBA, tilesType, gl.NEAREST);
    this.filmRt = createRenderTarget2D(gl, 32, 18, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR);
    // Clear film swatch to black initially.
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.filmRt.fbo);
    gl.viewport(0, 0, 32, 18);
    gl.clearColor(0, 0, 0, 1);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);

    // Panorama environment + lighting programs & targets.
    this.envProg = linkProgram(gl, FULLSCREEN_VERT, environmentFrag, "environment-pano");
    this.envU = {
      targetSize: gl.getUniformLocation(this.envProg, "uTargetSize"),
      seconds: gl.getUniformLocation(this.envProg, "pc.seconds"),
      scene: gl.getUniformLocation(this.envProg, "pc.scene"),
      thumbnail: gl.getUniformLocation(this.envProg, "pc.thumbnail"),
    };
    this.lightingProg = linkProgram(gl, FULLSCREEN_VERT, lightingFrag, "lighting-pano");
    this.lightingU = {
      targetSize: gl.getUniformLocation(this.lightingProg, "uTargetSize"),
      scene: gl.getUniformLocation(this.lightingProg, "scene"),
      previous: gl.getUniformLocation(this.lightingProg, "previous"),
      film: gl.getUniformLocation(this.lightingProg, "film"),
      shade: gl.getUniformLocation(this.lightingProg, "p.shade"),
      fade: gl.getUniformLocation(this.lightingProg, "p.fade"),
      glow: gl.getUniformLocation(this.lightingProg, "p.glow"),
      room: gl.getUniformLocation(this.lightingProg, "p.room"),
      center: gl.getUniformLocation(this.lightingProg, "p.center"),
      extent: gl.getUniformLocation(this.lightingProg, "p.extent"),
      timeOfDay: gl.getUniformLocation(this.lightingProg, "p.timeOfDay"),
    };
    this.currentPano = createRenderTarget2D(gl, PANO_W, PANO_H);
    this.previousPano = createRenderTarget2D(gl, PANO_W, PANO_H);
    this.litPano = createRenderTarget2D(gl, PANO_W, PANO_H);
    // Exact 1x1 lighting output used while fully inside a room (constant tint).
    this.litTiny = createRenderTarget2D(gl, 1, 1);
  }

  get skyTexture(): WebGLTexture {
    return this.useTinyPano ? this.litTiny.texture : this.litPano.texture;
  }

  get hasPicture(): boolean {
    return this.hasScreenPicture;
  }

  /** Forces swatch & panorama to refresh immediately (for deterministic parity captures). */
  invalidate(): void {
    this.swatchDirty = true;
    this.lastSwatchMs = -Infinity;
    this.lastPanoMs = -Infinity;
    this.hasPano = false;
    this.videoFrameDirty = true;
  }

  /** Controls whether an unchanged HTMLCanvasElement re-uploads every frame. */
  setStaticCanvasMode(staticMode: boolean): void {
    this.canvasAlwaysUpload = !staticMode;
  }

  private detachVideoCallback(): void {
    if (this.lastVideoEl && this.videoFrameHandle !== 0) {
      const v = this.lastVideoEl as HTMLVideoElement & {
        cancelVideoFrameCallback?: (id: number) => void;
      };
      v.cancelVideoFrameCallback?.(this.videoFrameHandle);
    }
    this.lastVideoEl = null;
    this.videoFrameHandle = 0;
  }

  private watchVideo(video: HTMLVideoElement): void {
    if (this.lastVideoEl === video) return;
    this.detachVideoCallback();
    this.lastVideoEl = video;
    this.videoFrameDirty = true;
    this.videoFrameReady = video.readyState >= 3 || video.currentTime > 0;
    this.lastVideoTime = -1;
    const v = video as HTMLVideoElement & {
      requestVideoFrameCallback?: (cb: () => void) => number;
    };
    if (typeof v.requestVideoFrameCallback === "function") {
      const onFrame = () => {
        this.videoFrameReady = true;
        this.videoFrameDirty = true;
        if (this.lastVideoEl === video) {
          this.videoFrameHandle = v.requestVideoFrameCallback!(onFrame);
        }
      };
      this.videoFrameHandle = v.requestVideoFrameCallback(onFrame);
    }
  }

  /** Uploads `screen.picture` when changed and updates the 32x18 film swatch at <=30 Hz. */
  updateFilm(screen: Screen | null, nowMs: number, forceSwatch = false): void {
    const gl = this.gl;
    const pic = screen?.picture ?? null;
    if (!pic) {
      this.detachVideoCallback();
      this.lastCanvasEl = null;
      this.lastFrame = null;
      this.hasScreenPicture = false;
      if (this.filmHasContent) {
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.filmRt.fbo);
        gl.viewport(0, 0, 32, 18);
        gl.clearColor(0, 0, 0, 1);
        gl.clear(gl.COLOR_BUFFER_BIT);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        this.filmHasContent = false;
        this.screenGeneration++;
      }
      return;
    }

    let uploaded = false;
    if (typeof VideoFrame !== "undefined" && pic instanceof VideoFrame) {
      this.detachVideoCallback();
      this.lastCanvasEl = null;
      if (pic !== this.lastFrame && pic.displayWidth > 0) {
        this.uploadImageSource(pic, pic.displayWidth, pic.displayHeight, false);
        uploaded = true;
      }
      this.lastFrame = pic;
      this.hasScreenPicture = true;
    } else if (typeof HTMLVideoElement !== "undefined" && pic instanceof HTMLVideoElement) {
      this.lastCanvasEl = null;
      this.watchVideo(pic);
      const w = pic.videoWidth;
      const h = pic.videoHeight;
      if (pic.readyState >= 2 && w > 0 && h > 0) {
        if (pic.readyState >= 3 || pic.currentTime > 0) {
          this.videoFrameReady = true;
        }
        const hasRvfc =
          typeof (pic as unknown as { requestVideoFrameCallback?: unknown })
            .requestVideoFrameCallback === "function";
        const sizeChanged = w !== this.screenWidth || h !== this.screenHeight;
        // If Chrome hasn't decoded a real frame yet (readyState === 2, no rVFC yet),
        // keep retrying so we never latch black on an empty initial upload.
        const shouldUpload =
          sizeChanged ||
          !this.videoFrameReady ||
          (hasRvfc
            ? this.videoFrameDirty
            : this.videoFrameDirty || pic.currentTime !== this.lastVideoTime);
        if (shouldUpload) {
          this.uploadImageSource(pic, w, h, false);
          if (this.videoFrameReady) {
            this.videoFrameDirty = false;
          }
          this.lastVideoTime = pic.currentTime;
          uploaded = true;
        }
        this.hasScreenPicture = true;
      } else {
        this.hasScreenPicture = false;
      }
    } else {
      this.detachVideoCallback();
      const canvas = pic as HTMLCanvasElement;
      const w = canvas.width;
      const h = canvas.height;
      if (w > 0 && h > 0) {
        const changed =
          this.lastCanvasEl !== canvas ||
          w !== this.screenWidth ||
          h !== this.screenHeight ||
          this.canvasAlwaysUpload ||
          forceSwatch;
        if (changed) {
          this.uploadImageSource(canvas, w, h, false);
          this.lastCanvasEl = canvas;
          uploaded = true;
        }
        this.hasScreenPicture = true;
      } else {
        this.hasScreenPicture = false;
      }
    }

    if (uploaded) {
      this.swatchDirty = true;
      this.screenGeneration++;
    }

    if (
      this.hasScreenPicture &&
      (forceSwatch || (this.swatchDirty && nowMs - this.lastSwatchMs >= UPDATE_INTERVAL_MS))
    ) {
      this.runSwatch();
      this.swatchDirty = false;
      this.lastSwatchMs = nowMs;
      this.filmHasContent = true;
    }
  }

  private uploadImageSource(
    source: HTMLVideoElement | HTMLCanvasElement | VideoFrame,
    width: number,
    height: number,
    premultiply: boolean,
  ): void {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.screenTex);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, premultiply ? 1 : 0);
    // Explicitly allocate (width x height) texture storage before texSubImage2D.
    // If Chrome has no video frame ready on the first upload, texImage2D(source)
    // can leave the texture 0x0 and break all later texSubImage2D calls; explicit
    // null allocation guarantees valid storage and handles dynamic size changes.
    if (!this.screenAllocated || width !== this.screenWidth || height !== this.screenHeight) {
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      this.screenWidth = width;
      this.screenHeight = height;
      this.screenAllocated = true;
    }
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, source);
    gl.bindTexture(gl.TEXTURE_2D, null);
  }

  private runSwatch(): void {
    const gl = this.gl;
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.emptyVao);

    // Pass 1: 16x12 stratified reduction
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.tilesRt.fbo);
    gl.viewport(0, 0, 16, 12);
    gl.useProgram(this.swatchReduceProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.screenTex);
    gl.uniform1i(this.swatchU.reducePicture, 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // Pass 2: 32x18 Gaussian field
    gl.bindFramebuffer(gl.FRAMEBUFFER, this.filmRt.fbo);
    gl.viewport(0, 0, 32, 18);
    gl.useProgram(this.swatchBlurProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this.tilesRt.texture);
    gl.uniform1i(this.swatchU.blurTiles, 0);
    gl.uniform2i(this.swatchU.blurTargetSize, 32, 18);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  /**
   * Updates the panorama lighting texture for glass surfaces (max 30 Hz).
   * When completely inside a room (`immersion >= 1`), `lighting.comp` evaluates
   * to a spatially constant tint so a 1x1 target produces identical results.
   */
  updatePanorama(sky: Sky, nowMs: number, force = false): boolean {
    const immersion = sky.room ? sky.room.amount : 0;
    const effectiveEnv: Environment = immersion >= 1 ? "Black" : sky.environment;
    const timeOfDay =
      sky.room && WORLDS[sky.room.world].hasDaylight ? sky.room.time : -1;
    const hasGlow = sky.glow !== null;
    const glowAmount = sky.glow ? sky.glow.amount : 0;
    const glowCx = sky.glow ? sky.glow.center[0] : 0;
    const glowCy = sky.glow ? sky.glow.center[1] : 0;
    const glowEx = sky.glow ? sky.glow.extent[0] : 0;
    const glowEy = sky.glow ? sky.glow.extent[1] : 0;

    const changedEnv =
      this.hasPano &&
      (this.lastSky.env !== sky.environment ||
        (this.lastSky.immersion >= 1) !== (immersion >= 1));

    if (!force && !changedEnv && this.hasPano && nowMs - this.lastPanoMs < UPDATE_INTERVAL_MS) {
      return false;
    }

    const still =
      !envAnimated(effectiveEnv) &&
      (!hasGlow || this.lastPanoScreenGen === this.screenGeneration);
    const differs =
      !this.hasPano ||
      this.lastSky.env !== sky.environment ||
      this.lastSky.prev !== sky.previous ||
      this.lastSky.fade !== sky.fade ||
      this.lastSky.shade !== sky.shade ||
      this.lastSky.immersion !== immersion ||
      this.lastSky.timeOfDay !== timeOfDay ||
      this.lastSky.hasGlow !== hasGlow ||
      this.lastSky.glowAmount !== glowAmount ||
      this.lastSky.glowCx !== glowCx ||
      this.lastSky.glowCy !== glowCy ||
      this.lastSky.glowEx !== glowEx ||
      this.lastSky.glowEy !== glowEy;

    if (!force && still && !differs) {
      return false;
    }

    const gl = this.gl;
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.bindVertexArray(this.emptyVao);

    if (immersion >= 1) {
      // Constant room tint across the whole panorama: 1x1 target is exact.
      this.useTinyPano = true;
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.litTiny.fbo);
      gl.viewport(0, 0, 1, 1);
      gl.useProgram(this.lightingProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.currentPano.texture);
      gl.uniform1i(this.lightingU.scene, 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, this.currentPano.texture);
      gl.uniform1i(this.lightingU.previous, 1);
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, this.filmRt.texture);
      gl.uniform1i(this.lightingU.film, 2);
      gl.uniform2i(this.lightingU.targetSize, 1, 1);
      gl.uniform1f(this.lightingU.shade, sky.shade);
      gl.uniform1f(this.lightingU.fade, sky.fade);
      gl.uniform1f(this.lightingU.glow, glowAmount);
      gl.uniform1f(this.lightingU.room, immersion);
      gl.uniform2f(this.lightingU.center, glowCx, glowCy);
      gl.uniform2f(this.lightingU.extent, glowEx, glowEy);
      gl.uniform1f(this.lightingU.timeOfDay, timeOfDay);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    } else {
      this.useTinyPano = false;
      if (changedEnv) {
        const tmp = this.previousPano;
        this.previousPano = this.currentPano;
        this.currentPano = tmp;
      }
      if (changedEnv || !this.hasPano || envAnimated(effectiveEnv)) {
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.currentPano.fbo);
        gl.viewport(0, 0, PANO_W, PANO_H);
        if (!envAnimated(effectiveEnv)) {
          gl.clearColor(0, 0, 0, 1);
          gl.clear(gl.COLOR_BUFFER_BIT);
        } else {
          gl.useProgram(this.envProg);
          gl.uniform2i(this.envU.targetSize, PANO_W, PANO_H);
          gl.uniform1f(this.envU.seconds, sky.seconds);
          gl.uniform1ui(this.envU.scene, envIndex(effectiveEnv));
          gl.uniform1ui(this.envU.thumbnail, 0);
          gl.drawArrays(gl.TRIANGLES, 0, 3);
        }
      }
      const prevTex =
        sky.fade < 1 ? this.previousPano.texture : this.currentPano.texture;
      gl.bindFramebuffer(gl.FRAMEBUFFER, this.litPano.fbo);
      gl.viewport(0, 0, PANO_W, PANO_H);
      gl.useProgram(this.lightingProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, this.currentPano.texture);
      gl.uniform1i(this.lightingU.scene, 0);
      gl.activeTexture(gl.TEXTURE1);
      gl.bindTexture(gl.TEXTURE_2D, prevTex);
      gl.uniform1i(this.lightingU.previous, 1);
      gl.activeTexture(gl.TEXTURE2);
      gl.bindTexture(gl.TEXTURE_2D, this.filmRt.texture);
      gl.uniform1i(this.lightingU.film, 2);
      gl.uniform2i(this.lightingU.targetSize, PANO_W, PANO_H);
      gl.uniform1f(this.lightingU.shade, sky.shade);
      gl.uniform1f(this.lightingU.fade, sky.fade);
      gl.uniform1f(this.lightingU.glow, glowAmount);
      gl.uniform1f(this.lightingU.room, immersion);
      gl.uniform2f(this.lightingU.center, glowCx, glowCy);
      gl.uniform2f(this.lightingU.extent, glowEx, glowEy);
      gl.uniform1f(this.lightingU.timeOfDay, timeOfDay);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }

    gl.bindVertexArray(null);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);

    this.lastSky.env = sky.environment;
    this.lastSky.prev = sky.previous;
    this.lastSky.fade = sky.fade;
    this.lastSky.shade = sky.shade;
    this.lastSky.immersion = immersion;
    this.lastSky.timeOfDay = timeOfDay;
    this.lastSky.hasGlow = hasGlow;
    this.lastSky.glowAmount = glowAmount;
    this.lastSky.glowCx = glowCx;
    this.lastSky.glowCy = glowCy;
    this.lastSky.glowEx = glowEx;
    this.lastSky.glowEy = glowEy;
    this.hasPano = true;
    this.lastPanoMs = nowMs;
    this.lastPanoScreenGen = this.screenGeneration;
    this.generation++;
    return true;
  }

  dispose(): void {
    const gl = this.gl;
    this.detachVideoCallback();
    gl.deleteTexture(this.screenTex);
    gl.deleteProgram(this.swatchReduceProg);
    gl.deleteProgram(this.swatchBlurProg);
    gl.deleteProgram(this.envProg);
    gl.deleteProgram(this.lightingProg);
    disposeRenderTarget2D(gl, this.tilesRt);
    disposeRenderTarget2D(gl, this.filmRt);
    disposeRenderTarget2D(gl, this.currentPano);
    disposeRenderTarget2D(gl, this.previousPano);
    disposeRenderTarget2D(gl, this.litPano);
    disposeRenderTarget2D(gl, this.litTiny);
  }
}
