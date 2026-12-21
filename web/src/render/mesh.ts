//! Loads `VRM2` room meshes (UV-packed, backface-oriented, spatially clustered)
//! and `worlds.json` metadata.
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

export const KIND_BAKED_SOLID = 0;
export const KIND_BAKED_RIM = 1;
export const KIND_CINEMA_DETAIL = 2;
export const KIND_PENTHOUSE_METAL = 3;
export const KIND_PENTHOUSE_GLOSS = 4;
export const KIND_PENTHOUSE_DECK_FLOOR = 5;
export const KIND_PENTHOUSE_TEAK_WOOD = 6;
export const KIND_PENTHOUSE_OAK_FLOOR = 7;
export const KIND_PENTHOUSE_OAK = 8;
export const KIND_PENTHOUSE_STONE = 9;
export const KIND_PENTHOUSE_EXT_TEXTILE = 10;
export const KIND_PENTHOUSE_TEXTILE = 11;
export const KIND_PENTHOUSE_WOOL = 12;
export const KIND_PENTHOUSE_PAD = 13;
export const KIND_PENTHOUSE_BEDDING = 14;
export const KIND_PENTHOUSE_PRINT = 15;
export const KIND_EMISSIVE_CINEMA = 16;
export const KIND_CINEMA_LENS = 17;
export const KIND_CINEMA_CURTAIN = 18;
export const KIND_PENTHOUSE_BEACON = 19;
export const KIND_PENTHOUSE_LED = 20;
export const KIND_PENTHOUSE_BEZEL = 21;
export const KIND_PENTHOUSE_TOWER = 22;
export const KIND_PENTHOUSE_STREETS = 23;
export const KIND_PENTHOUSE_DOME = 24;

export const ZONE_SHARED = 0;
export const ZONE_OUTSIDE = 1;
export const ZONE_LIVING = 2;
export const ZONE_BEDROOM = 3;

export const LAYER_FG = 0;
export const LAYER_ENCLOSURE = 1;
export const LAYER_OUTSIDE_FAR = 2;
export const LAYER_SKY = 3;

export interface MeshCluster {
  indexOffset: number;
  indexByteOffset: number;
  indexCount: number;
  kind: number;
  zone: number;
  layer: number;
  usesAtlas: boolean;
  minX: number;
  minY: number;
  minZ: number;
  maxX: number;
  maxY: number;
  maxZ: number;
  cx: number;
  cy: number;
  cz: number;
}

