//! Writes what is made of simple shapes as a model with bones, in one file.
import * as THREE from "three";

export type Triple = [number, number, number];
export interface Bone {
  name: string;
  above: number | null;
  at: Triple;
}
interface Corner {
  at: Triple;
  normal: Triple;
  bone: number;
}
export const round = (v: number) => Math.round(v * 1e5) / 1e5 + 0;
export function flat(g: THREE.BufferGeometry): THREE.BufferGeometry {
  const out = g.toNonIndexed();
  out.computeVertexNormals();
  return out;
}
export class Shapes {
  /** By material, three corners for each triangle. */
  private triangles = new Map<string, Corner[]>();
  /** Shapes are added at this many times their size. */
  constructor(
    private bones: Bone[],
    private scale = 1,
  ) {}
  /** Adds a shape that goes with this bone, moved to where the bone is. */
  add(
    geometry: THREE.BufferGeometry,
    bone: number,
    material: string | ((middle: THREE.Vector3) => string),
  ): void {
    const g = geometry.index ? geometry.toNonIndexed() : geometry;
    const [at, normal] = [g.getAttribute("position"), g.getAttribute("normal")];
    const [x, y, z] = this.bones[bone]!.at;
    for (let i = 0; i < at.count; i += 3) {
      const corners = [i, i + 1, i + 2].map((k) => new THREE.Vector3().fromBufferAttribute(at, k));
      const [a, b, c] = corners as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
      if (b.clone().sub(a).cross(c.clone().sub(a)).length() < 1e-9) continue;
      const middle = a.clone().add(b).add(c).divideScalar(3);
      const name = typeof material === "string" ? material : material(middle);
      if (!this.triangles.has(name)) this.triangles.set(name, []);
      for (const [k, v] of corners.entries()) {
        const n = new THREE.Vector3().fromBufferAttribute(normal, i + k);
        const [px, py, pz] = [v.x, v.y, v.z].map((v) => round(v * this.scale)) as Triple;
        this.triangles.get(name)!.push({
          at: [round(px + x), round(py + y), round(pz + z)],
          normal: [round(n.x), round(n.y), round(n.z)],
          bone,
        });
      }
    }
  }
  /** Its triangles: where their corners are, and the bone they go with. */
  *surface(): Generator<{ material: string; corners: THREE.Vector3[]; bone: number }> {
    for (const [material, all] of this.triangles)
      for (let i = 0; i < all.length; i += 3) {
        const three = all.slice(i, i + 3);
        yield { material, corners: three.map((c) => new THREE.Vector3(...c.at)), bone: three[0]!.bone };
      }
  }
  materials(): string[] {
    return [...this.triangles.keys()].sort();
  }
  /** All of it as a .glb file, whose mesh is `called` this. */
  file(called: string): Blob {
    const { bones } = this;
    const chunks: Uint8Array[] = [];
    let size = 0;
    const [bufferViews, accessors]: [object[], object[]] = [[], []];
    const store = (data: Float32Array | Uint16Array | Uint8Array, type: string, count: number, more = {}): number => {
      const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
      const padded = new Uint8Array((bytes.length + 3) & ~3);
      padded.set(bytes);
      bufferViews.push({ buffer: 0, byteOffset: size, byteLength: bytes.length });
      chunks.push(padded);
      size += padded.length;
      const componentType = data instanceof Float32Array ? 5126 : data instanceof Uint16Array ? 5123 : 5121;
      accessors.push({ bufferView: bufferViews.length - 1, componentType, type, count, ...more });
      return accessors.length - 1;
    };
    const materials = this.materials();
    const primitives = materials.map((name, material) => {
      const [corners, places, indices]: [Corner[], Map<string, number>, number[]] = [[], new Map(), []];
      for (const c of this.triangles.get(name)!) {
        const key = JSON.stringify(c);
        if (!places.has(key)) places.set(key, corners.push(c) - 1);
        indices.push(places.get(key)!);
      }
      const n = corners.length;
      const all = (k: 0 | 1 | 2) => corners.map((c) => c.at[k]);
      const bounds = {
        min: [Math.min(...all(0)), Math.min(...all(1)), Math.min(...all(2))].map(Math.fround),
        max: [Math.max(...all(0)), Math.max(...all(1)), Math.max(...all(2))].map(Math.fround),
      };
      return {
        material,
        indices: store(new Uint16Array(indices), "SCALAR", indices.length),
        attributes: {
          POSITION: store(new Float32Array(corners.flatMap((c) => c.at)), "VEC3", n, bounds),
          NORMAL: store(new Float32Array(corners.flatMap((c) => c.normal)), "VEC3", n),
          JOINTS_0: store(new Uint8Array(corners.flatMap((c) => [c.bone, 0, 0, 0])), "VEC4", n),
          WEIGHTS_0: store(new Float32Array(corners.flatMap(() => [1, 0, 0, 0])), "VEC4", n),
        },
      };
    });
    const nodes = bones.map(({ name, above, at }, i) => {
      const from = above === null ? [0, 0, 0] : bones[above]!.at;
      const children = bones.flatMap((b, k) => (b.above === i ? [k] : []));
      return { name, translation: at.map((v, k) => round(v - from[k]!)), ...(children.length ? { children } : {}) };
    });
    const binds = bones.flatMap(({ at: [x, y, z] }) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1]);
    const gltf = {
      asset: { version: "2.0", generator: "veron" },
      scene: 0,
      scenes: [{ nodes: [...bones.flatMap((b, i) => (b.above === null ? [i] : [])), bones.length] }],
      nodes: [...nodes, { name: called, mesh: 0, skin: 0 }],
      skins: [{ joints: bones.map((_, i) => i), inverseBindMatrices: store(new Float32Array(binds), "MAT4", bones.length) }],
      materials: materials.map((name) => ({ name })),
      meshes: [{ name: called, primitives }],
      accessors,
      bufferViews,
      buffers: [{ byteLength: size }],
    };
    const text = new TextEncoder().encode(JSON.stringify(gltf));
    const json = new Uint8Array((text.length + 3) & ~3).fill(0x20);
    json.set(text);
    const words = (...v: number[]) => new Uint8Array(new Uint32Array(v).buffer);
    return new Blob([
      words(0x46546c67, 2, 28 + json.length + size),
      words(json.length, 0x4e4f534a),
      json,
      words(size, 0x004e4942),
      ...chunks,
    ] as BlobPart[]);
  }
}
