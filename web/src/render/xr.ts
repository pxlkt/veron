//! WebXR presentation: projection layers with multiview and fixed foveation,
//! frame rate selection, and XRMediaBinding film layers with automatic fallback.
import type { Frame, Matrix, Screen } from "../contract.ts";
import type { Caps } from "./gl.ts";
import {
  identityMatrix,
  matrixFromColumnMajor,
  tangentsFromProjection,
} from "./math.ts";

export interface XrEyeView {
  pose: Matrix;
  fov: [number, number, number, number];
  viewportX: number;
  viewportY: number;
  viewportW: number;
  viewportH: number;
}

export interface XrCallbacks {
  onFrame(
    xrFrame: XRFrame,
    eyes: readonly XrEyeView[],
    eyeCount: number,
    framebuffer: WebGLFramebuffer | null,
    isMultiview: boolean,
    mediaLayerActive: boolean,
  ): void;
  /** How much of the resolution there is time for, by side. */
  scale(): number;
}

interface XrMediaBindingLike {
  createQuadLayer(video: HTMLVideoElement, init: Record<string, unknown>): XRLayer & {
    width: number;
    height: number;
    transform: XRRigidTransform;
    destroy?(): void;
  };
  createCylinderLayer?(video: HTMLVideoElement, init: Record<string, unknown>): XRLayer & {
    radius: number;
    centralAngle: number;
    aspectRatio: number;
    transform: XRRigidTransform;
    destroy?(): void;
  };
}

interface XrProjectionLayerLike extends XRLayer {
  fixedFoveation?: number;
  textureWidth?: number;
  textureHeight?: number;
}

interface XrWebGLBindingLike {
  createProjectionLayer?(init: Record<string, unknown>): XrProjectionLayerLike;
  getViewSubImage?(
    layer: XrProjectionLayerLike,
    view: XRView,
  ): {
    colorTexture: WebGLTexture;
    depthStencilTexture?: WebGLTexture | null;
    viewport: XRViewport;
    imageIndex?: number;
  };
}

function matrixToRigidTransform(m: Matrix): XRRigidTransform {
  // Convert 3x3 rotation matrix to unit quaternion [x, y, z, w].
  const m00 = m[0][0], m01 = m[0][1], m02 = m[0][2];
  const m10 = m[1][0], m11 = m[1][1], m12 = m[1][2];
  const m20 = m[2][0], m21 = m[2][1], m22 = m[2][2];
  const trace = m00 + m11 + m22;
  let x = 0, y = 0, z = 0, w = 1;
  if (trace > 0) {
    const s = 0.5 / Math.sqrt(trace + 1);
    w = 0.25 / s;
    x = (m21 - m12) * s;
    y = (m02 - m20) * s;
    z = (m10 - m01) * s;
  } else if (m00 > m11 && m00 > m22) {
    const s = 2 * Math.sqrt(1 + m00 - m11 - m22);
    w = (m21 - m12) / s;
    x = 0.25 * s;
    y = (m01 + m10) / s;
    z = (m02 + m20) / s;
  } else if (m11 > m22) {
    const s = 2 * Math.sqrt(1 + m11 - m00 - m22);
    w = (m02 - m20) / s;
    x = (m01 + m10) / s;
    y = 0.25 * s;
    z = (m12 + m21) / s;
  } else {
    const s = 2 * Math.sqrt(1 + m22 - m00 - m11);
    w = (m10 - m01) / s;
    x = (m02 + m20) / s;
    y = (m12 + m21) / s;
    z = 0.25 * s;
  }
  return new XRRigidTransform(
    { x: m[0][3], y: m[1][3], z: m[2][3], w: 1 },
    { x, y, z, w },
  );
}

export class XrSessionManager {
  private readonly gl: WebGL2RenderingContext;
  private readonly caps: Caps;
  private readonly callbacks: XrCallbacks;

  session: XRSession | null = null;
  private refSpace: XRReferenceSpace | null = null;
  private baseLayer: XRWebGLLayer | null = null;
  private glBinding: XrWebGLBindingLike | null = null;
  private projLayer: XrProjectionLayerLike | null = null;
  private projFbo: WebGLFramebuffer | null = null;
  private useMultiviewLayer = false;

