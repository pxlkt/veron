"""Turn a character in Blender into a Veron avatar folder (docs/AVATARS.md).

    blender -b --factory-startup --python-exit-code 1 --python sdk/blender.py -- recipe.json

The recipe says where things come from, by paths from where it is:

    {
      "avatar": "avatar.json",        the avatar.json to start from
      "out": "~/.local/share/veron/avatars/fox",
      "models": {
        "body.glb": {                 each model avatar.json names
          "blend": "fox.blend",       opened, never saved; or "fbx": "fox.fbx"
          "armature": "Armature",     needed if there are several
          "scale": {"Ear.L": 0.9},    bones to pose larger or smaller first
          "objects": {
            "Body": {
              "set": {"Claws": 1},    shape keys that are part of the design
              "without": ["Lens"],    materials to leave out
              "drape": 0.13           for a skirt: how thick a thigh is before its bone
            }
          }
        }
      },
      "pictures": {"body.jpg": {"from": "textures/body.png", "size": 1024, "quality": 90}}
    }

Shape keys and bones that avatar.json does not name are left out: what such a
bone moved goes to the nearest one above it that is kept. The body's capsules
and the eyes are measured where avatar.json does not give them.
"""
import json
import struct
import sys
from pathlib import Path

import bpy
import numpy as np

INFLUENCES = 4
FLOAT, USHORT, UINT, UBYTE = 5126, 5123, 5125, 5121
# The parts of a body that stop hair and hands, and the bone each reaches to.
LIMBS = [("upper_arm", "lower_arm"), ("lower_arm", "hand"), ("hand", None),
         ("upper_leg", "lower_leg"), ("lower_leg", "foot"), ("foot", "toes")]


def upright(v):
    """From Blender's axes to glTF's: y up, facing +z."""
    v = np.asarray(v, dtype=np.float64)
    return np.stack([v[..., 0], v[..., 2], -v[..., 1]], axis=-1)


# ---- What avatar.json names ----

def names(skeleton):
    """Every bone in a skeleton, however deep."""
    if isinstance(skeleton, str):
        return {skeleton}
    each = skeleton.values() if isinstance(skeleton, dict) else skeleton
    return set().union(*map(names, each)) if each else set()


def faces(face):
    """Every recipe of a face, each with `morphs` and `turns`."""
    yield from face.get("mouth", {}).values()
    yield from face.get("blink", {}).values()
    yield from face.get("expressions", [])


def wanted(avatar):
    face = avatar.get("face", {})
    morphs = {m for r in faces(face) for m in r.get("morphs", {})}
    bones = names(avatar["skeleton"]) | {b for r in faces(face) for b in r.get("turns", {})}
    for part in [avatar, *avatar.get("wardrobe", [])]:
        morphs |= set(part.get("morphs", {}))
        for spring in part.get("springs", []):
            bones |= set(spring["bones"])
    return morphs, bones


# ---- Reading Blender's meshes ----

def evaluated(obj, corners):
    """Where its vertices are, and which way its corners face."""
    bpy.context.view_layer.update()
    seen = obj.evaluated_get(bpy.context.evaluated_depsgraph_get())
    mesh = seen.to_mesh()
    if len(mesh.vertices) != len(obj.data.vertices) or len(mesh.loops) != corners:
        sys.exit(f"{obj.name}: a modifier changes how many vertices it has; apply it first")
    at = np.empty(len(mesh.vertices) * 3)
    mesh.vertices.foreach_get("co", at)
    normals = np.empty(corners * 3)
    mesh.corner_normals.foreach_get("vector", normals)
    m = np.array(obj.matrix_world)
    at = at.reshape(-1, 3) @ m[:3, :3].T + m[:3, 3]
    normals = normals.reshape(-1, 3) @ np.linalg.inv(m[:3, :3])
    seen.to_mesh_clear()
    return upright(at), upright(normals / np.linalg.norm(normals, axis=1, keepdims=True))


def smooth(v, low, high):
    v = np.clip((v - low) / (high - low), 0, 1)
    return v * v * (3 - 2 * v)


