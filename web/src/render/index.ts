//! Veron's WebGL2 / WebXR renderer. Built over three.js with a reachable
//! light- and fog-free `scene` for future VRM avatars.
import * as THREE from "three";
import { type Frame, type Matrix, PAGE_VIEW, type Placement, type Renderer, type Surface, type World } from "../contract.ts";
import {
  eyeFrag,
  eyeVert,
  modelFrag,
  modelVert,
  sheetFrag,
  sheetVert,
} from "../../generated/shaders.ts";
import { BackdropPipeline, envIndex, skyDark } from "./backdrop.ts";
import { RoomBaker } from "./baker.ts";
import {
  type Caps,
  type EyeTarget,
  createEyeTarget,
  createTexture2D,
  disposeEyeTarget,
  linkProgram,
  queryCaps,
} from "./gl.ts";
import {
  type Fov,
  BEAM_WIDTH,
  PROP_FLOOR,
  STEP,
  TIP,
  TIP_LIFT,
  beamMatrix,
  clipMatrix,
  distToOrigin,
  identityMatrix,
  setThreeProjection,
  tipMatrix,
  within,
} from "./math.ts";
import { type MeshLoader, RoomCache } from "./mesh.ts";
import { RoomRenderer } from "./room-pass.ts";
import { everyPart, skin } from "./people.ts";
import { SurfaceManager } from "./surfaces.ts";
import {
  type ControllerMesh,
  type XrControllerPose,
  type XrEyeView,
  XrSessionManager,
  createControllerMesh,
  createMesh,
  disposeControllerMesh,
} from "./xr.ts";

export interface StereoEyeSpec {
  pose: Matrix;
  fov: Fov;
}

/** Extended renderer surface for avatars, parity checks and benchmarking. */
export interface VeronRenderer extends Renderer {
  /** Light- and fog-free three.js scene for VRM avatars. */
  readonly scene: THREE.Scene;
  readonly three: THREE.WebGLRenderer;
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
  setMeshLoader(loader: MeshLoader): void;
  setStaticCanvasMode(staticMode: boolean): void;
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

interface ModelUniforms {
  clip: WebGLUniformLocation | null;
  view: WebGLUniformLocation | null;
  skin: WebGLUniformLocation | null;
}

interface SortSlot {
  surface: Surface | null;
  isScreen: boolean;
  dist: number;
  order: number;
}

const SHEET_STRIP_VERTS = 66;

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

  const three = new THREE.WebGLRenderer({
    canvas,
    context: gl,
    antialias: false,
    depth: false,
    stencil: false,
    alpha: false,
    reversedDepthBuffer: reversedZ,
  });
  three.autoClear = false;
  three.outputColorSpace = THREE.LinearSRGBColorSpace;

  const scene = new THREE.Scene();
  scene.fog = null;
  const avatarCamera = new THREE.PerspectiveCamera();
  avatarCamera.matrixAutoUpdate = false;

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
  const modelProg = linkProgram(gl, modelVert, modelFrag, "model");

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

  const modelU: ModelUniforms = {
    clip: gl.getUniformLocation(modelProg, "p.clip[0]"),
    view: gl.getUniformLocation(modelProg, "p.view[0]"),
    skin: gl.getUniformLocation(modelProg, "skin"),
  };

  const baker = new RoomBaker(gl, emptyVao, caps);
  const roomRenderer = new RoomRenderer(gl, reversedZ);
  const rooms = new RoomCache(gl, undefined, (mesh) => {
    baker.bakeRoom(mesh);
  });
  const backdrop = new BackdropPipeline(gl, emptyVao, caps);
  const surfaces = new SurfaceManager(gl, emptyVao);
  const controllerMesh: ControllerMesh = createControllerMesh(gl);
  const peopleMeshes = everyPart.map((p) => createMesh(gl, p.vertices, p.indices, skin));

  let pageWidth = Math.max(1, canvas.width || 1280);
  let pageHeight = Math.max(1, canvas.height || 720);
  const pageSamples = Math.min(4, caps.maxSamples);
  const eyeDepthFormat = gl.DEPTH_COMPONENT24;
  let pageTarget: EyeTarget | null = null;
  // Single side-by-side stereo target (2*eyeWidth x eyeHeight, matching XRWebGLLayer):
  // 1 render pass + 1 resolve blit instead of 2 cuts ~0.6 ms on Radeon 610M.
  let stereoTarget: EyeTarget | null = null;
  let stereoSamples = 0;