  // WebXR media layer for zero-copy sharp video presentation.
  private mediaBinding: XrMediaBindingLike | null = null;
  private mediaLayer: (XRLayer & { destroy?(): void }) | null = null;
  private mediaVideo: HTMLVideoElement | null = null;
  private mediaCurved = false;
  private mediaLayerActive = false;

  private rafId = 0;
  private rafSessionFn: ((cb: XRFrameRequestCallback) => number) | null = null;
  private projDepthAttachment = 0;
  private latestFrame: Frame | null = null;
  private activeXrFrame: XRFrame | null = null;
  private renderedCurrentXrFrame = false;

  // Pre-allocated eye slots (zero per-frame allocation).
  private readonly eyes: [XrEyeView, XrEyeView] = [
    {
      pose: identityMatrix(),
      fov: [-1, 1, 1, -1],
      viewportX: 0, viewportY: 0, viewportW: 0, viewportH: 0,
    },
    {
      pose: identityMatrix(),
      fov: [-1, 1, 1, -1],
      viewportX: 0, viewportY: 0, viewportW: 0, viewportH: 0,
    },
  ];
  private readonly fovScratch: [Float32Array, Float32Array] = [
    new Float32Array(4),
    new Float32Array(4),
  ];

  constructor(gl: WebGL2RenderingContext, caps: Caps, callbacks: XrCallbacks) {
    this.gl = gl;
    this.caps = caps;
    this.callbacks = callbacks;
  }

  async setSession(session: XRSession | null): Promise<void> {
    if (this.session === session) return;
    this.teardown();
    if (!session) return;

    this.session = session;
    const gl = this.gl;
    const xrGl = gl as WebGL2RenderingContext & { makeXRCompatible?: () => Promise<void> };
    if (typeof xrGl.makeXRCompatible === "function") {
      await xrGl.makeXRCompatible();
    }

    // Request highest supported frame rate (preferring 120 Hz on Quest 3).
    const rateSession = session as XRSession & {
      supportedFrameRates?: Float32Array;
      updateTargetFrameRate?: (rate: number) => Promise<void>;
    };
    if (rateSession.supportedFrameRates && typeof rateSession.updateTargetFrameRate === "function") {
      let best = 0;
      for (let i = 0; i < rateSession.supportedFrameRates.length; i++) {
        const r = rateSession.supportedFrameRates[i]!;
        if (r <= 120 && r > best) best = r;
      }
      if (best === 0 && rateSession.supportedFrameRates.length > 0) {
        best = rateSession.supportedFrameRates[rateSession.supportedFrameRates.length - 1]!;
      }
      if (best > 0) {
        try {
          await rateSession.updateTargetFrameRate(best);
        } catch {
          // Device declined rate change; continue with default.
        }
      }
    }

    try {
      this.refSpace = await session.requestReferenceSpace("local-floor");
    } catch {
      this.refSpace = await session.requestReferenceSpace("local");
    }

    // Detect webxr-layers-polyfill (which monkey-patches session.requestAnimationFrame
    // to only run the first registered callback, dropping renderer callbacks).
    const polySession = session as XRSession & {
      _requestAnimationFrame?: (cb: XRFrameRequestCallback) => number;
    };
    const isLayersPolyfill = typeof polySession._requestAnimationFrame === "function";
    this.rafSessionFn = isLayersPolyfill
      ? (cb) => polySession._requestAnimationFrame!.call(session, cb)
      : (cb) => session.requestAnimationFrame(cb);

    // Prefer native WebXR Layers projection layer (with fixed foveation).
    const XRWebGLBindingCtor = (globalThis as Record<string, unknown>).XRWebGLBinding as
      | (new (s: XRSession, ctx: WebGL2RenderingContext) => XrWebGLBindingLike)
      | undefined;
    let configuredLayers = false;
    if (XRWebGLBindingCtor && !isLayersPolyfill) {
      try {
        const binding = new XRWebGLBindingCtor(session, gl);
        if (typeof binding.createProjectionLayer === "function") {
          const wantMultiview = false;
          let layer: XrProjectionLayerLike | null = null;
          for (const depthFormat of [gl.DEPTH_COMPONENT24, gl.DEPTH_COMPONENT16, gl.DEPTH_COMPONENT32F]) {
            try {
              layer = binding.createProjectionLayer({
                textureType: wantMultiview ? "texture-array" : "texture",
                colorFormat: gl.RGBA8,
                depthFormat,
                scaleFactor: 1.0,
              });
              break;
            } catch {
              layer = null;
            }
          }
          if (layer) {
            if (typeof layer.fixedFoveation === "number") {
              layer.fixedFoveation = 0.5;
            }
            this.glBinding = binding;
            this.projLayer = layer;
            this.projFbo = gl.createFramebuffer();
            this.projDepthAttachment = gl.DEPTH_ATTACHMENT;
            this.useMultiviewLayer = wantMultiview;
            session.updateRenderState({ layers: [layer] } as XRRenderStateInit);
            configuredLayers = true;
          }
        }
      } catch {
        this.glBinding = null;
        this.projLayer = null;
        this.useMultiviewLayer = false;
      }
    }

    if (!configuredLayers) {
      const layer = new XRWebGLLayer(session, gl, {
        antialias: true,
        depth: true,
        alpha: session.environmentBlendMode !== "opaque",
      });
      const fovLayer = layer as XRWebGLLayer & { fixedFoveation?: number };
      if (typeof fovLayer.fixedFoveation === "number") {
        fovLayer.fixedFoveation = 0.5;
      }
      this.baseLayer = layer;
      session.updateRenderState({ baseLayer: layer });
    }

    const XRMediaBindingCtor = (globalThis as Record<string, unknown>).XRMediaBinding as
      | (new (s: XRSession) => XrMediaBindingLike)
      | undefined;
    if (XRMediaBindingCtor && this.projLayer) {
      try {
        this.mediaBinding = new XRMediaBindingCtor(session);
      } catch {
        this.mediaBinding = null;
      }
    }

    session.addEventListener("end", this.onSessionEnd);
    this.rafId = this.rafSessionFn(this.onXrFrame);
  }