def drape(at, weights, where, armature, skeleton, thick):
    """Have the front of a skirt follow both legs, so that it lies across a lap
    instead of falling between the thighs."""
    m = np.array(armature.matrix_world)
    left, right = (skeleton[s]["upper_leg"] for s in ("left", "right"))
    hip = upright(m[:3, :3] @ np.array(armature.pose.bones[left].head) + m[:3, 3])
    # A leg at rest goes straight down.
    deep, out = hip[1] - at[:, 1], at[:, 2] - hip[2]
    # What stands out before a thigh would point up once its leg does. It
    # follows by as much as leaves it just over the thigh, seated.
    over = thick + 0.015 + 0.15 * np.maximum(out - thick, 0)
    lies = np.where(out > over, (over + deep) / np.maximum(out + deep, 1e-6), 1)
    legs = smooth(deep, -0.05, 0.06) * np.clip(lies, 0, 1)
    wide = abs(hip[0])
    side = smooth(at[:, 0] * np.sign(hip[0]), -wide * 0.8, wide * 0.8)
    before = np.zeros_like(weights)
    before[:, where[skeleton["hips"]]] = 1 - legs
    before[:, where[left]] = legs * side
    before[:, where[right]] = legs * (1 - side)
    # Towards its sides, and above the hips, it becomes what it was.
    share = smooth(out, 0.05, 0.12) * smooth(deep, -0.08, -0.02)
    share = (share * (1 - smooth(np.abs(at[:, 0]), wide * 0.6, wide * 1.2)))[:, None]
    was = weights / np.maximum(weights.sum(axis=1, keepdims=True), 1e-9)
    return was * (1 - share) + before * share


def read(name, how, armature, keep, morphs, skeleton):
    """One object's triangles, by material."""
    obj = bpy.data.objects.get(name) or sys.exit(f"there is no object {name!r}")
    obj.hide_set(False)
    obj.hide_viewport = False
    for m in obj.modifiers:
        # Triangles are cut once, below, so that every shape has the same ones.
        m.show_viewport = m.type != "TRIANGULATE"
        if m.type == "ARMATURE":
            m.object = armature
    keys = obj.data.shape_keys.key_blocks if obj.data.shape_keys else {}
    for k in keys:
        k.value, k.mute = 0, False
    for k, value in how.get("set", {}).items():
        if k not in keys:
            sys.exit(f"{name} has no shape key {k!r}")
        keys[k].slider_max = max(keys[k].slider_max, value)
        keys[k].value = value
    mesh = obj.data
    corners = len(mesh.loops)
    at, normals = evaluated(obj, corners)
    shapes = {}
    for m in sorted(morphs & set(keys.keys())):
        before = keys[m].value
        keys[m].slider_max = max(keys[m].slider_max, before + 1)
        keys[m].value = before + 1
        shapes[m] = evaluated(obj, corners)
        keys[m].value = before

    mesh.calc_loop_triangles()
    count = len(mesh.loop_triangles)
    triangles, materials = np.empty(count * 3, int), np.empty(count, int)
    mesh.loop_triangles.foreach_get("loops", triangles)
    mesh.loop_triangles.foreach_get("material_index", materials)
    triangles = triangles.reshape(-1, 3)
    vertex = np.empty(corners, int)
    mesh.loops.foreach_get("vertex_index", vertex)
    uv = np.zeros(corners * 2)
    if mesh.uv_layers:
        mesh.uv_layers[0].data.foreach_get("uv", uv)
    uv = uv.reshape(-1, 2)
    uv[:, 1] = 1 - uv[:, 1]

    # What a design hides, it often folds away to nothing.
    def area(at):
        a, b, c = (at[vertex[triangles[:, i]]] for i in range(3))
        return np.linalg.norm(np.cross(b - a, c - a), axis=1)
    seen = np.max([area(at), *(area(s[0]) for s in shapes.values())], axis=0) > 1e-9

    # Weights, of kept bones alone.
    weights = np.zeros((len(at), max(len(keep), INFLUENCES)))
    where = {b: i for i, b in enumerate(keep)}
    if obj.parent_type == "BONE":
        weights[:, where[nearest(armature, obj.parent_bone, where)]] = 1
    else:
        groups = [nearest(armature, g.name, where) if g.name in armature.data.bones else None
                  for g in obj.vertex_groups]
        for v in mesh.vertices:
            for g in v.groups:
                if groups[g.group] is not None:
                    weights[v.index, where[groups[g.group]]] += g.weight
    bare = np.flatnonzero(weights.sum(axis=1) <= 0)
    if len(bare):
        sys.exit(f"{name}: {len(bare)} vertices follow no bone")
    if "drape" in how:
        weights = drape(at, weights, where, armature, skeleton, how["drape"])
    joints = np.argsort(-weights, axis=1)[:, :INFLUENCES]
    weights = np.take_along_axis(weights, joints, axis=1)
    weights /= weights.sum(axis=1, keepdims=True)

    left_out = set(how.get("without", []))
    out = []
    for slot, material in enumerate(mesh.materials):
        if material.name in left_out:
            continue
        mine = triangles[(materials == slot) & seen]
        if not len(mine):
            continue
        used = mine.ravel()
        # Corners that are the same in every way become one vertex.
        alike = np.concatenate([vertex[used, None], np.round(uv[used] * 65536),
                                np.round(normals[used] * 127)], axis=1)
        _, first, index = np.unique(alike, axis=0, return_index=True, return_inverse=True)
        first = used[first]
        v = vertex[first]
        out.append({
            "material": material.name, "indices": index.ravel(),
            "at": at[v], "normals": normals[first], "uv": uv[first],
            "joints": joints[v], "weights": weights[v],
            "morphs": {m: (s[0][v] - at[v], s[1][first] - normals[first])
                       for m, s in shapes.items()},
        })
    return out


