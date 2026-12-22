//! Reading a .glb file: glTF 2.0 with everything in one file, without
//! extensions. All its meshes are one, all its bones are one tree, and of its
//! materials only the names matter: avatar.json says how each looks.
use super::turn::{Point, add, unit};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

/// The most of each that a model has.
pub const BONES: usize = 256;
const VERTICES: usize = 200_000;
const TRIANGLES: usize = 300_000;
const MORPHS: usize = 256;

#[derive(Debug)]
pub struct Model {
    /// Each after the one above it.
    pub bones: Vec<Bone>,
    pub parts: Vec<Part>,
    pub morphs: Vec<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub above: Option<usize>,
    /// Where it is at rest.
    pub at: Point,
}
/// Position, then normal.
pub type Corner = [f32; 6];
/// What never changes of a vertex.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rest {
    pub uv: [f32; 2],
    pub bones: [u8; 4],
    /// They add up to 255.
    pub weights: [u8; 4],
}
#[derive(Debug)]
pub struct Part {
    pub material: String,
    pub corners: Vec<Corner>,
    pub rest: Vec<Rest>,
    pub indices: Vec<u32>,
    /// By the model's morphs, the vertices each moves.
    pub moved: Vec<Vec<(u32, Corner)>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct Json {
    extensions_required: Vec<String>,
    buffer_views: Vec<View>,
    accessors: Vec<Accessor>,
    nodes: Vec<Node>,
    skins: Vec<Skin>,
    materials: Vec<Named>,
    meshes: Vec<Mesh>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct View {
    #[serde(default)]
    buffer: usize,
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
    byte_stride: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    #[serde(default)]
    normalized: bool,
    count: usize,
    #[serde(rename = "type")]
    kind: String,
    sparse: Option<Sparse>,
}
#[derive(Deserialize)]
struct Sparse {
    count: usize,
    indices: Within,
    values: Within,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Within {
    buffer_view: usize,
    #[serde(default)]
    byte_offset: usize,
    component_type: Option<u32>,
}
#[derive(Deserialize)]
struct Node {
    #[serde(default)]
    name: String,
    #[serde(default)]
    children: Vec<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Skin {
    joints: Vec<usize>,
    inverse_bind_matrices: usize,
}
#[derive(Deserialize)]
struct Named {
    #[serde(default)]
    name: String,
}
#[derive(Deserialize)]
struct Mesh {
    primitives: Vec<Primitive>,
    #[serde(default)]
    extras: Option<Extras>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Extras {
    #[serde(default)]
    target_names: Vec<String>,
}
#[derive(Deserialize)]
struct Primitive {
    attributes: BTreeMap<String, usize>,
    indices: Option<usize>,
    material: Option<usize>,
    #[serde(default = "triangles")]
    mode: u32,
    #[serde(default)]
    targets: Vec<BTreeMap<String, usize>>,
}
fn triangles() -> u32 {
    4
}
struct Glb<'a> {
    json: Json,
    bytes: &'a [u8],
}
/// Bytes in a component.
fn wide(component: u32) -> Result<usize> {
    Ok(match component {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => bail!("{other} is no component type"),
    })
}
fn word(bytes: &[u8], at: usize) -> Result<u32> {
    let word = bytes.get(at..at + 4).context("the file is cut short")?;
    Ok(u32::from_le_bytes(word.try_into().unwrap()))
}
impl<'a> Glb<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        ensure!(bytes.starts_with(b"glTF"), "it is not a .glb file");
        ensure!(word(bytes, 4)? == 2, "it is not glTF 2.0");
        let chunk = |at: usize, kind: &[u8]| -> Result<(&'a [u8], usize)> {
            let length = word(bytes, at)? as usize;
            ensure!(
                bytes.get(at + 4..at + 8) == Some(kind),
                "a chunk is missing"
            );
            let end = (at + 8)
                .checked_add(length)
                .context("the file is cut short")?;
            Ok((
                bytes.get(at + 8..end).context("the file is cut short")?,
                end,
            ))
        };
        let (json, end) = chunk(12, b"JSON")?;
        let (bytes, _) = chunk(end, b"BIN\0")?;
        let json: Json = serde_json::from_slice(json)?;
        let extensions = &json.extensions_required;
        ensure!(
            extensions.is_empty(),
            "it needs {extensions:?}; save it without"
        );
        Ok(Self { json, bytes })
    }
    fn within(&self, view: usize, from: usize) -> Result<(&'a [u8], Option<usize>)> {
        let v = self
            .json
            .buffer_views
            .get(view)
            .context("a view is missing")?;
        ensure!(v.buffer == 0, "it has more than one buffer");
        let end = v.byte_offset.checked_add(v.byte_length);
        let all = end.and_then(|end| self.bytes.get(v.byte_offset..end));
        let rest = all.and_then(|b| b.get(from..));
        Ok((rest.context("a view is outside the file")?, v.byte_stride))
    }
    /// `N` numbers for each of what an accessor counts.
    fn read<const N: usize>(&self, accessor: usize, most: usize) -> Result<Vec<[f32; N]>> {
        let a = self
            .json
            .accessors
            .get(accessor)
            .context("an accessor is missing")?;
        let each = match &*a.kind {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => bail!("{other:?} is no type of accessor"),
        };
        ensure!(each == N, "an accessor is of {:?}", a.kind);
        ensure!(
            a.count <= most,
            "it has {} of something, over {most}",
            a.count
        );
        let size = wide(a.component_type)?;
        let mut out = vec![[0.; N]; a.count];
        if let Some(view) = a.buffer_view {
            let (bytes, stride) = self.within(view, a.byte_offset)?;
            let stride = stride.unwrap_or(size * N);
            for (i, out) in out.iter_mut().enumerate() {
                let one = bytes.get(i * stride..i * stride + size * N);
                *out = numbers(one.context("an accessor is outside its view")?, a)
            }
        }
        if let Some(s) = &a.sparse {
            for (at, value) in self.sparse::<N>(a, s)? {
                *out.get_mut(at).context("a sparse index is too high")? = value
            }
        }
        Ok(out)
    }
    fn sparse<const N: usize>(&self, a: &Accessor, s: &Sparse) -> Result<Vec<(usize, [f32; N])>> {
        ensure!(s.count <= a.count, "a sparse accessor has too much");
        let kind = s
            .indices
            .component_type
            .context("sparse indices of no type")?;
        let (ways, sizes) = (wide(kind)?, wide(a.component_type)? * N);
        let (at, _) = self.within(s.indices.buffer_view, s.indices.byte_offset)?;
        let (values, _) = self.within(s.values.buffer_view, s.values.byte_offset)?;
        (0..s.count)
            .map(|i| {
                let at = at.get(i * ways..(i + 1) * ways);
                let value = values.get(i * sizes..(i + 1) * sizes);
                let (at, value) = at.zip(value).context("a sparse accessor is cut short")?;
                Ok((whole(at) as usize, numbers(value, a)))
            })
            .collect()
    }
    /// The vertices a morph moves, and how.
    fn moved(&self, target: &BTreeMap<String, usize>, count: usize) -> Result<Vec<(u32, Corner)>> {
        let mut out = BTreeMap::<u32, Corner>::new();
        for (name, from) in [("POSITION", 0), ("NORMAL", 3)] {
            let Some(&accessor) = target.get(name) else {
                continue;
            };
            let a = self
                .json
                .accessors
                .get(accessor)
                .context("a morph is missing")?;
            ensure!(
                a.count == count,
                "a morph has {} vertices of {count}",
                a.count
            );
            let values: Vec<(usize, Point)> = match (&a.sparse, a.buffer_view) {
                (Some(s), None) => {
                    ensure!(a.kind == "VEC3", "a morph is of {:?}", a.kind);
                    self.sparse(a, s)?
                }
                _ => self
                    .read(accessor, count)?
                    .into_iter()
                    .enumerate()
                    .collect(),
            };
            for (i, v) in values {
                ensure!(i < count, "a morph moves a vertex that is not there");
                if v.iter().any(|v| v.abs() > 1e-6) {
                    out.entry(i as u32).or_default()[from..from + 3].copy_from_slice(&v)
                }
            }
        }
        Ok(out.into_iter().collect())
    }
}
fn whole(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |n, b| n << 8 | *b as u32)
}
fn numbers<const N: usize>(bytes: &[u8], a: &Accessor) -> [f32; N] {
    let size = bytes.len() / N;
    std::array::from_fn(|i| {
        let one = &bytes[i * size..(i + 1) * size];
        let n = whole(one);
        let (v, most) = match a.component_type {
            5126 => return f32::from_bits(n),
            5120 => (n as u8 as i8 as f32, 127.),
            5121 => (n as f32, 255.),
            5122 => (n as u16 as i16 as f32, 32767.),
            5123 => (n as f32, 65535.),
            _ => (n as f32, u32::MAX as f32),
        };
        if a.normalized { (v / most).max(-1.) } else { v }
    })
}
/// Shares of 255 that add up to it.
fn shares(weights: [f32; 4]) -> [u8; 4] {
    let sum: f32 = weights.iter().map(|w| w.max(0.)).sum();
    if sum.is_nan() || sum < 1e-6 {
        return [255, 0, 0, 0];
    }
    let mut out = weights.map(|w| (w.max(0.) / sum * 255.).round() as i32);
    let most = (0..4).max_by_key(|&i| out[i]).unwrap();
    out[most] += 255 - out.iter().sum::<i32>();
    out.map(|v| v as u8)
}
/// Where a bind matrix, columns first, has its bone.
fn origin(m: [f32; 16]) -> Option<Point> {
    // The inverse's origin: what the rotation and scale take to -t.
    let c = |i: usize| [m[i * 4], m[i * 4 + 1], m[i * 4 + 2]];
    let [x, y, z, t] = [c(0), c(1), c(2), c(3)];
    let (yz, zx, xy) = (cross(y, z), cross(z, x), cross(x, y));
    let whole = dot(x, yz);
    let at = [yz, zx, xy].map(|v| -dot(v, t) / whole);
    at.iter()
        .all(|v| v.is_finite() && v.abs() < 100.)
        .then_some(at)
}
use crate::geom::{cross, dot};

pub fn read(bytes: &[u8]) -> Result<Model> {
    let glb = Glb::new(bytes)?;
    let nodes = &glb.json.nodes;
    let mut over = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        for &child in &node.children {
            *over.get_mut(child).context("a node's child is missing")? = Some(i)
        }
    }
    // Every node that is a bone of some skin, those above first.
    let mut places = HashMap::<usize, Point>::new();
    for skin in &glb.json.skins {
        let binds = glb.read::<16>(skin.inverse_bind_matrices, BONES)?;
        ensure!(
            binds.len() >= skin.joints.len(),
            "a skin has too few matrices"
        );
        for (&joint, bind) in skin.joints.iter().zip(binds) {
            ensure!(joint < nodes.len(), "a bone is missing");
            places.insert(joint, origin(bind).context("a bone is nowhere")?);
        }
    }
    ensure!(!places.is_empty(), "it has no bones");
    ensure!(
        places.len() <= BONES,
        "it has {} bones, over {BONES}",
        places.len()
    );
    let depth = |mut node: usize| {
        let mut n = 0;
        while let Some(above) = over[node] {
            (node, n) = (above, n + 1);
            if n > nodes.len() {
                return None;
            }
        }
        Some(n)
    };
    let mut order = vec![];
    for &node in places.keys() {
        order.push((depth(node).context("its nodes go round in a circle")?, node))
    }
    order.sort();
    let index: HashMap<_, _> = order.iter().enumerate().map(|(i, v)| (v.1, i)).collect();
    let bones: Vec<_> = (order.iter())
        .map(|&(_, node)| {
            let above = std::iter::successors(over[node], |&n| over[n]);
            Bone {
                name: nodes[node].name.clone(),
                above: above.into_iter().find_map(|n| index.get(&n).copied()),
                at: places[&node],
            }
        })
        .collect();
    let mut names = std::collections::BTreeSet::new();
    for b in &bones {
        ensure!(names.insert(&b.name), "two bones are called {:?}", b.name)
    }

