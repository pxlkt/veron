//! Loads and uploads exported room meshes (`web/generated/*.bin`) and world
//! metadata (`web/generated/worlds.json`).
import type { World } from "../contract.ts";
import worldsData from "../../generated/worlds.json";

export interface WorldScreen {
  readonly center: readonly [number, number, number];
  readonly half: readonly [number, number];
  readonly angles: readonly [number, number, number];
}

export interface WorldInfo {
  readonly name: string;
  readonly inPenthouse: boolean;
  readonly level: boolean;
  readonly screen: WorldScreen;
}

export const WORLDS: Record<World, WorldInfo> = worldsData as unknown as Record<
  World,
  WorldInfo
>;

export interface RoomGpuMesh {
  vao: WebGLVertexArrayObject;
  vbo: WebGLBuffer;
  ibo: WebGLBuffer;
  indexCount: number;
  indexType: number;
  byteLength: number;
}

export type MeshLoader = (world: World) => Promise<ArrayBuffer>;

const MESH_URLS: Record<World, string> = {
  Cinema: new URL("../../generated/cinema.bin", import.meta.url).href,
  Deck: new URL("../../generated/deck.bin", import.meta.url).href,
  Living: new URL("../../generated/living.bin", import.meta.url).href,
  Bedroom: new URL("../../generated/bedroom.bin", import.meta.url).href,
};

export async function defaultMeshLoader(world: World): Promise<ArrayBuffer> {
  const res = await fetch(MESH_URLS[world]);
  if (!res.ok) {
    throw new Error(`Failed to fetch room mesh ${world}: ${res.status}`);
  }
  return res.arrayBuffer();
}

export function uploadRoomMesh(
  gl: WebGL2RenderingContext,
  buffer: ArrayBuffer,
): RoomGpuMesh {
  const view = new DataView(buffer);
  const magic =
    String.fromCharCode(
      view.getUint8(0),
      view.getUint8(1),
      view.getUint8(2),
      view.getUint8(3),
    );
  if (magic !== "VRM1") {
    throw new Error(`Unsupported room mesh magic: ${magic}`);
  }
  const vertexCount = view.getUint32(4, true);
  const indexCount = view.getUint32(8, true);
  const vertexBytes = vertexCount * 32;
  const vertices = new Uint8Array(buffer, 16, vertexBytes);
  const indices = new Uint8Array(buffer, 16 + vertexBytes, indexCount * 4);

  const vao = gl.createVertexArray()!;
  const vbo = gl.createBuffer()!;
  const ibo = gl.createBuffer()!;

  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, vertices, gl.STATIC_DRAW);

  // layout(location=0) vec3 position, location=1 vec3 normal, location=2 vec2 surface
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 32, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 32, 12);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 2, gl.FLOAT, false, 32, 24);

  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);

  gl.bindVertexArray(null);
  gl.bindBuffer(gl.ARRAY_BUFFER, null);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);

  return {
    vao,
    vbo,
    ibo,
    indexCount,
    indexType: gl.UNSIGNED_INT,
    byteLength: buffer.byteLength,
  };
}

export function disposeRoomMesh(gl: WebGL2RenderingContext, mesh: RoomGpuMesh): void {
  gl.deleteVertexArray(mesh.vao);
  gl.deleteBuffer(mesh.vbo);
  gl.deleteBuffer(mesh.ibo);
}

export class RoomCache {
  private readonly gl: WebGL2RenderingContext;
  private readonly meshes = new Map<World, RoomGpuMesh>();
  private readonly pending = new Map<World, Promise<void>>();
  private loader: MeshLoader;

  constructor(gl: WebGL2RenderingContext, loader: MeshLoader = defaultMeshLoader) {
    this.gl = gl;
    this.loader = loader;
  }

  setLoader(loader: MeshLoader): void {
    this.loader = loader;
  }

  get(world: World): RoomGpuMesh | undefined {
    return this.meshes.get(world);
  }

  prepare(world: World): Promise<void> {
    if (this.meshes.has(world)) return Promise.resolve();
    const existing = this.pending.get(world);
    if (existing) return existing;
    const p = this.loader(world).then((buf) => {
      if (!this.meshes.has(world)) {
        this.meshes.set(world, uploadRoomMesh(this.gl, buf));
      }
      this.pending.delete(world);
    });
    this.pending.set(world, p);
    return p;
  }

  dispose(): void {
    for (const mesh of this.meshes.values()) {
      disposeRoomMesh(this.gl, mesh);
    }
    this.meshes.clear();
    this.pending.clear();
  }
}
