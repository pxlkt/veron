//! Low-level WebGL2 program, framebuffer and capability helpers.

export interface ClipControlExt {
  readonly LOWER_LEFT_EXT: number;
  readonly UPPER_LEFT_EXT: number;
  readonly NEGATIVE_ONE_TO_ONE_EXT: number;
  readonly ZERO_TO_ONE_EXT: number;
  clipControlEXT(origin: number, depth: number): void;
}

export interface MultiviewExt {
  readonly FRAMEBUFFER_ATTACHMENT_TEXTURE_NUM_VIEWS_OVR: number;
  readonly FRAMEBUFFER_ATTACHMENT_TEXTURE_BASE_VIEW_INDEX_OVR: number;
  readonly MAX_VIEWS_OVR: number;
  readonly FRAMEBUFFER_INCOMPLETE_VIEW_TARGETS_OVR: number;
  framebufferTextureMultiviewOVR(
    target: number,
    attachment: number,
    texture: WebGLTexture | null,
    level: number,
    baseViewIndex: number,
    numViews: number,
  ): void;
  framebufferTextureMultisampleMultiviewOVR?(
    target: number,
    attachment: number,
    texture: WebGLTexture | null,
    level: number,
    samples: number,
    baseViewIndex: number,
    numViews: number,
  ): void;
}

export interface TimerQueryExt {
  readonly TIME_ELAPSED_EXT: number;
  readonly TIMESTAMP_EXT: number;
  readonly GPU_DISJOINT_EXT: number;
  readonly QUERY_COUNTER_BITS_EXT: number;
  queryCounterEXT(query: WebGLQuery, target: number): void;
}

export interface Caps {
  clipControl: ClipControlExt | null;
  multiview: MultiviewExt | null;
  timerQuery: TimerQueryExt | null;
  colorBufferHalfFloat: boolean;
  maxSamples: number;
}

export function queryCaps(gl: WebGL2RenderingContext): Caps {
  const clipControl = gl.getExtension("EXT_clip_control") as ClipControlExt | null;
  const multiview =
    (gl.getExtension("OCULUS_multiview") as MultiviewExt | null) ??
    (gl.getExtension("OVR_multiview2") as MultiviewExt | null);
  const timerQuery = gl.getExtension(
    "EXT_disjoint_timer_query_webgl2",
  ) as TimerQueryExt | null;
  const colorBufferHalfFloat =
    Boolean(gl.getExtension("EXT_color_buffer_half_float")) ||
    Boolean(gl.getExtension("EXT_color_buffer_float"));
  const maxSamples = gl.getParameter(gl.MAX_SAMPLES) as number;
  return { clipControl, multiview, timerQuery, colorBufferHalfFloat, maxSamples };
}

export function compileShader(
  gl: WebGL2RenderingContext,
  type: number,
  source: string,
  label: string,
): WebGLShader {
  const shader = gl.createShader(type);
  if (!shader) throw new Error(`Failed to create shader: ${label}`);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const info = gl.getShaderInfoLog(shader) ?? "unknown error";
    gl.deleteShader(shader);
    throw new Error(`Shader compile failed (${label}): ${info}`);
  }
  return shader;
}

export function linkProgram(
  gl: WebGL2RenderingContext,
  vertSource: string,
  fragSource: string,
  label: string,
): WebGLProgram {
  const vs = compileShader(gl, gl.VERTEX_SHADER, vertSource, `${label}.vert`);
  const fs = compileShader(gl, gl.FRAGMENT_SHADER, fragSource, `${label}.frag`);
  const prog = gl.createProgram();
  if (!prog) {
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    throw new Error(`Failed to create program: ${label}`);
  }
  gl.attachShader(prog, vs);
  gl.attachShader(prog, fs);
  gl.linkProgram(prog);
  gl.deleteShader(vs);
  gl.deleteShader(fs);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
    const info = gl.getProgramInfoLog(prog) ?? "unknown error";
    gl.deleteProgram(prog);
    throw new Error(`Program link failed (${label}): ${info}`);
  }
  return prog;
}

