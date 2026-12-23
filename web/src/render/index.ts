//! Veron's WebGL2 / WebXR renderer.
import { type Finder, type Frame, type Matrix, PAGE_VIEW, type Placement, type Renderer, type Surface, type World } from "../contract.ts";
import {
  drainedFrag,
  eyeFrag,
  eyeVert,
  sheetFrag,
  sheetVert,
} from "../../generated/shaders.ts";
import { BackdropPipeline, envIndex, skyDark } from "./backdrop.ts";
import {
  type Caps,
  type EyeTarget,
  FULLSCREEN_VERT,
  createEyeTarget,
  type RenderTarget2D,
  createRenderTarget2D,
  createTexture2D,
  disposeEyeTarget,
  disposeRenderTarget2D,
  linkProgram,
  queryCaps,
} from "./gl.ts";
import { Figures } from "./figures.ts";
import {
  type Fov,
  BEAM_WIDTH,
  STEP,
  TIP,
  TIP_LIFT,
  beamMatrix,
  clipMatrix,
  distToOrigin,
  identityMatrix,
  tipMatrix,
  within,
} from "./math.ts";
import { HallRenderer } from "./hall.ts";
import { LakeRenderer } from "./lake.ts";
import { ItemRenderer } from "./items.ts";
import { Materials } from "./materials.ts";
import { copies } from "../ui/environment.ts";
import { SurfaceManager } from "./surfaces.ts";
import { WORLDS } from "./worlds.ts";
import { type XrEyeView, XrSessionManager } from "./xr.ts";

export interface StereoEyeSpec {
  pose: Matrix;
  fov: Fov;
}

/** Extended renderer surface for parity checks and benchmarking. */
export interface VeronRenderer extends Renderer {
  readonly gl: WebGL2RenderingContext;
  readonly caps: Caps;
  /** Draws one eye with exact Veron tangents `[l, r, t, b]` into the canvas target. */
  renderView(frame: Frame, pose: Matrix, fov: Fov, forceBackdrop?: boolean): void;
  /** Draws a stereo pair into dedicated 4x MSAA eye targets (for benchmarking). */
  renderStereo(
    frame: Frame,
    left: StereoEyeSpec,
    right: StereoEyeSpec,
    eyeWidth: number,
    eyeHeight: number,
    samples?: number,
    forceBackdrop?: boolean,
  ): void;
  /** Reads RGBA8 pixels of the last `renderView` call (top-to-bottom row order). */
  readPixels(out?: Uint8Array): Uint8Array;
  setStaticCanvasMode(staticMode: boolean): void;
  /** Draws the rooms as for a small GPU, or not, whatever the time between frames
   *  says. */
  setSmallGpu(small: boolean): void;
}

interface EyeUniforms {
  right: WebGLUniformLocation | null;
  up: WebGLUniformLocation | null;
  forward: WebGLUniformLocation | null;
  tangents: WebGLUniformLocation | null;
  seconds: WebGLUniformLocation | null;
  scene: WebGLUniformLocation | null;
  previous: WebGLUniformLocation | null;
  fade: WebGLUniformLocation | null;
  shade: WebGLUniformLocation | null;
  glow: WebGLUniformLocation | null;
  center: WebGLUniformLocation | null;
  extent: WebGLUniformLocation | null;
  film: WebGLUniformLocation | null;
}

interface SheetUniforms {
  clip: WebGLUniformLocation | null;
  shape: WebGLUniformLocation | null;
  look: WebGLUniformLocation | null;
  picture: WebGLUniformLocation | null;
}


interface SortSlot {
  surface: Surface | null;
  /** A place where a picture of the renderer's own is: of us, or what the camera
   *  sees. */
  picture: { place: Placement; alpha: number; tex: WebGLTexture } | null;
  isScreen: boolean;
  dist: number;
  order: number;
}

const emptySlot = (): SortSlot => ({
  surface: null,
  picture: null,
  isScreen: false,
  dist: 0,
  order: 0,
});

const SHEET_STRIP_VERTS = 66;
/** The picture on the camera's window is this large, and new so many times a
 *  second. */
const FINDER = [640, 360] as const;
const FINDS = 30;

