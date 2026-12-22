# Avatars

An avatar is a folder. `avatar.json` says what is in it; the rest are glTF
models and pictures:

```
~/.local/share/veron/avatars/fox/
  avatar.json
  body.glb       the body, which is always there
  body.png
  hoodie.glb     something to wear, fetched when somebody puts it on
  hoodie.png
```

Put the folder there and open the **Dressing Room**: from X in theater, on the
card with you on it. Folders are looked through while it is open, and one that
does not work says why at the bottom of its list. The **+** after the avatars
opens the place they are in. In a browser it asks for the folder instead.

Almost nobody makes an avatar for Veron. They have one already, so this is
mostly about bringing it over: see [Converting](#converting).

## What an avatar does, and does not

- **Expressions are chosen**, in the Dressing Room. Fingers only ever move
  fingers.
- **The mouth follows the voice, and the eyes blink**, by themselves.
- **There is no radial menu.** Hair, clothes, accessories and toggles are tiles
  in the one list. An outfit opens a list of its own, and says how much of it
  is on.
- **Seats pose the body.** An avatar brings no poses or animations. The left
  stick stands it up and walks, and a seat pressed on the plan takes it back.
  How long its legs are decides its steps: short ones take more of them. Arms
  swing if nobody's hands are in them, and hair and tails with a spring sway.
- **There are no scripts and no shaders**, only the looks below. That keeps
  it quick, safe to get from a stranger, and the same in the headset and the
  browser.
- **Its picture is taken**, by Veron, in what it has on.

Only a head has to be there. Whatever else a body has moves, and what it lacks
is left out. Without legs it hops along and sways.

## The models

- `.glb`, glTF 2.0, all in the one file. y is up, it faces +z, in meters, with
  its feet at 0.
- At rest in a T or an A pose. That is taken from the bind matrices, so where
  the nodes stand does not matter.
- Every mesh is triangles with normals and a skin, 4 bones to a vertex. Morphs
  have their names in the mesh's `extras.targetNames`, as Blender writes them.
- Materials count only by name. `looks` says how each one looks.
- At most 200 000 vertices, 256 bones and 256 morphs to a model, 256 bones in
  all that is on, 256 files, and 24 MB to a file. Aim far lower, as friends wait
  for it: the body and what is on at first in 5 MB, pictures of 1024.
- Something to wear is a model with bones called the same as the body's. Those
  move with it. Bones only it has join on under the bone above them.

## avatar.json

What it does not know, it refuses, so a typing mistake is told of. Files are
right in the folder, called by letters, digits, spaces, `.`, `-` and `_`.

```json
{
  "format": 1,
  "name": "Fox",
  "model": "body.glb",
  "eyes": [0, 1.32, 0.07],
  "skeleton": { "head": "Head" },
  "looks": { "Body": { "picture": "body.png", "look": "toon" } }
}
```

That is a whole avatar. `eyes` is the point between the eyes, in the model at
rest: it is where the headset goes.

### skeleton

Any skeleton will do. This says which bone is which, by the model's own names:

```json
"skeleton": {
  "hips": "Hips", "spine": ["Spine"], "chest": "Chest",
  "neck": "Neck", "head": "Head", "jaw": "Jaw",
  "eyes": ["LeftEye", "RightEye"],
  "left": {
    "shoulder": "Shoulder.L",
    "upper_arm": "Arm.L", "lower_arm": "Forearm.L", "hand": "Hand.L",
    "fingers": { "thumb": [], "index": [], "middle": [], "ring": [], "little": [] },
    "upper_leg": "Leg.L", "lower_leg": "Shin.L", "foot": "Foot.L", "toes": "Toes.L"
  },
  "right": {},
  "tail": ["Tail 1", "Tail 2"],
  "ears": [["Ear.L"], ["Ear.R"]]
}
```

An arm needs its upper arm, lower arm and hand, and a leg its upper leg, lower
leg and foot. Without all three it stays as it is. Fingers go from the root to the
tip, and a tail from the body out, which is how it knows to go round
the side when they sit. Nothing goes by `jaw`, `ears` and `toes` yet; name them
all the same, so that the converter keeps them.

### looks

One for each material, of the body here and of something worn in its item:

| | |
| --- | --- |
| `picture` | a PNG or JPEG |
| `color` | `[r, g, b]` from 0 to 1 as on a screen, over the picture or alone |
| `look` | `plain`, `toon` (an edge between light and shadow), `glow` (its own light), `fuzzy` (brighter toward its edges) or `shiny` (light in it, as metal has, and glass where it is black) |
| `solid` | 1, and see-through below that; 0 is not drawn |
| `holes` | the picture has holes where it is see-through |
| `thin` | seen from its back too, as cloth and strands of hair are |

### face

```json
"face": {
  "mouth": {
    "open": { "morphs": { "aa": 1 } },
    "wide": { "morphs": { "ee": 1 } },
    "round": { "morphs": { "oo": 1 } }
  },
  "blink": {
    "left": { "morphs": { "Blink L": 1 } },
    "right": { "morphs": { "Blink R": 1 } }
  },
  "expressions": [
    { "id": "happy", "name": "Happy", "morphs": { "Joy": 1 }, "covers": ["blink"] }
  ]
}
```

Each can have `turns` too, which turn bones round x, y and z in degrees:
`"open": { "turns": { "Jaw": [18, 0, 0] } }` for a jaw without morphs. An
expression that shuts the eyes `covers` the blinking, and one that holds the
mouth covers the `mouth`.

### springs

Chains of bones that swing: tails, ears, hair, strings. VRChat's PhysBones
become these.

| | |
| --- | --- |
| `bones` | from the root to the tip |
| `end` | how far the last one goes on, in meters |
| `stiffness` | 0 is limp, 1 hardly gives |
| `drag` | 0 swings on and on, 1 comes straight to rest |
| `gravity` | 0 keeps its shape, 1 hangs down |
| `radius` | how thick it is, or `[root, tip]` |
| `limit` | how far each bone turns at most, in degrees |
| `follows` | bones that it turns with, and how much, 0 to 1: `{ "Leg.L": 0.5, "Leg.R": 0.5 }` for the front of a skirt. Arms do not push it |

Things worn together can have springs for the same bones, as an apron and the
dress under it. The first counts.

### shape

What the body is like to bump into: capsules, each `{ "bone", "from", "to",
"radius" }`, in the model at rest. They keep hair and tails out of the body, and
the one on the hips says how thick it is to sit on. Hugs will go by them
too. The converter measures them, so leave `shape` out of what it starts from.

### wardrobe

Everything in the Dressing Room that can be on or off:

```json
"wardrobe": [
  {
    "id": "hoodie", "name": "Hoodie", "kind": "clothes", "slot": "top",
    "model": "hoodie.glb",
    "looks": { "Hoodie": { "picture": "hoodie.png", "look": "toon" } },
    "morphs": { "Shrink Chest": 1 }
  }
]
```

| | |
| --- | --- |
| `kind` | `color` or `hair` (one of each is always on), `clothes`, `accessory` or `toggle` |
| `swatch` | for a `color`: what its tile shows, as `[r, g, b]` |
| `on` | worn until they choose otherwise |
| `outfit` | the name of the outfit it belongs to, which has a list of its own |
| `slot` | of all with the same slot, one is on at a time |
| `model` | leave it out for something that only changes the body |
| `looks` | its own materials, and others for the body's: another fur, or `"solid": 0` for a part the clothes hide |
| `morphs` | what is so while it is on, wherever a model has them |
| `springs` | its own |
| `shape` | capsules that hair bumps into besides the body's |
| `hides` | by the body's materials, a picture that is black where it hides them |
| `covers` | ids of what is not seen while it is on, as a watch under a sleeve |
| `grip` | `left` and `right`: five numbers from 0 to 1, from the thumb on. All zeros is a glove. Anything else is something held, and put away while that hand holds a controller. veron lays that into the palm and closes the fingers until they touch it (src/avatar/hold.rs), so the numbers themselves count only without a model |

## Converting

[sdk/blender.py](../sdk/blender.py) makes the folder out of `.blend` and `.fbx` files. It
needs Blender and nothing else, and never saves what it opens:

```sh
blender -b --factory-startup --python-exit-code 1 --python sdk/blender.py -- recipe.json
```

The recipe is explained at the top of the script: which objects make which
model, shape keys that are part of the design, what is a skirt, and pictures with
the size they should have. Beside it is an `avatar.json` to start from, without
`shape`. The script then

- leaves out every shape key and bone that `avatar.json` does not name, and
  gives what such a bone moved to the nearest one above it that is kept,
- measures the capsules,
- gives a `skirt` bones all round and a spring for each, so that it lies across a
  lap and swings,
- stops at the first thing that does not fit, and says what.

To bring over a VRChat avatar, open its FBX in Blender and save that. Then, or
have an agent do it:

1. List the bones, shape keys and materials, and name them in `skeleton`,
   `face` and `looks`. `vrc.v_aa`, `vrc.v_e` (or `vrc.v_E`) and `vrc.v_ou` are the mouth.
2. Pick a handful of expressions from the shape keys. Gestures, the expression
   menu, animators and packages like GoGo Loco stay behind.
3. Make each PhysBone a spring, and each toggle an item.
4. Give each outfit a model of its own, so that nobody fetches what nobody
   wears.
5. Run the script, open the Dressing Room, and see that knees, elbows and
   the face are right.

## In a lobby

The host has everyone's files, and only what somebody wears. A guest's veron or
browser asks for a body and what is on it, and for the rest when it is put on.
Files are known by their SHA-256, so nothing is sent twice and a file is what
it says it is. Until an avatar is there, its wearer is a grey Tworpian. The
Tworpian itself is in every veron and is never sent, only its color and what it
wears.

Under **People here** the host can send someone an avatar, or add one there
with the same **+**. It is in their
Dressing Room until they leave the lobby, and is never saved there. If they had
the Tworpian on as it comes, without a color or accessory of their own, they
wear it at once.

Whoever is in a lobby gets the files of the avatars in it, and could keep them.
The page does not offer that, but it can't prevent it either.

Everything in a folder is taken to come from a stranger: sizes, names and
numbers are checked before they are used (src/avatar/folder.rs, model.rs).

## In the source

| Rust | browser | |
| --- | --- | --- |
| src/avatar/folder.rs | web/src/avatar/folder.ts | reads avatar.json |
| src/avatar/model.rs | web/src/avatar/model.ts | reads .glb |
| src/avatar/rig.rs | web/src/avatar/rig.ts | the body and what is worn, as one skeleton |
| src/avatar/figure.rs | web/src/avatar/figure.ts | moves it |
| src/avatar/hold.rs | web/src/avatar/hold.ts | how its hands hold things |
| src/avatar/photo.rs | web/src/avatar/photo.ts | its picture, and those of the tiles |
| src/vulkan/figure.rs | web/src/render/figures.ts | draws it, with src/figure.vert and .frag |

`look_at_who_sits` does the same on every kind of seat, and `look_at_oneself` shows it to its
own eyes, with and without controllers.

`VERON_AVATAR=<folder> VERON_SCENE_DIR=<dir> cargo test look_at_one -- --ignored`
draws one from all round, sitting, standing, making faces, and in each outfit
and accessory.