  /** Receives the latest app `Frame`. Draws immediately if inside an active XR frame. */
  submitFrame(frame: Frame): void {
    this.latestFrame = frame;
    if (this.activeXrFrame && !this.renderedCurrentXrFrame) {
      this.drawXrFrame(this.activeXrFrame, frame);
      this.renderedCurrentXrFrame = true;
    }
  }

  private readonly onSessionEnd = (): void => {
    this.teardown();
  };

  private readonly onXrFrame = (_time: DOMHighResTimeStamp, xrFrame: XRFrame): void => {
    if (!this.session) return;
    this.rafId = this.rafSessionFn
      ? this.rafSessionFn(this.onXrFrame)
      : this.session.requestAnimationFrame(this.onXrFrame);
    this.activeXrFrame = xrFrame;
    this.renderedCurrentXrFrame = false;
    if (this.latestFrame) {
      this.drawXrFrame(xrFrame, this.latestFrame);
      this.renderedCurrentXrFrame = true;
    }
    queueMicrotask(() => {
      this.activeXrFrame = null;
    });
  };

  private syncMediaLayer(screen: Screen | null): boolean {
    if (!this.session || !this.projLayer || !this.mediaBinding || !this.refSpace) {
      return false;
    }
    const video =
      screen &&
      screen.alpha >= 0.999 &&
      typeof HTMLVideoElement !== "undefined" &&
      screen.picture instanceof HTMLVideoElement &&
      screen.picture.readyState >= 2 &&
      screen.picture.videoWidth > 0
        ? screen.picture
        : null;

    if (!video || !screen) {
      if (this.mediaLayerActive) {
        this.session.updateRenderState({ layers: [this.projLayer] } as XRRenderStateInit);
        this.mediaLayer?.destroy?.();
        this.mediaLayer = null;
        this.mediaVideo = null;
        this.mediaLayerActive = false;
      }
      return false;
    }

    const curved = screen.place.curve > 0;
    const canCylinder = typeof this.mediaBinding.createCylinderLayer === "function";
    if (curved && !canCylinder) {
      if (this.mediaLayerActive) {
        this.session.updateRenderState({ layers: [this.projLayer] } as XRRenderStateInit);
        this.mediaLayer?.destroy?.();
        this.mediaLayer = null;
        this.mediaVideo = null;
        this.mediaLayerActive = false;
      }
      return false;
    }

    const transform = matrixToRigidTransform(screen.place.pose);
    const [w, h] = screen.place.size;

    if (!this.mediaLayer || this.mediaVideo !== video || this.mediaCurved !== curved) {
      this.mediaLayer?.destroy?.();
      try {
        if (curved) {
          const centralAngle = Math.PI * 2 * screen.place.curve;
          const radius = w / centralAngle;
          this.mediaLayer = this.mediaBinding.createCylinderLayer!(video, {
            space: this.refSpace,
            layout: "mono",
            radius,
            centralAngle,
            aspectRatio: w / h,
            transform,
          });
        } else {
          this.mediaLayer = this.mediaBinding.createQuadLayer(video, {
            space: this.refSpace,
            layout: "mono",
            width: w,
            height: h,
            transform,
          });
        }
        this.mediaVideo = video;
        this.mediaCurved = curved;
        this.session.updateRenderState({
          layers: [this.mediaLayer, this.projLayer],
        } as XRRenderStateInit);
        this.mediaLayerActive = true;
      } catch {
        this.mediaLayer = null;
        this.mediaVideo = null;
        this.mediaLayerActive = false;
        return false;
      }
    } else {
      const ml = this.mediaLayer as unknown as {
        width?: number;
        height?: number;
        radius?: number;
        centralAngle?: number;
        aspectRatio?: number;
        transform?: XRRigidTransform;
      };
      ml.transform = transform;
      if (curved) {
        const centralAngle = Math.PI * 2 * screen.place.curve;
        ml.radius = w / centralAngle;
        ml.centralAngle = centralAngle;
        ml.aspectRatio = w / h;
      } else {
        ml.width = w;
        ml.height = h;
      }
    }
    return this.mediaLayerActive;
  }