export function createRenderer(canvas: HTMLCanvasElement): VeronRenderer {
  const ctx = canvas.getContext("webgl2", {
    antialias: false,
    depth: true,
    stencil: false,
    alpha: false,
    powerPreference: "high-performance",
    preserveDrawingBuffer: false,
  });
  if (!ctx) {
    throw new Error("WebGL2 context unavailable");
  }
  const gl: WebGL2RenderingContext = ctx;

  const caps = queryCaps(gl);
  const reversedZ = caps.clipControl !== null;

  const emptyVao = gl.createVertexArray()!;
  const blankTex = createTexture2D(gl, 1, 1, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.NEAREST);
  gl.bindTexture(gl.TEXTURE_2D, blankTex);
  gl.texSubImage2D(
    gl.TEXTURE_2D,
    0,
    0,
    0,
    1,
    1,
    gl.RGBA,
    gl.UNSIGNED_BYTE,
    new Uint8Array([255, 255, 255, 255]),
  );
  gl.bindTexture(gl.TEXTURE_2D, null);

  const sheetVertSrc = reversedZ
    ? sheetVert
    : sheetVert.replace(
        "gl_Position.z*=1.+p.look.y;",
        "gl_Position.z-=p.look.y*0.04;",
      );

  const eyeProg = linkProgram(gl, eyeVert, eyeFrag, "eye");
  const sheetProg = linkProgram(gl, sheetVertSrc, sheetFrag, "sheet");

  const eyeU: EyeUniforms = {
    right: gl.getUniformLocation(eyeProg, "p.right"),
    up: gl.getUniformLocation(eyeProg, "p.up"),
    forward: gl.getUniformLocation(eyeProg, "p.forward"),
    tangents: gl.getUniformLocation(eyeProg, "p.tangents"),
    seconds: gl.getUniformLocation(eyeProg, "p.seconds"),
    scene: gl.getUniformLocation(eyeProg, "p.scene"),
    previous: gl.getUniformLocation(eyeProg, "p.previous"),
    fade: gl.getUniformLocation(eyeProg, "p.fade"),
    shade: gl.getUniformLocation(eyeProg, "p.shade"),
    glow: gl.getUniformLocation(eyeProg, "p.glow"),
    center: gl.getUniformLocation(eyeProg, "p.center"),
    extent: gl.getUniformLocation(eyeProg, "p.extent"),
    film: gl.getUniformLocation(eyeProg, "film"),
  };

  const sheetU: SheetUniforms = {
    clip: gl.getUniformLocation(sheetProg, "p.clip[0]"),
    shape: gl.getUniformLocation(sheetProg, "p.shape"),
    look: gl.getUniformLocation(sheetProg, "p.look"),
    picture: gl.getUniformLocation(sheetProg, "picture"),
  };

  const drainProg = linkProgram(gl, FULLSCREEN_VERT, drainedFrag, "drained");
  const drainU = {
    picture: gl.getUniformLocation(drainProg, "picture"),
    corner: gl.getUniformLocation(drainProg, "corner"),
    much: gl.getUniformLocation(drainProg, "much"),
  };

  const materials = new Materials(gl);
  const halls = new HallRenderer(gl, emptyVao, reversedZ, materials);
  const items = new ItemRenderer(gl, reversedZ);
  const lake = new LakeRenderer(gl, emptyVao, reversedZ, materials);
  const backdrop = new BackdropPipeline(gl, emptyVao, caps);
  const surfaces = new SurfaceManager(gl, emptyVao);
  const figures = new Figures(gl, caps, configureDepthState);

  let pageWidth = Math.max(1, canvas.width || 1280);
  let pageHeight = Math.max(1, canvas.height || 720);
  const pageSamples = Math.min(4, caps.maxSamples);
  const eyeDepthFormat = gl.DEPTH_COMPONENT24;
  let pageTarget: EyeTarget | null = null;
  // Single side-by-side stereo target (2*eyeWidth x eyeHeight, matching XRWebGLLayer):
  // 1 render pass + 1 resolve blit instead of 2 cuts ~0.6 ms on Radeon 610M.
  let stereoTarget: EyeTarget | null = null;
  let stereoSamples = 0;
  // What an eye is drawn to first while color drains from it.
  let drainTarget: EyeTarget | null = null;
  // What the camera sees, how that is drawn, and when it last was.
  let found: { target: EyeTarget; picture: RenderTarget2D; at: number } | null = null;

  // Pre-allocated scratch buffers (zero per-frame allocations).
  const scratchClip = new Float32Array(16);
  const scratchSeen = new Float32Array(12);
  const scratchBeamPose: Matrix = identityMatrix();
  const scratchTipPose: Matrix = identityMatrix();
  const pageFov: [number, number, number, number] = [-1, 1, 1, -1];
  const sortSlots: SortSlot[] = [];
  for (let i = 0; i < 64; i++) {
    sortSlots.push(emptySlot());
  }
  const invColorArr = [gl.COLOR_ATTACHMENT0];
  const invDepthArr = [gl.DEPTH_ATTACHMENT];

  function ensurePageTarget(): EyeTarget {
    if (
      !pageTarget ||
      pageTarget.width !== pageWidth ||
      pageTarget.height !== pageHeight
    ) {
      if (pageTarget) disposeEyeTarget(gl, pageTarget);
      pageTarget = createEyeTarget(gl, pageWidth, pageHeight, pageSamples, eyeDepthFormat);
    }
    return pageTarget;
  }

  function ensureStereoTarget(w: number, h: number, samples: number): EyeTarget {
    const s = Math.min(samples, caps.maxSamples);
    const totalW = w * 2;
    if (
      !stereoTarget ||
      stereoTarget.width !== totalW ||
      stereoTarget.height !== h ||
      stereoSamples !== s
    ) {
      if (stereoTarget) disposeEyeTarget(gl, stereoTarget);
      stereoTarget = createEyeTarget(gl, totalW, h, s, eyeDepthFormat);
      stereoSamples = s;
    }
    return stereoTarget;
  }

  function configureDepthState(): void {
    if (reversedZ) {
      caps.clipControl!.clipControlEXT(
        caps.clipControl!.LOWER_LEFT_EXT,
        caps.clipControl!.ZERO_TO_ONE_EXT,
      );
      gl.depthFunc(gl.GEQUAL);
      gl.clearDepth(0.0);
    } else {
      gl.depthFunc(gl.LEQUAL);
      gl.clearDepth(1.0);
    }
  }

  function drawSheet(
    viewPose: Matrix,
    fov: Fov,
    place: Placement,
    alpha: number,
    kind: number,
    nudge: number,
    tex: WebGLTexture,
    solid: boolean,
  ): void {
    clipMatrix(viewPose, fov, place.pose, reversedZ, scratchClip, scratchSeen);
    gl.depthMask(solid);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.uniform1i(sheetU.picture, 0);
    gl.uniform4fv(sheetU.clip, scratchClip);
    gl.uniform4f(sheetU.shape, place.size[0], place.size[1], place.curve, Math.min(alpha, 1));
    gl.uniform4f(sheetU.look, kind, nudge, 0, 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, SHEET_STRIP_VERTS);
  }

  function drawMediaHole(viewPose: Matrix, fov: Fov, place: Placement): void {
    clipMatrix(viewPose, fov, place.pose, reversedZ, scratchClip, scratchSeen);
    gl.depthMask(true);
    gl.blendFuncSeparate(gl.ZERO, gl.ZERO, gl.ZERO, gl.ZERO);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, blankTex);
    gl.uniform1i(sheetU.picture, 0);
    gl.uniform4fv(sheetU.clip, scratchClip);
    gl.uniform4f(sheetU.shape, place.size[0], place.size[1], place.curve, 1);
    gl.uniform4f(sheetU.look, 0, 0, 0, 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, SHEET_STRIP_VERTS);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  }

  function drawEye(
    frame: Frame,
    viewPose: Matrix,
    fov: Fov,
    vpX: number,
    vpY: number,
    vpW: number,
    vpH: number,
    mediaLayerActive: boolean,
    transparentClear: boolean,
    canInvalidateColor: boolean,
    skipClear = false,
  ): void {
    const sky = frame.sky;
    const room = sky.room;
    const amount = room ? room.amount : 0;
    const hasRoom = room !== null && (room.world === "Lake" ? lake.ready : halls.ready(room.world));

    gl.viewport(vpX, vpY, vpW, vpH);
    gl.scissor(vpX, vpY, vpW, vpH);
    gl.enable(gl.SCISSOR_TEST);
    configureDepthState();
    gl.depthMask(true);
    gl.colorMask(true, true, true, true);

    if (!skipClear) {
      // When a room is drawn, it covers 100% of pixels; skip color clear if allowed.
      if (hasRoom && canInvalidateColor && !transparentClear) {
        gl.invalidateFramebuffer(gl.FRAMEBUFFER, invColorArr);
        gl.clear(gl.DEPTH_BUFFER_BIT);
      } else {
        gl.clearColor(0, 0, 0, transparentClear ? 0 : 1);
        gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
      }
    }

    const screen = frame.screen;
    const screenInRoom = Boolean(room && room.amount > 0.5);
    const hasDrawScreen = Boolean(screen && screen.alpha > 0 && backdrop.hasPicture);
    // Opaque screen drawn FIRST before room lets HiZ reject 25-35% of hidden room pixels!
    const screenEarlyOpaque =
      hasRoom && screenInRoom && hasDrawScreen && amount >= 1 && screen!.alpha >= 0.999 && !mediaLayerActive;

    // Split depth range [0.0, 0.75] for room + room screen, [0.75, 1.0] for desktop
    // overlays so we NEVER need a second 4x MSAA depth clear while preserving D24 precision.
    const useDepthSplit = hasRoom && reversedZ;
    if (useDepthSplit) {
      gl.depthRange(0.0, 0.75);
    }

    // It is on in other places of some rooms too, none of which is a layer.
    const others = screenInRoom && hasDrawScreen ? copies(room!, screen!.place) : [];
    // 0. Early opaque film screen (writes depth first; nearer chairs/railings still win depth!).
    if (screenEarlyOpaque) {
      gl.enable(gl.DEPTH_TEST);
      gl.disable(gl.BLEND);
      gl.disable(gl.CULL_FACE);
      gl.useProgram(sheetProg);
      gl.bindVertexArray(emptyVao);
      for (const place of [screen!.place, ...others])
        drawSheet(viewPose, fov, place, 1, 0, 0, backdrop.screenTex, true);
      gl.bindVertexArray(null);
    }

    // 1. The room itself.
    if (hasRoom) {
      // The cabin first at the lake: it hides much of that from whoever is in it.
      const film = backdrop.filmRt.texture;
      if (halls.ready(room.world)) halls.draw(sky, room, viewPose, fov, film);
      if (room.world === "Lake") lake.draw(sky, room, viewPose, fov, film);
    }

    // 2. Ambient sky (or transition fade over the room).
    if (amount < 1 && (amount > 0 || !skyDark(sky))) {
      within(viewPose, sky.frame, scratchSeen);
      gl.disable(gl.DEPTH_TEST);
      gl.depthMask(false);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.disable(gl.CULL_FACE);

      gl.useProgram(eyeProg);
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, backdrop.filmRt.texture);
      gl.uniform1i(eyeU.film, 0);
      gl.uniform4f(eyeU.right, scratchSeen[0]!, scratchSeen[4]!, scratchSeen[8]!, amount);
      gl.uniform4f(eyeU.up, scratchSeen[1]!, scratchSeen[5]!, scratchSeen[9]!, 0);
      gl.uniform4f(eyeU.forward, -scratchSeen[2]!, -scratchSeen[6]!, -scratchSeen[10]!, 0);
      gl.uniform4f(eyeU.tangents, fov[0], fov[1], fov[2], fov[3]);
      gl.uniform1f(eyeU.seconds, sky.seconds);
      gl.uniform1ui(eyeU.scene, envIndex(sky.environment));
      gl.uniform1ui(eyeU.previous, envIndex(sky.previous));
      gl.uniform1f(eyeU.fade, sky.fade);
      gl.uniform1f(eyeU.shade, sky.shade);
      gl.uniform1f(eyeU.glow, sky.glow ? sky.glow.amount : 0);
      gl.uniform2f(
        eyeU.center,
        sky.glow ? sky.glow.center[0] : 0,
        sky.glow ? sky.glow.center[1] : 0,
      );
      gl.uniform2f(
        eyeU.extent,
        sky.glow ? sky.glow.extent[0] : 0,
        sky.glow ? sky.glow.extent[1] : 0,
      );

      gl.bindVertexArray(emptyVao);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      gl.bindVertexArray(null);
    }

    // 3. Film screen inside the room (when blended, fading, or using XR media hole).
    if (screenInRoom && hasDrawScreen && !screenEarlyOpaque) {
      gl.enable(gl.DEPTH_TEST);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.disable(gl.CULL_FACE);
      gl.useProgram(sheetProg);
      gl.bindVertexArray(emptyVao);
      if (mediaLayerActive) {
        drawMediaHole(viewPose, fov, screen!.place);
      } else {
        drawSheet(viewPose, fov, screen!.place, screen!.alpha, 0, 0, backdrop.screenTex, true);
      }
      for (const place of others) drawSheet(viewPose, fov, place, screen!.alpha, 0, 0, backdrop.screenTex, true);
      gl.bindVertexArray(null);
    }

    // 4. Everyone in the lobby, who stands in the room with depth.
    const { people = [], own, controllers } = frame;
    const everyone = own ? [...people, own] : people;
    if (everyone.length) figures.draw(everyone, viewPose, fov, sky.shade);
    if (frame.worn?.length) items.draw(frame.worn, viewPose, fov, sky.shade);
    if (hasRoom && room.world === "Lake") lake.drawFire(sky, room, viewPose, fov);
    if (hasRoom) halls.drawWater(sky, room, viewPose, fov, backdrop.filmRt.texture);

    // 5. Desktop layer over the room: zero 2nd depth clear via depthRange [0.5, 1.0]!
    const hasDesktop =
      !!controllers ||
      frame.surfaces.length > 0 ||
      frame.beams.length > 0 ||
      (!screenInRoom && hasDrawScreen);

    if (hasDesktop) {
      const eyeX = viewPose[0][3];
      const eyeY = viewPose[1][3];
      const eyeZ = viewPose[2][3];
      let slotCount = 0;

      if (!screenInRoom && hasDrawScreen) {
        const slot = sortSlots[slotCount++]!;
        slot.surface = null;
        slot.picture = null;
        slot.isScreen = true;
        slot.dist = distToOrigin(screen!.place.pose, eyeX, eyeY, eyeZ);
        slot.order = 2;
      }
      const surfList = frame.surfaces;
      for (let i = 0; i < surfList.length; i++) {
        const s = surfList[i]!;
        // Words come once the color has gone from the rest.
        if (s.alpha <= 0 || (s.word && drainedBy(frame) > 0)) continue;
        const slot = (sortSlots[slotCount++] ??= emptySlot());
        slot.surface = s;
        slot.picture = null;
        slot.isScreen = false;
        slot.dist = distToOrigin(s.place.pose, eyeX, eyeY, eyeZ);
        slot.order = 6 + s.order;
      }
      const [us, seen, { finder }] = [figures.reflection(), found?.picture.texture, frame];
      const pictures = us ? (frame.mirror?.places ?? []).map((v) => ({ ...v, tex: us })) : [];
      if (finder && seen) pictures.push({ ...finder, tex: seen });
      for (const at of pictures) {
        if (at.alpha <= 0) continue;
        const slot = (sortSlots[slotCount++] ??= emptySlot());
        slot.surface = null;
        slot.picture = at;
        slot.isScreen = false;
        slot.dist = distToOrigin(at.place.pose, eyeX, eyeY, eyeZ);
        slot.order = 6;
      }

      const simpleOverlay = !controllers && slotCount <= 1;
      if (simpleOverlay) {
        // Single overlay surface + laser: needs no depth test or depth write at all!
        gl.disable(gl.DEPTH_TEST);
        gl.depthMask(false);
      } else if (useDepthSplit) {
        gl.depthRange(0.75, 1.0);
        gl.enable(gl.DEPTH_TEST);
      } else if (hasRoom) {
        gl.depthMask(true);
        gl.clear(gl.DEPTH_BUFFER_BIT);
      }

      // 6. Tracked XR controllers, and our hands round them.
      if (controllers) figures.draw(own ? [own, controllers] : [controllers], viewPose, fov, sky.shade, true);

      // Insertion sort surfaces farthest-to-nearest.
      for (let i = 1; i < slotCount; i++) {
        const cur = sortSlots[i]!;
        let j = i - 1;
        while (
          j >= 0 &&
          (sortSlots[j]!.dist < cur.dist ||
            (sortSlots[j]!.dist === cur.dist && sortSlots[j]!.order > cur.order))
        ) {
          sortSlots[j + 1] = sortSlots[j]!;
          j--;
        }
        sortSlots[j + 1] = cur;
      }

      const beams = frame.beams;
      if (slotCount > 0 || beams.length > 0) {
        if (!simpleOverlay) gl.enable(gl.DEPTH_TEST);
        gl.enable(gl.BLEND);
        gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
        gl.disable(gl.CULL_FACE);
        gl.useProgram(sheetProg);
        gl.bindVertexArray(emptyVao);

        for (let i = 0; i < slotCount; i++) {
          const slot = sortSlots[i]!;
          if (slot.isScreen) {
            if (mediaLayerActive) {
              drawMediaHole(viewPose, fov, screen!.place);
            } else {
              drawSheet(
                viewPose,
                fov,
                screen!.place,
                screen!.alpha,
                0,
                STEP * slot.order,
                backdrop.screenTex,
                !simpleOverlay,
              );
            }
          } else if (slot.picture) {
            const { place, alpha, tex } = slot.picture;
            drawSheet(viewPose, fov, place, alpha, 0, STEP * slot.order, tex, !simpleOverlay);
          } else if (slot.surface) {
            const tex = surfaces.textureOf(slot.surface);
            if (tex) {
              drawSheet(
                viewPose,
                fov,
                slot.surface.place,
                slot.surface.alpha,
                0,
                STEP * slot.order,
                tex,
                !simpleOverlay,
              );
            }
          }
        }

        const beamNudge = STEP * 7;
        for (let i = 0; i < beams.length; i++) {
          const b = beams[i]!;
          beamMatrix(b.ray, b.length, eyeX, eyeY, eyeZ, scratchBeamPose);
          clipMatrix(viewPose, fov, scratchBeamPose, reversedZ, scratchClip, scratchSeen);
          gl.depthMask(false);
          gl.activeTexture(gl.TEXTURE0);
          gl.bindTexture(gl.TEXTURE_2D, blankTex);
          gl.uniform1i(sheetU.picture, 0);
          gl.uniform4fv(sheetU.clip, scratchClip);
          gl.uniform4f(sheetU.shape, b.length * BEAM_WIDTH, b.length, 0, 1);
          gl.uniform4f(sheetU.look, 1, beamNudge, 0, 0);
          gl.drawArrays(gl.TRIANGLE_STRIP, 0, SHEET_STRIP_VERTS);
        }

        for (let i = 0; i < beams.length; i++) {
          const b = beams[i]!;
          tipMatrix(b.ray, b.length, viewPose, scratchTipPose);
          const near = Math.max(distToOrigin(scratchTipPose, eyeX, eyeY, eyeZ), TIP_LIFT);
          clipMatrix(viewPose, fov, scratchTipPose, reversedZ, scratchClip, scratchSeen);
          gl.depthMask(false);
          gl.activeTexture(gl.TEXTURE0);
          gl.bindTexture(gl.TEXTURE_2D, blankTex);
          gl.uniform1i(sheetU.picture, 0);
          gl.uniform4fv(sheetU.clip, scratchClip);
          gl.uniform4f(sheetU.shape, TIP, TIP, 0, 1);
          gl.uniform4f(sheetU.look, 2, TIP_LIFT / near, 0, 0);
          gl.drawArrays(gl.TRIANGLE_STRIP, 0, SHEET_STRIP_VERTS);
        }

        gl.bindVertexArray(null);
      }
    }

    if (useDepthSplit) {
      gl.depthRange(0.0, 1.0);
    }
    gl.disable(gl.SCISSOR_TEST);
    gl.depthMask(true);
  }

  /** How much of all color is gone. */
  const drainedBy = ({ sky: { room } }: Frame): number => (room ? room.drained * room.amount : 0);

  /** `drawEye` with that color gone. A film in a layer of its own would keep its
   *  color, so it is drawn along with the rest. */
  function drawDrained(
    frame: Frame,
    pose: Matrix,
    fov: Fov,
    framebuffer: WebGLFramebuffer | null,
    [x, y, w, h]: [number, number, number, number],
    transparent: boolean,
  ): void {
    if (!drainTarget || drainTarget.width < w || drainTarget.height < h) {
      const [wide, high] = [Math.max(w, drainTarget?.width ?? 0), Math.max(h, drainTarget?.height ?? 0)];
      if (drainTarget) disposeEyeTarget(gl, drainTarget);
      drainTarget = createEyeTarget(gl, wide, high, pageSamples, eyeDepthFormat);
    }
    const { msaaFbo, resolveFbo, resolveTex } = drainTarget;
    gl.bindFramebuffer(gl.FRAMEBUFFER, msaaFbo);
    drawEye(frame, pose, fov, 0, 0, w, h, false, transparent, true);
    gl.invalidateFramebuffer(gl.FRAMEBUFFER, invDepthArr);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, resolveFbo);
    gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST);

    gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
    gl.viewport(x, y, w, h);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(drainProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, resolveTex);
    gl.uniform1i(drainU.picture, 0);
    gl.uniform2i(drainU.corner, x, y);
    gl.uniform1f(drainU.much, drainedBy(frame));
    gl.bindVertexArray(emptyVao);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.useProgram(sheetProg);
    for (const s of frame.surfaces) {
      const tex = s.word && s.alpha > 0 && surfaces.textureOf(s);
      if (tex) drawSheet(pose, fov, s.place, s.alpha, 0, 0, tex, false);
    }
    gl.depthMask(true);
    gl.bindVertexArray(null);
  }

  function updateFrameResources(frame: Frame, forceBackdrop: boolean): void {
    const nowMs = performance.now();
    const room = frame.sky.room;
    if (drainTarget && !drainedBy(frame)) {
      disposeEyeTarget(gl, drainTarget);
      drainTarget = null;
    }
    if (room?.world === "Lake" && !lake.asked) lake.prepare().catch(console.error);
    if (room && WORLDS[room.world].items.length && !items.asked) items.prepare().catch(console.error);
    if (room) {
      if (!halls.asked(room.world)) halls.prepare(room.world).catch(console.error);
      halls.update(frame.sky, nowMs, forceBackdrop);
      halls.stir(room.world, frame.splash ?? null);
    }
    const { people = [], own, controllers, mirror, finder } = frame;
    // The camera sees the others too, and us whole.
    const filmed = (finder?.people ?? []).filter((p) => !people.some((o) => o.worn === p.worn));
    const all = [...people, own, controllers, mirror?.person, ...filmed];
    figures.prepare(all.filter((p) => !!p));
    figures.reflect(mirror);
    backdrop.updateFilm(frame.screen, nowMs, forceBackdrop);
    if (room?.world === "Lake") {
      lake.update(
        frame.sky,
        backdrop.filmRt.texture,
        frame.screen && backdrop.hasPicture ? backdrop.screenTex : null,
        backdrop.screenGeneration,
        nowMs,
        forceBackdrop,
      );
    }
    if (frame.surfaces.length > 0) {
      backdrop.updatePanorama(frame.sky, nowMs, forceBackdrop);
      surfaces.update(frame.surfaces, frame.sky, frame.screen, backdrop, forceBackdrop);
    }
    find(frame, nowMs);
  }

  /** `drawEye` into a target of its own: the room, the film and people alone. It
   *  is left in what the target resolves to, the bottom first. */
  function drawFilmed(frame: Frame, { view, people, shade }: Finder, target: EyeTarget): void {
    const { width, height, msaaFbo, resolveFbo } = target;
    const sky = { ...frame.sky, shade };
    const { screen, worn, splash } = frame;
    const filmed: Frame = { sky, screen, surfaces: [], beams: [], people, worn, splash };
    if (drainedBy(filmed) > 0) {
      drawDrained(filmed, view.pose, view.fov, resolveFbo, [0, 0, width, height], false);
      return;
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, msaaFbo);
    drawEye(filmed, view.pose, view.fov, 0, 0, width, height, false, false, true);
    gl.invalidateFramebuffer(gl.FRAMEBUFFER, invDepthArr);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, msaaFbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, resolveFbo);
    const all = [0, 0, width, height] as const;
    gl.blitFramebuffer(...all, ...all, gl.COLOR_BUFFER_BIT, gl.NEAREST);
  }
  /** What the camera sees now, on its window: drawn at most `FINDS` times a
   *  second. */
  function find(frame: Frame, now: number): void {
    const { finder } = frame;
    if (!finder) {
      if (found) {
        disposeEyeTarget(gl, found.target);
        disposeRenderTarget2D(gl, found.picture);
      }
      found = null;
      return;
    }
    const [w, h] = FINDER;
    found ??= {
      target: createEyeTarget(gl, w, h, pageSamples, eyeDepthFormat),
      picture: createRenderTarget2D(gl, w, h),
      at: -Infinity,
    };
    // A frame that comes a little early is not left out for that.
    if (now - found.at < 800 / FINDS) return;
    found.at = now;
    drawFilmed(frame, finder, found.target);
    // Pictures are kept with their top first.
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, found.target.resolveFbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, found.picture.fbo);
    gl.blitFramebuffer(0, 0, w, h, 0, h, w, 0, gl.COLOR_BUFFER_BIT, gl.NEAREST);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }
  function film(frame: Frame, finder: Finder, [w, h]: [number, number]): OffscreenCanvas {
    const target = createEyeTarget(gl, w, h, pageSamples, eyeDepthFormat);
    drawFilmed(frame, finder, target);
    const rows = new Uint8Array(w * h * 4);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.resolveFbo);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, rows);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    disposeEyeTarget(gl, target);
    const image = new ImageData(w, h);
    for (let y = 0; y < h; y++)
      image.data.set(rows.subarray((h - 1 - y) * w * 4, (h - y) * w * 4), y * w * 4);
    for (let i = 3; i < image.data.length; i += 4) image.data[i] = 255;
    const canvas = new OffscreenCanvas(w, h);
    canvas.getContext("2d")!.putImageData(image, 0, 0);
    return canvas;
  }

  let lastXrFrameRef: Frame | null = null;
  const xr = new XrSessionManager(gl, caps, {
    scale: () => halls.scale,
    onFrame(
      _xrFrame: XRFrame,
      eyes: readonly XrEyeView[],
      eyeCount: number,
      framebuffer: WebGLFramebuffer | null,
      _isMultiview: boolean,
      mediaLayerActive: boolean,
    ): void {
      const frame = lastXrFrameRef;
      if (!frame) return;
      updateFrameResources(frame, false);
      const transparent =
        xr.session?.environmentBlendMode !== "opaque" &&
        frame.sky.environment === "Passthrough" &&
        (frame.sky.room?.amount ?? 0) < 1;
      gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
      for (let i = 0; i < eyeCount; i++) {
        const e = eyes[i]!;
        if (drainedBy(frame) > 0) {
          const at: [number, number, number, number] = [e.viewportX, e.viewportY, e.viewportW, e.viewportH];
          drawDrained(frame, e.pose, e.fov, framebuffer, at, transparent);
          continue;
        }
        drawEye(
          frame,
          e.pose,
          e.fov,
          e.viewportX,
          e.viewportY,
          e.viewportW,
          e.viewportH,
          mediaLayerActive,
          transparent,
          false,
        );
      }
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    },
  });

  function renderView(
    frame: Frame,
    pose: Matrix,
    fov: Fov,
    forceBackdrop = false,
  ): void {
    if (forceBackdrop) backdrop.invalidate();
    updateFrameResources(frame, forceBackdrop);
    const target = ensurePageTarget();
    if (drainedBy(frame) > 0) {
      drawDrained(frame, pose, fov, target.resolveFbo, [0, 0, target.width, target.height], false);
    } else {
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.msaaFbo);
      drawEye(frame, pose, fov, 0, 0, target.width, target.height, false, false, true);
      gl.invalidateFramebuffer(gl.FRAMEBUFFER, invDepthArr);

      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.msaaFbo);
      gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, target.resolveFbo);
      gl.blitFramebuffer(
        0, 0, target.width, target.height,
        0, 0, target.width, target.height,
        gl.COLOR_BUFFER_BIT,
        gl.NEAREST,
      );
      gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, invColorArr);
    }

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.resolveFbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null);
    gl.blitFramebuffer(
      0, 0, target.width, target.height,
      0, 0, canvas.width, canvas.height,
      gl.COLOR_BUFFER_BIT,
      gl.NEAREST,
    );
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  function renderStereo(
    frame: Frame,
    left: StereoEyeSpec,
    right: StereoEyeSpec,
    eyeWidth: number,
    eyeHeight: number,
    samples = 4,
    forceBackdrop = false,
  ): void {
    if (forceBackdrop) backdrop.invalidate();
    updateFrameResources(frame, forceBackdrop);
    const target = ensureStereoTarget(eyeWidth, eyeHeight, samples);

    gl.bindFramebuffer(gl.FRAMEBUFFER, target.msaaFbo);
    gl.disable(gl.SCISSOR_TEST);
    configureDepthState();
    gl.depthMask(true);
    gl.colorMask(true, true, true, true);
    if (frame.sky.room) {
      gl.invalidateFramebuffer(gl.FRAMEBUFFER, invColorArr);
      gl.clear(gl.DEPTH_BUFFER_BIT);
    } else {
      gl.clearColor(0, 0, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    }

    drawEye(frame, left.pose, left.fov, 0, 0, eyeWidth, eyeHeight, false, false, false, true);
    drawEye(frame, right.pose, right.fov, eyeWidth, 0, eyeWidth, eyeHeight, false, false, false, true);

    gl.invalidateFramebuffer(gl.FRAMEBUFFER, invDepthArr);
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, target.msaaFbo);
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, target.resolveFbo);
    gl.blitFramebuffer(
      0, 0, target.width, target.height,
      0, 0, target.width, target.height,
      gl.COLOR_BUFFER_BIT,
      gl.NEAREST,
    );
    gl.invalidateFramebuffer(gl.READ_FRAMEBUFFER, invColorArr);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  function readPixels(out?: Uint8Array): Uint8Array {
    const target = ensurePageTarget();
    const w = target.width;
    const h = target.height;
    const raw = new Uint8Array(w * h * 4);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.resolveFbo);
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, raw);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    const dst = out && out.byteLength === raw.byteLength ? out : new Uint8Array(w * h * 4);
    const stride = w * 4;
    for (let y = 0; y < h; y++) {
      const srcOff = (h - 1 - y) * stride;
      dst.set(raw.subarray(srcOff, srcOff + stride), y * stride);
    }
    return dst;
  }

  return {
    gl,
    caps,
    async prepare(world: World): Promise<void> {
      await Promise.all([
        halls.prepare(world),
        world === "Lake" && lake.prepare(),
        WORLDS[world].items.length > 0 && items.prepare(),
      ]);
    },
    render(frame: Frame, viewer: Matrix): void {
      if (xr.session) {
        lastXrFrameRef = frame;
        xr.submitFrame(frame);
        return;
      }
      const aspect = pageWidth / Math.max(1, pageHeight);
      const halfX = PAGE_VIEW * aspect;
      pageFov[0] = -halfX;
      pageFov[1] = halfX;
      pageFov[2] = PAGE_VIEW;
      pageFov[3] = -PAGE_VIEW;
      renderView(frame, viewer, pageFov, false);
    },
    resize(width: number, height: number, ratio: number): void {
      const pw = Math.max(1, Math.round(width * ratio));
      const ph = Math.max(1, Math.round(height * ratio));
      if (pw === pageWidth && ph === pageHeight && canvas.width === pw && canvas.height === ph) {
        return;
      }
      pageWidth = pw;
      pageHeight = ph;
      canvas.width = pw;
      canvas.height = ph;
    },
    film,
    photograph(person, view, size) {
      return figures.photograph(person, view, size);
    },
    async present(session: XRSession | null): Promise<void> {
      await xr.setSession(session);
    },
    renderView,
    renderStereo,
    readPixels,
    setStaticCanvasMode(staticMode: boolean): void {
      backdrop.setStaticCanvasMode(staticMode);
    },
    setSmallGpu(small: boolean): void {
      halls.settle(small);
    },
    dispose(): void {
      xr.dispose();
      halls.dispose();
      lake.dispose();
      items.dispose();
      materials.dispose();
      backdrop.dispose();
      surfaces.dispose();
      figures.dispose();
      if (pageTarget) disposeEyeTarget(gl, pageTarget);
      if (stereoTarget) disposeEyeTarget(gl, stereoTarget);
      if (drainTarget) disposeEyeTarget(gl, drainTarget);
      if (found) {
        disposeEyeTarget(gl, found.target);
        disposeRenderTarget2D(gl, found.picture);
      }
      gl.deleteProgram(drainProg);
      gl.deleteProgram(eyeProg);
      gl.deleteProgram(sheetProg);
      gl.deleteTexture(blankTex);
      gl.deleteVertexArray(emptyVao);
    },
  };
}
