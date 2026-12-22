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
              "skirt": {"name": "Skirt", "from": 0.8},   it hangs from here down, on
                                      bones of its own. Objects can share one by its name
              "fbx": "shorts.fbx",    it is in another file
              "thin": 0.004,          for what is under something else: how much thinner,
              "below": 0.8            and how high it goes
            }
          }
        }
      },
      "pictures": {"body.jpg": {"from": "textures/body.png", "size": 1024, "quality": 90}}
    }

Bones for a skirt, and the springs that move them, are made here. Shape keys and
bones that avatar.json does not name are left out: what such a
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
    # What a shape folds away to nothing faces nowhere.
    long = np.linalg.norm(normals, axis=1, keepdims=True)
    return upright(at), upright(np.divide(normals, long, out=np.zeros_like(normals), where=long > 0))


class Skirt:
    """Bones all round a skirt, that it hangs from. The first object that has
    one is measured, and what goes over it can share it."""
    AROUND, LINKS = 16, 3

    def __init__(self, name, at, top, armature, skeleton):
        self.name, self.top, self.hips = name, top, skeleton["hips"]
        self.low = at[:, 1].min()
        near = at[np.abs(at[:, 1] - top) < 0.04]
        self.middle = (near[:, 2].min() + near[:, 2].max()) / 2
        angles = np.arange(self.AROUND) * 2 * np.pi / self.AROUND
        m = np.array(armature.matrix_world)
        self.bones, self.springs = [], []
        limbs = [skeleton[s]["upper_leg"] for s in ("left", "right")]
        where = [upright(m[:3, :3] @ np.array(armature.pose.bones[b].head) + m[:3, 3])[0]
                 for b in limbs]
        for i, angle in enumerate(angles):
            ends = np.array([self.edge(at, y, angle) for y in (top, self.low)])
            names = [f"{name} {i + 1}.{k + 1}" for k in range(self.LINKS)]
            for k, bone in enumerate(names):
                at_bone = ends[0] + (ends[1] - ends[0]) * k / self.LINKS
                self.bones.append((bone, names[k - 1] if k else self.hips, at_bone))
            # Its front goes where the thighs do, and its back stays behind.
            along = np.clip(0.5 + np.cos(angle), 0, 1)
            aside = np.clip(0.5 + np.sin(angle) * np.sign(where[0]) * 1.5, 0, 1)
            shares = [along * aside, along * (1 - aside)]
            self.springs.append({
                "name": name, "bones": names,
                "end": round(float(np.linalg.norm(ends[1] - ends[0])) / self.LINKS, 4),
                "stiffness": 0.3, "drag": 0.6, "gravity": 0.35, "radius": [0.035, 0.055], "limit": 70,
                "follows": {b: round(float(s), 3) for b, s in zip(limbs, shares) if s > 0.01}})

    def edge(self, at, y, angle):
        """How far out it is at one height, on one side."""
        near = at[np.abs(at[:, 1] - y) < 0.05]
        round_ = np.arctan2(near[:, 0], near[:, 2] - self.middle)
        apart = np.abs((round_ - angle + np.pi) % (2 * np.pi) - np.pi)
        out = np.hypot(near[:, 0], near[:, 2] - self.middle)
        far = np.percentile(out[apart <= max(apart.min() + 0.05, np.pi / self.AROUND)], 80)
        return np.array([np.sin(angle) * far, y, self.middle + np.cos(angle) * far])

    def hang(self, at, weights, where):
        """Weights for what is below its top."""
        turn = np.arctan2(at[:, 0], at[:, 2] - self.middle) / (2 * np.pi) * self.AROUND
        side = np.floor(turn).astype(int)
        down = np.clip((self.top - at[:, 1]) / (self.top - self.low), 0, 1) * self.LINKS
        # Above the middle of the first bones, it goes over to what holds it.
        share = np.clip(down * 2, 0, 1)
        link = np.clip(np.floor(down - 0.5), 0, self.LINKS - 1).astype(int)
        after = np.where(link < self.LINKS - 1, np.clip(down - 0.5 - link, 0, 1), 0)
        out = weights / np.maximum(weights.sum(axis=1, keepdims=True), 1e-9) * (1 - share)[:, None]
        each = np.arange(len(at))
        for s, of_side in ((side, 1 - (turn - side)), (side + 1, turn - side)):
            for k, of_link in ((link, 1 - after), (np.minimum(link + 1, self.LINKS - 1), after)):
                first = where[self.bones[0][0]]
                bone = first + s % self.AROUND * self.LINKS + k
                np.add.at(out, (each, bone), share * of_side * of_link)
        return out