  private drawXrFrame(xrFrame: XRFrame, frame: Frame): void {
    const session = this.session;
    const refSpace = this.refSpace;
    if (!session || !refSpace) return;
    const viewerPose = xrFrame.getViewerPose(refSpace);
    if (!viewerPose) return;

    const mediaActive = this.syncMediaLayer(frame.screen);

    const views = viewerPose.views;
    const eyeCount = Math.min(views.length, 2);
    const gl = this.gl;
    // Not every browser has it. It is taken as a wish by those that do.
    const scale = this.callbacks.scale();
    for (const v of views) v.requestViewportScale?.(scale);

    if (this.projLayer && this.glBinding && this.projFbo && this.glBinding.getViewSubImage) {
      if (this.useMultiviewLayer && eyeCount === 2 && this.caps.multiview) {
        const sub = this.glBinding.getViewSubImage(this.projLayer, views[0]!);
        for (let i = 0; i < 2; i++) {
          const v = views[i]!;
          const eye = this.eyes[i]!;
          matrixFromColumnMajor(v.transform.matrix, eye.pose);
          tangentsFromProjection(v.projectionMatrix, this.fovScratch[i]!);
          eye.fov[0] = this.fovScratch[i]![0]!;
          eye.fov[1] = this.fovScratch[i]![1]!;
          eye.fov[2] = this.fovScratch[i]![2]!;
          eye.fov[3] = this.fovScratch[i]![3]!;
          eye.viewportX = sub.viewport.x;
          eye.viewportY = sub.viewport.y;
          eye.viewportW = sub.viewport.width;
          eye.viewportH = sub.viewport.height;
        }
        gl.bindFramebuffer(gl.FRAMEBUFFER, this.projFbo);
        this.caps.multiview.framebufferTextureMultiviewOVR(
          gl.FRAMEBUFFER,
          gl.COLOR_ATTACHMENT0,
          sub.colorTexture,
          0,
          0,
          2,
        );
        if (sub.depthStencilTexture) {
          this.caps.multiview.framebufferTextureMultiviewOVR(
            gl.FRAMEBUFFER,
            gl.DEPTH_ATTACHMENT,
            sub.depthStencilTexture,
            0,
            0,
            2,
          );
        }
        this.callbacks.onFrame(
          xrFrame,
          this.eyes,
          2,
          this.projFbo,
          true,
          mediaActive,
        );
        return;
      }

      // Single-view projection layer fallback.
      for (let i = 0; i < eyeCount; i++) {
        const v = views[i]!;
        const sub = this.glBinding.getViewSubImage(this.projLayer, v);
        const eye = this.eyes[0]!;
        matrixFromColumnMajor(v.transform.matrix, eye.pose);
        tangentsFromProjection(v.projectionMatrix, this.fovScratch[0]!);
        eye.fov[0] = this.fovScratch[0]![0]!;
        eye.fov[1] = this.fovScratch[0]![1]!;
        eye.fov[2] = this.fovScratch[0]![2]!;
        eye.fov[3] = this.fovScratch[0]![3]!;
        eye.viewportX = sub.viewport.x;
        eye.viewportY = sub.viewport.y;
        eye.viewportW = sub.viewport.width;
        eye.viewportH = sub.viewport.height;

        gl.bindFramebuffer(gl.FRAMEBUFFER, this.projFbo);
        gl.framebufferTexture2D(
          gl.FRAMEBUFFER,
          gl.COLOR_ATTACHMENT0,
          gl.TEXTURE_2D,
          sub.colorTexture,
          0,
        );
        if (sub.depthStencilTexture) {
          gl.framebufferTexture2D(
            gl.FRAMEBUFFER,
            this.projDepthAttachment || gl.DEPTH_ATTACHMENT,
            gl.TEXTURE_2D,
            sub.depthStencilTexture,
            0,
          );
          if (
            this.projDepthAttachment === gl.DEPTH_ATTACHMENT &&
            gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE
          ) {
            gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, null, 0);
            gl.framebufferTexture2D(
              gl.FRAMEBUFFER,
              gl.DEPTH_STENCIL_ATTACHMENT,
              gl.TEXTURE_2D,
              sub.depthStencilTexture,
              0,
            );
            this.projDepthAttachment = gl.DEPTH_STENCIL_ATTACHMENT;
          }
        }
        this.callbacks.onFrame(
          xrFrame,
          this.eyes,
          1,
          this.projFbo,
          false,
          mediaActive,
        );
      }
      return;
    }