  // Pre-allocated scratch buffers (zero per-frame allocations).
  const scratchClip = new Float32Array(16);
  const scratchSeen = new Float32Array(12);
  const scratchView = new Float32Array(12);
  const scratchBeamPose: Matrix = identityMatrix();
  const scratchTipPose: Matrix = identityMatrix();
  const pageFov: [number, number, number, number] = [-1, 1, 1, -1];
  const sortSlots: SortSlot[] = [];
  for (let i = 0; i < 64; i++) {
    sortSlots.push({ surface: null, isScreen: false, dist: 0, order: 0 });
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

  function beginModels(): void {
    gl.enable(gl.DEPTH_TEST);
    gl.depthMask(true);
    gl.disable(gl.BLEND);
    gl.disable(gl.CULL_FACE);
    gl.useProgram(modelProg);
    gl.activeTexture(gl.TEXTURE0);
    gl.uniform1i(modelU.skin, 0);
  }

  function drawModel(
    mesh: ControllerMesh,
    viewPose: Matrix,
    fov: Fov,
    pose: Matrix,
    brightness: number,
  ): void {
    const shade = PROP_FLOOR + (1 - PROP_FLOOR) * Math.max(0, Math.min(1, brightness));
    clipMatrix(viewPose, fov, pose, reversedZ, scratchClip, scratchSeen);
    scratchView.set(scratchSeen);
    scratchView[3] = scratchView[7] = scratchView[11] = shade;
    gl.bindTexture(gl.TEXTURE_2D, mesh.skinTex);
    gl.bindVertexArray(mesh.vao);
    gl.uniform4fv(modelU.clip, scratchClip);
    gl.uniform4fv(modelU.view, scratchView);
    gl.drawElements(gl.TRIANGLES, mesh.indexCount, gl.UNSIGNED_SHORT, 0);
  }

  function drawAvatars(viewPose: Matrix, fov: Fov): void {
    if (scene.children.length === 0) return;
    const camMat = avatarCamera.matrixWorld.elements;
    camMat[0] = viewPose[0][0]; camMat[4] = viewPose[0][1]; camMat[8] = viewPose[0][2];  camMat[12] = viewPose[0][3];
    camMat[1] = viewPose[1][0]; camMat[5] = viewPose[1][1]; camMat[9] = viewPose[1][2];  camMat[13] = viewPose[1][3];
    camMat[2] = viewPose[2][0]; camMat[6] = viewPose[2][1]; camMat[10] = viewPose[2][2]; camMat[14] = viewPose[2][3];
    camMat[3] = 0;              camMat[7] = 0;              camMat[11] = 0;              camMat[15] = 1;
    avatarCamera.matrixWorldInverse.copy(avatarCamera.matrixWorld).invert();
    setThreeProjection(fov, reversedZ, avatarCamera.projectionMatrix.elements);
    avatarCamera.projectionMatrixInverse.copy(avatarCamera.projectionMatrix).invert();
    three.resetState();
    three.render(scene, avatarCamera);
    configureDepthState();
  }

  function drawEye(
    frame: Frame,
    viewPose: Matrix,
    fov: Fov,
    vpX: number,
    vpY: number,
    vpW: number,
    vpH: number,
    controllers: readonly XrControllerPose[] | null,
    controllerCount: number,
    mediaLayerActive: boolean,
    transparentClear: boolean,
    canInvalidateColor: boolean,
    skipClear = false,
  ): void {
    const sky = frame.sky;
    const room = sky.room;
    const roomMesh = room ? rooms.get(room.world) : undefined;
    const baked = room ? baker.rooms.get(room.world) : undefined;
    const amount = room ? room.amount : 0;
    const hasRoom = Boolean(room && roomMesh && baked);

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

    // 0. Early opaque film screen (writes depth first; nearer chairs/railings still win depth!).
    if (screenEarlyOpaque) {
      gl.enable(gl.DEPTH_TEST);
      gl.disable(gl.BLEND);
      gl.disable(gl.CULL_FACE);
      gl.useProgram(sheetProg);
      gl.bindVertexArray(emptyVao);
      drawSheet(viewPose, fov, screen!.place, 1, 0, 0, backdrop.screenTex, true);
      gl.bindVertexArray(null);
    }

    // 1. Room geometry (UV-lightmapped + procedural albedo + culled + front-to-back).
    if (hasRoom) {
      roomRenderer.draw(
        roomMesh!,
        baked!,
        baker,
        sky,
        room!,
        viewPose,
        fov,
        backdrop.filmRt.texture,
      );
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
      gl.bindVertexArray(null);
    }

    // 4. Everyone else in the lobby, and optional VRM avatars in the three.js
    // scene (both stand in the room with depth).
    if (frame.people?.length) {
      beginModels();
      for (const parts of frame.people) {
        for (let i = 0; i < parts.length; i++) {
          drawModel(peopleMeshes[i]!, viewPose, fov, parts[i]!, sky.shade);
        }
      }
      gl.bindVertexArray(null);
    }
    drawAvatars(viewPose, fov);

    // 5. Desktop layer over the room: zero 2nd depth clear via depthRange [0.5, 1.0]!
    const hasDesktop =
      controllerCount > 0 ||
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
        slot.isScreen = true;
        slot.dist = distToOrigin(screen!.place.pose, eyeX, eyeY, eyeZ);
        slot.order = 2;
      }
      const surfList = frame.surfaces;
      for (let i = 0; i < surfList.length; i++) {
        const s = surfList[i]!;
        if (s.alpha <= 0) continue;
        if (slotCount >= sortSlots.length) {
          sortSlots.push({ surface: null, isScreen: false, dist: 0, order: 0 });
        }
        const slot = sortSlots[slotCount++]!;
        slot.surface = s;
        slot.isScreen = false;
        slot.dist = distToOrigin(s.place.pose, eyeX, eyeY, eyeZ);
        slot.order = 6 + s.order;
      }

      const simpleOverlay = controllerCount === 0 && slotCount <= 1;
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

      // 6. Tracked XR controllers.
      if (controllers && controllerCount > 0) {
        beginModels();
        for (let i = 0; i < controllerCount; i++) {
          drawModel(controllerMesh, viewPose, fov, controllers[i]!.pose, sky.shade);
        }
        gl.bindVertexArray(null);
      }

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
          } else if (slot.surface) {
            const tex = surfaces.textureOf(slot.surface.key);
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

  function updateFrameResources(frame: Frame, forceBackdrop: boolean): void {
    const nowMs = performance.now();
    const room = frame.sky.room;
    if (room) {
      const mesh = rooms.get(room.world);
      if (!mesh) {
        void rooms.prepare(room.world);
      } else {
        const baked = baker.bakeRoom(mesh);
        roomRenderer.prepareFrame(baker, baked, room, frame.sky.shade, forceBackdrop);
      }
    }
    backdrop.updateFilm(frame.screen, nowMs, forceBackdrop);
    if (frame.surfaces.length > 0) {
      backdrop.updatePanorama(frame.sky, nowMs, forceBackdrop);
      surfaces.update(frame.surfaces, frame.sky, frame.screen, backdrop, forceBackdrop);
    }
  }

  let lastXrFrameRef: Frame | null = null;
  const xr = new XrSessionManager(gl, caps, {
    onFrame(
      _xrFrame: XRFrame,
      eyes: readonly XrEyeView[],
      eyeCount: number,
      controllers: readonly XrControllerPose[],
      controllerCount: number,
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
        drawEye(
          frame,
          e.pose,
          e.fov,
          e.viewportX,
          e.viewportY,
          e.viewportW,
          e.viewportH,
          controllers,
          controllerCount,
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
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.msaaFbo);
    drawEye(frame, pose, fov, 0, 0, target.width, target.height, null, 0, false, false, true);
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

    drawEye(frame, left.pose, left.fov, 0, 0, eyeWidth, eyeHeight, null, 0, false, false, false, true);
    drawEye(frame, right.pose, right.fov, eyeWidth, 0, eyeWidth, eyeHeight, null, 0, false, false, false, true);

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
    scene,
    three,
    gl,
    caps,
    prepare(world: World): Promise<void> {
      return rooms.prepare(world);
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
    async present(session: XRSession | null): Promise<void> {
      await xr.setSession(session);
    },
    renderView,
    renderStereo,
    readPixels,
    setMeshLoader(loader: MeshLoader): void {
      rooms.setLoader(loader);
    },
    setStaticCanvasMode(staticMode: boolean): void {
      backdrop.setStaticCanvasMode(staticMode);
    },
    dispose(): void {
      xr.dispose();
      rooms.dispose();
      baker.dispose();
      roomRenderer.dispose();
      backdrop.dispose();
      surfaces.dispose();
      disposeControllerMesh(gl, controllerMesh);
      for (const mesh of peopleMeshes) disposeControllerMesh(gl, mesh);
      if (pageTarget) disposeEyeTarget(gl, pageTarget);
      if (stereoTarget) disposeEyeTarget(gl, stereoTarget);
      gl.deleteProgram(eyeProg);
      gl.deleteProgram(sheetProg);
      gl.deleteProgram(modelProg);
      gl.deleteTexture(blankTex);
      gl.deleteVertexArray(emptyVao);
      three.dispose();
    },
  };
}