def read(name, how, armature, keep, morphs, skeleton, skirts):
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
    seen &= (at[vertex[triangles], 1] < how.get("below", np.inf)).all(axis=1)

    # Weights, of kept bones alone.
    if "skirt" in how and how["skirt"]["name"] not in skirts:
        skirt = how["skirt"]
        skirts[skirt["name"]] = Skirt(skirt["name"], at, skirt["from"], armature, skeleton)
    if "skirt" in how:
        # Several objects of one model can hang from the same.
        keep += [b for b, _, _ in skirts[how["skirt"]["name"]].bones if b not in keep]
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
    if "skirt" in how:
        weights = skirts[how["skirt"]["name"]].hang(at, weights, where)
    if "thin" in how:
        ways = np.stack([np.bincount(vertex, normals[:, k], len(at)) for k in range(3)], axis=1)
        at = at - ways / np.maximum(np.linalg.norm(ways, axis=1, keepdims=True), 1e-9) * how["thin"]
    joints = np.argsort(-weights, axis=1)[:, :INFLUENCES]
    weights = np.take_along_axis(weights, joints, axis=1)
    weights /= weights.sum(axis=1, keepdims=True)

    left_out = set(how.get("without", []))
    out = []
    for slot, material in enumerate(mesh.materials):
        called = material.get("called", material.name)
        if called in left_out:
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
            "material": called, "indices": index.ravel(),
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

def model(path, how, here, keep, morphs, skeleton, skirts):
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
    for h in how["objects"].values():
        if "fbx" in h:
            there = set(bpy.data.materials)
            bpy.ops.import_scene.fbx(filepath=str((here / h["fbx"]).resolve()))
            for m in set(bpy.data.materials) - there:
                # Blender numbers what has the same name as another.
                same = m.name.rpartition(".")[0]
                if same in {t.name for t in there}:
                    m["called"] = same
    kept = [b.name for b in armature.data.bones if b.name in keep]
    parts = together([p for name, h in how["objects"].items()
                      for p in read(name, h, armature, kept, morphs, skeleton, skirts)])
    hung = {h["skirt"]["name"]: skirts[h["skirt"]["name"]]
            for h in how["objects"].values() if "skirt" in h}
    made = {b[0]: b for skirt in hung.values() for b in skirt.bones}
    # Bones that hold nothing and lead to nothing kept are not needed here.
    held = {kept[j] for p in parts for j, w in zip(p["joints"].ravel(), p["weights"].ravel()) if w > 0}
    need = set()
    for name in held | (set(kept) if how.get("skeleton") else set()):
        while name in made:
            need |= {name}
            name = made[name][1]
        while name:
            need.add(name)
            above = armature.data.bones[name].parent
            name = nearest(armature, above.name, kept) if above and any(
                a.name in kept for a in [above, *above.parent_recursive]) else None
    bones = []
    m = armature.matrix_world
    for name in (n for n in kept if n in need | made.keys()):
        if name in made:
            bones.append(made[name])
            continue
        above = [a.name for a in armature.data.bones[name].parent_recursive if a.name in need]
        bones.append((name, above[0] if above else None, upright(m @ armature.pose.bones[name].head)))
    index = {kept.index(name): i for i, (name, _, _) in enumerate(bones)}
    for p in parts:
        p["joints"] = np.vectorize(lambda j: index.get(j, 0))(p["joints"])
    write(path, parts, bones)
    return parts, bones, [s for skirt in hung.values() for s in skirt.springs]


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
    skirts = {}
    for name, how in recipe["models"].items():
        body = name == avatar["model"]
        parts, bones, springs = model(out / name, how | {"skeleton": body}, here, keep, morphs,
                                      avatar["skeleton"], skirts)
        for part in [avatar, *avatar.get("wardrobe", [])]:
            if springs and part.get("model") == name:
                part["springs"] = part.get("springs", []) + springs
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