def nearest(armature, bone, kept):
    b = armature.data.bones[bone]
    while b and b.name not in kept:
        b = b.parent
    return b.name if b else sys.exit(f"nothing above {bone!r} is kept")


def together(parts):
    """Parts of one material, as one."""
    out = {}
    for p in parts:
        q = out.get(p["material"])
        if q is None:
            out[p["material"]] = p
            continue
        n, m = len(q["at"]), len(p["at"])
        none = lambda n: (np.zeros((n, 3)), np.zeros((n, 3)))
        q["morphs"] = {
            k: tuple(np.concatenate(both) for both in
                     zip(q["morphs"].get(k, none(n)), p["morphs"].get(k, none(m))))
            for k in q["morphs"] | p["morphs"]}
        q["indices"] = np.concatenate([q["indices"], p["indices"] + n])
        for k in ("at", "normals", "uv", "joints", "weights"):
            q[k] = np.concatenate([q[k], p[k]])
    return list(out.values())


# ---- Writing glTF ----

class Glb:
    def __init__(self):
        self.bytes = bytearray()
        self.json = {"asset": {"version": "2.0", "generator": "veron sdk"},
                     "bufferViews": [], "accessors": []}

    def view(self, data):
        self.bytes += b"\0" * (-len(self.bytes) % 4)
        self.json["bufferViews"].append(
            {"buffer": 0, "byteOffset": len(self.bytes), "byteLength": data.nbytes})
        self.bytes += data.tobytes()
        return len(self.json["bufferViews"]) - 1

    def add(self, data, component, kind, **more):
        a = {"componentType": component, "count": len(data), "type": kind, **more}
        if data.size:
            a["bufferView"] = self.view(data)
        self.json["accessors"].append(a)
        return len(self.json["accessors"]) - 1

    def points(self, data, bounds=False):
        data = data.astype("<f4")
        more = {"min": data.min(axis=0).tolist(), "max": data.max(axis=0).tolist()} if bounds else {}
        return self.add(data, FLOAT, "VEC3", **more)

    def sparse(self, data, moved):
        """Mostly nothing, so only what is something."""
        data = data.astype("<f4")
        a = {"componentType": FLOAT, "count": len(data), "type": "VEC3",
             "min": np.minimum(data.min(axis=0), 0).tolist(),
             "max": np.maximum(data.max(axis=0), 0).tolist()}
        if len(moved):
            a["sparse"] = {"count": len(moved),
                           "indices": {"bufferView": self.view(moved.astype("<u4")), "componentType": UINT},
                           "values": {"bufferView": self.view(data[moved])}}
        self.json["accessors"].append(a)
        return len(self.json["accessors"]) - 1

    def write(self, path):
        self.bytes += b"\0" * (-len(self.bytes) % 4)
        self.json["buffers"] = [{"byteLength": len(self.bytes)}]
        text = json.dumps(self.json, ensure_ascii=False, separators=(",", ":")).encode()
        text += b" " * (-len(text) % 4)
        whole = 12 + 8 + len(text) + 8 + len(self.bytes)
        path.write_bytes(struct.pack("<4sII", b"glTF", 2, whole)
                         + struct.pack("<I4s", len(text), b"JSON") + text
                         + struct.pack("<I4s", len(self.bytes), b"BIN\0") + self.bytes)