export function createTexture2D(
  gl: WebGL2RenderingContext,
  width: number,
  height: number,
  internalFormat: number = gl.RGBA8,
  format: number = gl.RGBA,
  type: number = gl.UNSIGNED_BYTE,
  filter: number = gl.LINEAR,
): WebGLTexture {
  const tex = gl.createTexture();
  if (!tex) throw new Error("Failed to create WebGLTexture");
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, filter);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, filter);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texImage2D(gl.TEXTURE_2D, 0, internalFormat, width, height, 0, format, type, null);
  gl.bindTexture(gl.TEXTURE_2D, null);
  return tex;
}

export interface RenderTarget2D {
  width: number;
  height: number;
  texture: WebGLTexture;
  fbo: WebGLFramebuffer;
}

export function createRenderTarget2D(
  gl: WebGL2RenderingContext,
  width: number,
  height: number,
  internalFormat: number = gl.RGBA8,
  format: number = gl.RGBA,
  type: number = gl.UNSIGNED_BYTE,
  filter: number = gl.LINEAR,
): RenderTarget2D {
  const texture = createTexture2D(gl, width, height, internalFormat, format, type, filter);
  const fbo = gl.createFramebuffer();
  if (!fbo) {
    gl.deleteTexture(texture);
    throw new Error("Failed to create WebGLFramebuffer");
  }
  gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  return { width, height, texture, fbo };
}

export function disposeRenderTarget2D(
  gl: WebGL2RenderingContext,
  rt: RenderTarget2D,
): void {
  gl.deleteFramebuffer(rt.fbo);
  gl.deleteTexture(rt.texture);
}

/** A 4x MSAA RGBA8 + DEPTH_COMPONENT32F target with a resolved RGBA8 texture. */
export interface EyeTarget {
  width: number;
  height: number;
  samples: number;
  msaaFbo: WebGLFramebuffer;
  colorRb: WebGLRenderbuffer;
  depthRb: WebGLRenderbuffer;
  resolveFbo: WebGLFramebuffer;
  resolveTex: WebGLTexture;
}

export function createEyeTarget(
  gl: WebGL2RenderingContext,
  width: number,
  height: number,
  samples: number,
  depthFormat: number = gl.DEPTH_COMPONENT16,
): EyeTarget {
  const msaaFbo = gl.createFramebuffer()!;
  const colorRb = gl.createRenderbuffer()!;
  const depthRb = gl.createRenderbuffer()!;

  gl.bindRenderbuffer(gl.RENDERBUFFER, colorRb);
  if (samples > 1) {
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, gl.RGBA8, width, height);
  } else {
    gl.renderbufferStorage(gl.RENDERBUFFER, gl.RGBA8, width, height);
  }
  gl.bindRenderbuffer(gl.RENDERBUFFER, depthRb);
  if (samples > 1) {
    gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, depthFormat, width, height);
  } else {
    gl.renderbufferStorage(gl.RENDERBUFFER, depthFormat, width, height);
  }
  gl.bindRenderbuffer(gl.RENDERBUFFER, null);

  gl.bindFramebuffer(gl.FRAMEBUFFER, msaaFbo);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.RENDERBUFFER, colorRb);
  gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, depthRb);

  const resolveTex = createTexture2D(gl, width, height, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, gl.LINEAR);
  const resolveFbo = gl.createFramebuffer()!;
  gl.bindFramebuffer(gl.FRAMEBUFFER, resolveFbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, resolveTex, 0);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);

  return { width, height, samples, msaaFbo, colorRb, depthRb, resolveFbo, resolveTex };
}

export function disposeEyeTarget(gl: WebGL2RenderingContext, target: EyeTarget): void {
  gl.deleteFramebuffer(target.msaaFbo);
  gl.deleteRenderbuffer(target.colorRb);
  gl.deleteRenderbuffer(target.depthRb);
  gl.deleteFramebuffer(target.resolveFbo);
  gl.deleteTexture(target.resolveTex);
}

/** Fullscreen triangle vertex shader covering [-1, 1] with no vertex buffer. */
export const FULLSCREEN_VERT = `#version 300 es
precision highp float;
void main() {
  vec2 p = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2.0;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
`;
