//! src/avatar/model.rs: a .glb file, glTF 2.0 without extensions. All its
//! meshes are one, all its bones are one tree, and of its materials only the
//! names matter: avatar.json says how each looks.
import { type Point, cross, dot } from "../ui/geom.ts";
import { unit } from "./turn.ts";

/** The most of each that a model has. */
export const BONES = 256;
const VERTICES = 200_000;
const TRIANGLES = 300_000;
const MORPHS = 256;
/** Position and normal. */
export const CORNER = 6;
/** Bytes of what never changes of a vertex: where in the picture it is, its
 *  bones and their shares of 255. */
export const REST = 16;

export interface Bone {
  name: string;
  above: number | null;
  /** Where it is at rest. */
  at: Point;
}
export interface Part {
  material: string;
  corners: Float32Array<ArrayBuffer>;
  rest: Uint8Array<ArrayBuffer>;
  indices: Uint32Array<ArrayBuffer>;
  /** By the model's morphs, the vertices each moves and by how much. */
  moved: Moved[];
}
export interface Moved {
  at: Uint32Array;
  by: Float32Array;
}
export interface Model {
  /** Each after the one above it. */
  bones: Bone[];
  parts: Part[];
  morphs: string[];
}
const NOTHING: Moved = { at: new Uint32Array(), by: new Float32Array() };