def write(path, parts, bones):
    """`bones` are (name, the one above it, where it is), those above first."""
    g = Glb()
    morphs = sorted({m for p in parts for m in p["morphs"]})
    primitives = []
    for p in parts:
        attributes = {
            "POSITION": g.points(p["at"], bounds=True),
            "NORMAL": g.points(p["normals"]),
            "TEXCOORD_0": g.add(p["uv"].astype("<f4"), FLOAT, "VEC2"),
            "JOINTS_0": g.add(p["joints"].astype("u1"), UBYTE, "VEC4"),
            "WEIGHTS_0": g.add(p["weights"].astype("<f4"), FLOAT, "VEC4"),
        }
        wide = len(p["at"]) > 65535
        primitive = {
            "attributes": attributes,
            "indices": g.add(p["indices"].astype("<u4" if wide else "<u2"),
                             UINT if wide else USHORT, "SCALAR"),
            "material": len(primitives),
        }
        if morphs:
            none = np.zeros((len(p["at"]), 3))
            targets = []
            for m in morphs:
                at, normals = p["morphs"].get(m, (none, none))
                moved = np.flatnonzero((np.abs(at).max(axis=1) > 2e-5)
                                       | (np.abs(normals).max(axis=1) > 2e-2))
                targets.append({"POSITION": g.sparse(at, moved), "NORMAL": g.sparse(normals, moved)})
            primitive["targets"] = targets
        primitives.append(primitive)
    index = {name: i for i, (name, _, _) in enumerate(bones)}
    at = {name: where for name, _, where in bones}
    nodes = []
    for name, above, where in bones:
        nodes.append({"name": name, "translation": (where - (at[above] if above else 0)).tolist()})
        if above:
            nodes[index[above]].setdefault("children", []).append(index[name])
    inverse = np.tile(np.eye(4, dtype="<f4"), (len(bones), 1, 1))
    # Columns first, so the last row holds where it goes.
    inverse[:, 3, :3] = -np.array([w for _, _, w in bones])
    g.json |= {
        "scene": 0,
        "scenes": [{"nodes": [index[n] for n, above, _ in bones if not above] + [len(nodes)]}],
        "nodes": nodes + [{"name": path.stem, "mesh": 0, "skin": 0}],
        "skins": [{"joints": list(range(len(bones))), "inverseBindMatrices": g.add(inverse, FLOAT, "MAT4")}],
        "materials": [{"name": p["material"]} for p in parts],
        "meshes": [{"name": path.stem, "primitives": primitives}],
    }
    if morphs:
        g.json["meshes"][0] |= {"extras": {"targetNames": morphs}, "weights": [0] * len(morphs)}
    g.write(path)
    count = sum(len(p["indices"]) // 3 for p in parts)
    print(f"{path.name}: {count} triangles, {sum(len(p['at']) for p in parts)} vertices, "
          f"{len(bones)} bones, {len(morphs)} morphs, {path.stat().st_size / 1e6:.2f} MB")


# ---- Measuring ----

def measure(avatar, parts, bones):
    """Capsules round the head, the trunk and the limbs."""
    skeleton = avatar["skeleton"]
    at = {name: where for name, _, where in bones}
    order = [name for name, _, _ in bones]
    chain = [b for b in [skeleton.get("hips"), *skeleton.get("spine", []), skeleton.get("chest"),
                         skeleton.get("neck"), skeleton["head"]] if b]
    pairs = list(zip(chain, chain[1:])) + [(skeleton["head"], None)]
    for side in ("left", "right"):
        limbs = skeleton.get(side, {})
        pairs += [(limbs[a], limbs.get(b)) for a, b in LIMBS if a in limbs]
    points = np.concatenate([p["at"] for p in parts])
    joints = np.concatenate([p["joints"] for p in parts])
    weights = np.concatenate([p["weights"] for p in parts])
    out = []
    for bone, to in pairs:
        i = order.index(bone)
        mine = points[((joints == i) * weights).sum(axis=1) > 0.6]
        if len(mine) < 8:
            continue
        a = at[bone]
        middle = (np.percentile(mine, 5, axis=0) + np.percentile(mine, 95, axis=0)) / 2
        b = at[to] if to else 2 * middle - a
        along = (b - a) / max(np.linalg.norm(b - a), 1e-6)
        # Its line runs through the middle of what it is round.
        shift = middle - a - along * ((middle - a) @ along)
        reach = (mine - a) @ along
        wide = np.linalg.norm(mine - a - shift - np.outer(reach, along), axis=1)
        radius = float(np.percentile(wide, 60))
        low, high = np.percentile(reach, [2, 98])
        low, high = min(low + radius, (low + high) / 2), max(high - radius, (low + high) / 2)
        out.append({"bone": bone, "from": (a + shift + along * low).round(4).tolist(),
                    "to": (a + shift + along * high).round(4).tolist(), "radius": round(radius, 4)})
    return out


# ---- The whole ----

def model(path, how, here, keep, morphs, skeleton):
    if "fbx" in how:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.fbx(filepath=str((here / how["fbx"]).resolve()))
    else:
        bpy.ops.wm.open_mainfile(filepath=str((here / how["blend"]).resolve()), load_ui=False)
    armatures = [o for o in bpy.data.objects if o.type == "ARMATURE"]
    if "armature" in how:
        armature = bpy.data.objects[how["armature"]]
    elif len(armatures) == 1:
        armature = armatures[0]
    else:
        sys.exit(f"{path.name}: say which armature: {[o.name for o in armatures]}")
    armature.data.pose_position = "POSE"
    unknown = set(how.get("scale", {})) - set(armature.pose.bones.keys())
    if unknown:
        sys.exit(f"{path.name}: the armature has no {sorted(unknown)}")
    for b in armature.pose.bones:
        b.matrix_basis.identity()
        b.scale = (how.get("scale", {}).get(b.name, 1),) * 3
    bpy.context.view_layer.update()
    kept = [b.name for b in armature.data.bones if b.name in keep]
    parts = together([p for name, h in how["objects"].items()
                      for p in read(name, h, armature, kept, morphs, skeleton)])
    # Bones that hold nothing and lead to nothing kept are not needed here.
    held = {kept[j] for p in parts for j, w in zip(p["joints"].ravel(), p["weights"].ravel()) if w > 0}
    need = set()
    for name in held | (set(kept) if how.get("skeleton") else set()):
        while name:
            need.add(name)
            above = armature.data.bones[name].parent
            name = nearest(armature, above.name, kept) if above and any(
                a.name in kept for a in [above, *above.parent_recursive]) else None
    bones = []
    m = armature.matrix_world
    for name in (n for n in kept if n in need):
        above = [a.name for a in armature.data.bones[name].parent_recursive if a.name in need]
        bones.append((name, above[0] if above else None, upright(m @ armature.pose.bones[name].head)))
    index = {kept.index(name): i for i, (name, _, _) in enumerate(bones)}
    for p in parts:
        p["joints"] = np.vectorize(lambda j: index.get(j, 0))(p["joints"])
    write(path, parts, bones)
    return parts, bones


def picture(path, how, here):
    image = bpy.data.images.load(str((here / how["from"]).resolve()))
    w, h = image.size
    size = how.get("size", max(w, h))
    if max(w, h) > size:
        image.scale(round(w * size / max(w, h)), round(h * size / max(w, h)))
    image.file_format = "JPEG" if path.suffix == ".jpg" else "PNG"
    image.filepath_raw = str(path)
    image.save(quality=how.get("quality", 90))
    print(f"{path.name}: {image.size[0]}x{image.size[1]}, {path.stat().st_size / 1e6:.2f} MB")


def main():
    given = Path(sys.argv[sys.argv.index("--") + 1]).resolve()
    here, recipe = given.parent, json.loads(given.read_text())
    avatar = json.loads((here / recipe["avatar"]).read_text())
    out = Path(recipe["out"]).expanduser()
    out.mkdir(parents=True, exist_ok=True)
    morphs, keep = wanted(avatar)
    for name, how in recipe["models"].items():
        body = name == avatar["model"]
        parts, bones = model(out / name, how | {"skeleton": body}, here, keep, morphs,
                             avatar["skeleton"])
        if body:
            missing = keep & names(avatar["skeleton"]) - {b for b, _, _ in bones}
            if missing:
                sys.exit(f"the armature has no {sorted(missing)}")
            missing = {m for r in faces(avatar.get("face", {})) for m in r.get("morphs", {})}
            missing -= {m for p in parts for m in p["morphs"]}
            if missing:
                sys.exit(f"no object has the shape keys {sorted(missing)}")
            avatar.setdefault("shape", measure(avatar, parts, bones))
    for name, how in recipe.get("pictures", {}).items():
        picture(out / name, how, here)
    (out / "avatar.json").write_text(json.dumps(avatar, indent=2, ensure_ascii=False) + "\n")


main()