    if (this.baseLayer) {
      for (let i = 0; i < eyeCount; i++) {
        const v = views[i]!;
        const vp = this.baseLayer.getViewport(v);
        if (!vp) continue;
        const eye = this.eyes[i]!;
        matrixFromColumnMajor(v.transform.matrix, eye.pose);
        tangentsFromProjection(v.projectionMatrix, this.fovScratch[i]!);
        eye.fov[0] = this.fovScratch[i]![0]!;
        eye.fov[1] = this.fovScratch[i]![1]!;
        eye.fov[2] = this.fovScratch[i]![2]!;
        eye.fov[3] = this.fovScratch[i]![3]!;
        eye.viewportX = vp.x;
        eye.viewportY = vp.y;
        eye.viewportW = vp.width;
        eye.viewportH = vp.height;
      }
      this.callbacks.onFrame(
        xrFrame,
        this.eyes,
        eyeCount,
        this.baseLayer.framebuffer,
        false,
        false,
      );
    }
  }

  private teardown(): void {
    if (this.session) {
      this.session.removeEventListener("end", this.onSessionEnd);
      if (this.rafId !== 0) {
        this.session.cancelAnimationFrame(this.rafId);
        this.rafId = 0;
      }
    }
    this.mediaLayer?.destroy?.();
    this.mediaLayer = null;
    this.mediaVideo = null;
    this.mediaLayerActive = false;
    this.mediaBinding = null;
    if (this.projFbo) {
      this.gl.deleteFramebuffer(this.projFbo);
      this.projFbo = null;
    }
    this.projLayer = null;
    this.projDepthAttachment = 0;
    this.glBinding = null;
    this.baseLayer = null;
    this.refSpace = null;
    this.rafSessionFn = null;
    this.session = null;
    this.activeXrFrame = null;
  }

  dispose(): void {
    this.teardown();
  }
}