interface Within {
  bufferView: number;
  byteOffset?: number;
  componentType?: number;
}
interface Accessor {
  bufferView?: number;
  byteOffset?: number;
  componentType: number;
  normalized?: boolean;
  count: number;
  type: string;
  sparse?: { count: number; indices: Within; values: Within };
}
interface Primitive {
  attributes: Record<string, number>;
  indices?: number;
  material?: number;
  mode?: number;
  targets?: Record<string, number>[];
}
interface Json {
  extensionsRequired?: string[];
  bufferViews?: { byteOffset?: number; byteLength: number; byteStride?: number }[];
  accessors?: Accessor[];
  nodes?: { name?: string; children?: number[]; mesh?: number; skin?: number }[];
  skins?: { joints: number[]; inverseBindMatrices: number }[];
  materials?: { name?: string }[];
  meshes?: { primitives: Primitive[]; extras?: { targetNames?: string[] } }[];
}
const EACH: Record<string, number> = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 };
const GET: Record<number, [size: number, most: number, get: (v: DataView, at: number) => number]> = {
  5120: [1, 127, (v, at) => v.getInt8(at)],
  5121: [1, 255, (v, at) => v.getUint8(at)],
  5122: [2, 32767, (v, at) => v.getInt16(at, true)],
  5123: [2, 65535, (v, at) => v.getUint16(at, true)],
  5125: [4, 4294967295, (v, at) => v.getUint32(at, true)],
  5126: [4, 0, (v, at) => v.getFloat32(at, true)],
};
function need<T>(what: T | undefined, why: string): T {
  if (what === undefined) throw new Error(why);
  return what;
}
class Glb {
  readonly json: Json;
  private bytes: DataView;
  constructor(file: Uint8Array) {
    const view = new DataView(file.buffer, file.byteOffset, file.byteLength);
    if (view.getUint32(0, true) !== 0x46546c67) throw new Error("it is not a .glb file");
    if (view.getUint32(4, true) !== 2) throw new Error("it is not glTF 2.0");
    const chunk = (at: number, kind: number): Uint8Array => {
      const size = view.getUint32(at, true);
      if (view.getUint32(at + 4, true) !== kind) throw new Error("a chunk is missing");
      if (at + 8 + size > file.byteLength) throw new Error("the file is cut short");
      return file.subarray(at + 8, at + 8 + size);
    };
    const json = chunk(12, 0x4e4f534a);
    const rest = chunk(20 + json.byteLength, 0x004e4942);
    this.json = JSON.parse(new TextDecoder().decode(json));
    this.bytes = new DataView(rest.buffer, rest.byteOffset, rest.byteLength);
    if (this.json.extensionsRequired?.length)
      throw new Error(`it needs ${this.json.extensionsRequired}; save it without`);
  }
  accessor(i: number): Accessor {
    return need(this.json.accessors?.[i], "an accessor is missing");
  }
  /** Numbers of one kind from a view into `out`. */
  private copy(w: Within, a: Accessor, count: number, each: number, out: Float64Array): void {
    const view = need(this.json.bufferViews?.[w.bufferView], "a view is missing");
    const [size, most, get] = need(GET[w.componentType ?? a.componentType], "no type of number");
    const from = (view.byteOffset ?? 0) + (w.byteOffset ?? 0);
    const stride = (w === (a as Within) && view.byteStride) || size * each;
    for (let i = 0; i < count; i++)
      for (let k = 0; k < each; k++) {
        const v = get(this.bytes, from + i * stride + k * size);
        out[i * each + k] = a.normalized && most ? Math.max(v / most, -1) : v;
      }
  }
  sparse(a: Accessor, each: number): { at: Float64Array; values: Float64Array } {
    const { count, indices, values } = a.sparse!;
    if (count > a.count) throw new Error("a sparse accessor has too much");
    const out = { at: new Float64Array(count), values: new Float64Array(count * each) };
    this.copy(indices, { ...a, normalized: false }, count, 1, out.at);
    this.copy({ ...values, componentType: a.componentType }, a, count, each, out.values);
    return out;
  }
  read(i: number, each: number, most: number): Float64Array {
    const a = this.accessor(i);
    if (EACH[a.type] !== each) throw new Error(`an accessor is of ${a.type}`);
    if (a.count > most) throw new Error(`it has ${a.count} of something, over ${most}`);
    const out = new Float64Array(a.count * each);
    if (a.bufferView !== undefined) this.copy(a as Within, a, a.count, each, out);
    if (a.sparse) {
      const { at, values } = this.sparse(a, each);
      at.forEach((to, k) => out.set(values.subarray(k * each, (k + 1) * each), to * each));
    }
    return out;
  }
  /** The vertices a morph moves, and how. */
  moved(target: Record<string, number>, count: number): Moved {
    const out = new Map<number, number[]>();
    for (const [name, from] of [["POSITION", 0], ["NORMAL", 3]] as const) {
      const i = target[name];
      if (i === undefined) continue;
      const a = this.accessor(i);
      if (a.count !== count) throw new Error(`a morph has ${a.count} vertices of ${count}`);
      const few = a.sparse && a.bufferView === undefined ? this.sparse(a, 3) : null;
      const values = few?.values ?? this.read(i, 3, count);
      for (let k = 0; k * 3 < values.length; k++) {
        const v = values.subarray(k * 3, k * 3 + 3);
        if (!v.some((v) => Math.abs(v) > 1e-6)) continue;
        const at = few ? few.at[k]! : k;
        if (at >= count) throw new Error("a morph moves a vertex that is not there");
        let by = out.get(at);
        if (!by) out.set(at, (by = [0, 0, 0, 0, 0, 0]));
        [by[from], by[from + 1], by[from + 2]] = [v[0]!, v[1]!, v[2]!];
      }
    }
    return { at: Uint32Array.from(out.keys()), by: Float32Array.from([...out.values()].flat()) };
  }
}
/** Shares of 255 that add up to it. */
function shares(weights: Float64Array): number[] {
  const all = [...weights].map((w) => Math.max(w, 0) || 0);
  const sum = all.reduce((a, b) => a + b, 0);
  if (sum < 1e-6) return [255, 0, 0, 0];
  const out = all.map((w) => Math.round((w / sum) * 255));
  // The last of the largest, as in Rust.
  const most = out.lastIndexOf(Math.max(...out));
  out[most]! += 255 - out.reduce((a, b) => a + b, 0);
  return out;
}
/** Where a bind matrix, columns first, has its bone. */
function origin(m: Float64Array): Point {
  const c = (i: number): Point => [m[i * 4]!, m[i * 4 + 1]!, m[i * 4 + 2]!];
  const [x, y, z, t] = [c(0), c(1), c(2), c(3)];
  const yz = cross(y, z);
  const whole = dot(x, yz);
  const at = [yz, cross(z, x), cross(x, y)].map((v) => -dot(v, t) / whole) as Point;
  if (!at.every((v) => Math.abs(v) < 100)) throw new Error("a bone is nowhere");
  return at;
}
export function read(file: Uint8Array): Model {
  const glb = new Glb(file);
  const { nodes = [], skins = [], meshes = [], materials = [] } = glb.json;
  const over: (number | undefined)[] = nodes.map(() => undefined);
  nodes.forEach((n, i) => n.children?.forEach((child) => (over[child] = i)));
  const places = new Map<number, Point>();
  for (const skin of skins) {
    const binds = glb.read(skin.inverseBindMatrices, 16, BONES);
    skin.joints.forEach((joint, i) => {
      need(nodes[joint], "a bone is missing");
      if (binds.length < (i + 1) * 16) throw new Error("a skin has too few matrices");
      places.set(joint, origin(binds.subarray(i * 16, (i + 1) * 16)));
    });
  }
  if (!places.size) throw new Error("it has no bones");
  if (places.size > BONES) throw new Error(`it has ${places.size} bones, over ${BONES}`);
  const depth = (node: number): number => {
    let n = 0;
    for (let at = over[node]; at !== undefined; at = over[at])
      if (++n > nodes.length) throw new Error("its nodes go round in a circle");
    return n;
  };
  const order = [...places.keys()].map((node) => [depth(node), node] as const);
  order.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const index = new Map(order.map(([, node], i) => [node, i]));
  const bones = order.map(([, node]): Bone => {
    let above = over[node];
    while (above !== undefined && !index.has(above)) above = over[above];
    return {
      name: nodes[node]!.name ?? "",
      above: above === undefined ? null : index.get(above)!,
      at: places.get(node)!,
    };
  });
  if (new Set(bones.map((b) => b.name)).size < bones.length)
    throw new Error("two bones have one name");

  const morphs: string[] = [];
  const parts: Part[] = [];
  let vertices = 0;
  for (const node of nodes) {
    if (node.mesh === undefined) continue;
    const mesh = need(meshes[node.mesh], "a mesh is missing");
    const skin = need(skins[node.skin ?? -1], `mesh ${node.name} follows no bones`);
    for (const p of mesh.primitives) {
      if ((p.mode ?? 4) !== 4) throw new Error("it has something else than triangles");
      const get = (name: string, each: number) =>
        glb.read(need(p.attributes[name], `a mesh has no ${name}`), each, VERTICES);
      const [at, normals] = [get("POSITION", 3), get("NORMAL", 3)];
      const count = at.length / 3;
      if (!at.every((v) => Math.abs(v) < 100)) throw new Error("a vertex is out of reach");
      const uv = "TEXCOORD_0" in p.attributes ? get("TEXCOORD_0", 2) : new Float64Array(count * 2);
      const [joints, weights] = [get("JOINTS_0", 4), get("WEIGHTS_0", 4)];
      if (normals.length !== at.length || uv.length !== count * 2) throw new Error("a mesh is uneven");
      if (joints.length !== count * 4 || weights.length !== count * 4) throw new Error("a mesh is uneven");
      const corners = new Float32Array(count * CORNER);
      const rest = new DataView(new ArrayBuffer(count * REST));
      for (let i = 0; i < count; i++) {
        const normal = unit([normals[i * 3]!, normals[i * 3 + 1]!, normals[i * 3 + 2]!]);
        corners.set([at[i * 3]!, at[i * 3 + 1]!, at[i * 3 + 2]!, ...normal], i * CORNER);
        rest.setFloat32(i * REST, uv[i * 2]!, true);
        rest.setFloat32(i * REST + 4, uv[i * 2 + 1]!, true);
        const share = shares(weights.subarray(i * 4, i * 4 + 4));
        for (let k = 0; k < 4; k++) {
          const joint = need(skin.joints[joints[i * 4 + k]!], "a joint is missing");
          rest.setUint8(i * REST + 8 + k, index.get(joint)!);
          rest.setUint8(i * REST + 12 + k, share[k]!);
        }
      }
      const indices =
        p.indices === undefined
          ? Uint32Array.from({ length: count }, (_, i) => i)
          : Uint32Array.from(glb.read(p.indices, 1, TRIANGLES * 3));
      if (!indices.length || indices.length % 3) throw new Error("a mesh has no triangles");
      if (!indices.every((i) => i < count)) throw new Error("an index is too high");
      if ((p.targets?.length ?? 0) > MORPHS) throw new Error(`it has over ${MORPHS} morphs`);
      const moved: Moved[] = [];
      p.targets?.forEach((target, i) => {
        const name = mesh.extras?.targetNames?.[i] ?? `${i}`;
        if (!morphs.includes(name)) morphs.push(name);
        moved[morphs.indexOf(name)] = glb.moved(target, count);
      });
      vertices += count;
      if (vertices > VERTICES) throw new Error(`it has over ${VERTICES} vertices`);
      const material = materials[p.material ?? -1]?.name ?? "";
      parts.push({ material, corners, rest: new Uint8Array(rest.buffer), indices, moved });
    }
  }
  if (!parts.length) throw new Error("there is nothing to see in it");
  for (const p of parts) p.moved = morphs.map((_, i) => p.moved[i] ?? NOTHING);
  return { bones, parts, morphs };
}
