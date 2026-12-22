//! The still part of a sky, by direction: clouds, the milky way and the stars,
//! drawn once by src/heavens.comp.
import { heavensFrag } from "../../generated/shaders.ts";
import { FULLSCREEN_VERT, type RenderTarget2D, createRenderTarget2D, linkProgram } from "./gl.ts";

const SIZE = 2048;

/** `west` is toward the setting sun, level. */
export function drawHeavens(
  gl: WebGL2RenderingContext,
  emptyVao: WebGLVertexArrayObject,
  west: readonly [number, number],
): RenderTarget2D {
  const target = createRenderTarget2D(gl, SIZE, SIZE);
  const program = linkProgram(gl, FULLSCREEN_VERT, heavensFrag, "heavens");
  fill(gl, emptyVao, target);
  gl.useProgram(program);
  gl.uniform2i(gl.getUniformLocation(program, "uTargetSize"), SIZE, SIZE);
  gl.uniform2f(gl.getUniformLocation(program, "p.west"), west[0], west[1]);
  gl.drawArrays(gl.TRIANGLES, 0, 3);
  gl.bindVertexArray(null);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  gl.deleteProgram(program);
  return target;
}

/** Ready to fill a texture: no depth, nothing blended, no vertices. */
export function fill(
  gl: WebGL2RenderingContext,
  emptyVao: WebGLVertexArrayObject,
  target: RenderTarget2D,
): void {
  gl.disable(gl.DEPTH_TEST);
  gl.disable(gl.BLEND);
  gl.disable(gl.CULL_FACE);
  gl.disable(gl.SCISSOR_TEST);
  gl.colorMask(true, true, true, true);
  gl.bindVertexArray(emptyVao);
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  gl.viewport(0, 0, target.width, target.height);
}