    let mut morphs: Vec<String> = vec![];
    let mut parts = vec![];
    for node in nodes {
        let Some(mesh) = node.mesh else { continue };
        let mesh = glb.json.meshes.get(mesh).context("a mesh is missing")?;
        let skin = node.skin.and_then(|s| glb.json.skins.get(s));
        let skin = skin.with_context(|| format!("mesh {:?} follows no bones", node.name))?;
        let names = mesh.extras.as_ref().map_or(&[][..], |e| &e.target_names);
        for p in &mesh.primitives {
            ensure!(p.mode == 4, "it has something else than triangles");
            let get = |name: &str| p.attributes.get(name).copied();
            let at = get("POSITION").context("a mesh has no positions")?;
            let at = glb.read::<3>(at, VERTICES)?;
            let count = at.len();
            let same = |n: usize| {
                ensure!(
                    n == count,
                    "a mesh has {n} of something for {count} vertices"
                );
                Ok(())
            };
            let normals = get("NORMAL").context("a mesh has no normals")?;
            let normals = glb.read::<3>(normals, VERTICES)?;
            let uv = match get("TEXCOORD_0") {
                Some(uv) => glb.read::<2>(uv, VERTICES)?,
                None => vec![[0.; 2]; count],
            };
            let joints = glb.read::<4>(get("JOINTS_0").context("it has no joints")?, VERTICES)?;
            let weights =
                glb.read::<4>(get("WEIGHTS_0").context("it has no weights")?, VERTICES)?;
            for n in [normals.len(), uv.len(), joints.len(), weights.len()] {
                same(n)?
            }
            let sound = |v: &[f32]| v.iter().all(|v| v.is_finite() && v.abs() < 100.);
            ensure!(at.iter().all(|v| sound(v)), "a vertex is out of reach");
            let rest = (0..count).map(|i| {
                let mut bones = [0; 4];
                for (bone, joint) in bones.iter_mut().zip(joints[i]) {
                    let joint = skin
                        .joints
                        .get(joint as usize)
                        .context("a joint is missing")?;
                    *bone = index[joint] as u8
                }
                Ok(Rest {
                    uv: uv[i],
                    bones,
                    weights: shares(weights[i]),
                })
            });
            let rest = rest.collect::<Result<_>>()?;
            let indices = match p.indices {
                Some(i) => {
                    let a = glb
                        .json
                        .accessors
                        .get(i)
                        .context("the indices are missing")?;
                    ensure!(
                        a.count <= TRIANGLES * 3,
                        "it has over {TRIANGLES} triangles"
                    );
                    // Through floats, which hold every index there may be.
                    let all = glb.read::<1>(i, TRIANGLES * 3)?;
                    all.into_iter().map(|[i]| i as u32).collect()
                }
                None => (0..count as u32).collect::<Vec<_>>(),
            };
            ensure!(
                indices.len() % 3 == 0 && !indices.is_empty(),
                "a mesh has no triangles"
            );
            ensure!(
                indices.iter().all(|&i| (i as usize) < count),
                "an index is too high"
            );
            ensure!(p.targets.len() <= MORPHS, "it has over {MORPHS} morphs");
            let mut moved = vec![];
            for (i, target) in p.targets.iter().enumerate() {
                let name = names.get(i).cloned().unwrap_or_else(|| i.to_string());
                let at = morphs.iter().position(|m| *m == name).unwrap_or_else(|| {
                    morphs.push(name);
                    morphs.len() - 1
                });
                moved.resize_with(moved.len().max(at + 1), Vec::new);
                moved[at] = glb.moved(target, count)?
            }
            let material = p.material.and_then(|m| glb.json.materials.get(m));
            let corners = at.iter().zip(&normals).map(|(at, normal)| {
                let [a, b, c] = add([0.; 3], *at, 1.);
                let [d, e, f] = unit(*normal);
                [a, b, c, d, e, f]
            });
            parts.push(Part {
                material: material.map(|m| m.name.clone()).unwrap_or_default(),
                corners: corners.collect(),
                rest,
                indices,
                moved,
            })
        }
    }
    ensure!(!parts.is_empty(), "there is nothing to see in it");
    let vertices: usize = parts.iter().map(|p| p.corners.len()).sum();
    ensure!(
        vertices <= VERTICES,
        "it has {vertices} vertices, over {VERTICES}"
    );
    for p in &mut parts {
        p.moved.resize_with(morphs.len(), Vec::new)
    }
    Ok(Model {
        bones,
        parts,
        morphs,
    })
}