export interface RoomGpuMesh {
  world: World;
  vao: WebGLVertexArrayObject;
  vbo: WebGLBuffer;
  ibo: WebGLBuffer;
  vertexCount: number;
  indexCount: number;
  indexType: number;
  indexBytes: number;
  atlasW: number;
  atlasH: number;
  clusters: MeshCluster[];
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
  world: World,
  buffer: ArrayBuffer,
): RoomGpuMesh {
  const view = new DataView(buffer);
  const magic = String.fromCharCode(
    view.getUint8(0),
    view.getUint8(1),
    view.getUint8(2),
    view.getUint8(3),
  );
  if (magic !== "VRM3") {
    throw new Error(`Unsupported room mesh magic: ${magic} (expected VRM3)`);
  }
  const vertexCount = view.getUint32(4, true);
  const indexCount = view.getUint32(8, true);
  const clusterCount = view.getUint32(12, true);
  const atlasW = view.getUint32(16, true);
  const atlasH = view.getUint32(20, true);
  const flags = view.getUint32(24, true);
  const useU16 = (flags & 1) !== 0;
  const indexBytes = useU16 ? 2 : 4;
  const indexType = useU16 ? gl.UNSIGNED_SHORT : gl.UNSIGNED_INT;

  let offset = 32;
  const clusters: MeshCluster[] = [];
  for (let i = 0; i < clusterCount; i++) {
    const indexOffset = view.getUint32(offset, true);
    const count = view.getUint32(offset + 4, true);
    const kind = view.getUint8(offset + 8);
    const zone = view.getUint8(offset + 9);
    const layer = view.getUint8(offset + 10);
    const cFlags = view.getUint8(offset + 11);
    const minX = view.getFloat32(offset + 12, true);
    const minY = view.getFloat32(offset + 16, true);
    const minZ = view.getFloat32(offset + 20, true);
    const maxX = view.getFloat32(offset + 24, true);
    const maxY = view.getFloat32(offset + 28, true);
    const maxZ = view.getFloat32(offset + 32, true);
    clusters.push({
      indexOffset,
      indexByteOffset: indexOffset * indexBytes,
      indexCount: count,
      kind,
      zone,
      layer,
      usesAtlas: (cFlags & 1) !== 0,
      minX, minY, minZ, maxX, maxY, maxZ,
      cx: 0.5 * (minX + maxX),
      cy: 0.5 * (minY + maxY),
      cz: 0.5 * (minZ + maxZ),
    });
    offset += 36;
  }

  // Unpack SoA VRM3 vertex streams into an interleaved 32-byte GPU VBO (<2 ms).
  const px = new Float32Array(buffer, offset, vertexCount); offset += vertexCount * 4;
  const py = new Float32Array(buffer, offset, vertexCount); offset += vertexCount * 4;
  const pz = new Float32Array(buffer, offset, vertexCount); offset += vertexCount * 4;
  const nx = new Int16Array(buffer, offset, vertexCount);   offset += vertexCount * 2;
  const ny = new Int16Array(buffer, offset, vertexCount);   offset += vertexCount * 2;
  const nz = new Int16Array(buffer, offset, vertexCount);   offset += vertexCount * 2;
  const ax = new Int16Array(buffer, offset, vertexCount);   offset += vertexCount * 2;
  const au = new Uint16Array(buffer, offset, vertexCount);  offset += vertexCount * 2;
  const av = new Uint16Array(buffer, offset, vertexCount);  offset += vertexCount * 2;
  const fu = new Uint16Array(buffer, offset, vertexCount);  offset += vertexCount * 2;
  const fv = new Uint16Array(buffer, offset, vertexCount);  offset += vertexCount * 2;
  const mat = new Uint8Array(buffer, offset, vertexCount);
  offset += (vertexCount + 3) & ~3;
  const indices = new Uint8Array(buffer, offset, indexCount * indexBytes);

  const interleaved = new ArrayBuffer(vertexCount * 32);
  const f32 = new Float32Array(interleaved);
  const i16 = new Int16Array(interleaved);
  const u16 = new Uint16Array(interleaved);
  const u8 = new Uint8Array(interleaved);
  for (let i = 0; i < vertexCount; i++) {
    const fBase = i * 8;
    f32[fBase] = px[i]!;
    f32[fBase + 1] = py[i]!;
    f32[fBase + 2] = pz[i]!;
    const sBase = i * 16;
    i16[sBase + 6] = nx[i]!;
    i16[sBase + 7] = ny[i]!;
    i16[sBase + 8] = nz[i]!;
    i16[sBase + 9] = ax[i]!;
    u16[sBase + 10] = au[i]!;
    u16[sBase + 11] = av[i]!;
    u16[sBase + 12] = fu[i]!;
    u16[sBase + 13] = fv[i]!;
    const bBase = i * 32;
    u8[bBase + 28] = mat[i]!;
    u8[bBase + 29] = pz[i]! > 4.02 ? 1 : 0;
  }

  const vao = gl.createVertexArray()!;
  const vbo = gl.createBuffer()!;
  const ibo = gl.createBuffer()!;

  gl.bindVertexArray(vao);
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, interleaved, gl.STATIC_DRAW);

  // VRM2 32-byte packed vertex layout:
  // 0: vec3 pos (f32 x 3, off 0)
  // 1: vec4 normAux (i16 x 4 snorm, off 12)
  // 2: vec2 atlasUv (u16 x 2 unorm, off 20)
  // 3: vec2 filmUv (u16 x 2 unorm, off 24)
  // 4: vec4 meta (u8 x 4 unorm, off 28)
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 32, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 4, gl.SHORT, true, 32, 12);
  gl.enableVertexAttribArray(2);
  gl.vertexAttribPointer(2, 2, gl.UNSIGNED_SHORT, true, 32, 20);
  gl.enableVertexAttribArray(3);
  gl.vertexAttribPointer(3, 2, gl.UNSIGNED_SHORT, true, 32, 24);
  gl.enableVertexAttribArray(4);
  gl.vertexAttribPointer(4, 4, gl.UNSIGNED_BYTE, true, 32, 28);

  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);

  gl.bindVertexArray(null);
  gl.bindBuffer(gl.ARRAY_BUFFER, null);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, null);

  return {
    world,
    vao,
    vbo,
    ibo,
    vertexCount,
    indexCount,
    indexType,
    indexBytes,
    atlasW,
    atlasH,
    clusters,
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
  private onUploaded?: (mesh: RoomGpuMesh) => void;

  constructor(
    gl: WebGL2RenderingContext,
    loader: MeshLoader = defaultMeshLoader,
    onUploaded?: (mesh: RoomGpuMesh) => void,
  ) {
    this.gl = gl;
    this.loader = loader;
    this.onUploaded = onUploaded;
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
        const mesh = uploadRoomMesh(this.gl, world, buf);
        this.meshes.set(world, mesh);
        this.onUploaded?.(mesh);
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
