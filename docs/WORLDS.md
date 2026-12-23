# Worlds that are files

A room can be a file in `worlds/`, with no code of its own: its shapes, what they are
made of, the seats, where one walks, the screens, the light and how it sounds. The
Wave Pool is one (worlds/wave-pool.json). The Marquee, the penthouse and Stillwater
came before that and are code. src/environment/world/file.rs reads the files and says
what each field means. A field it does not know, or a name that leads nowhere, is an error.

Everything is in meters and radians. x is right, y up and z toward the back, so the
screen is at the end where z is least.

| Field | What it is |
|---|---|
| `name`, `sky` | What it is called, and whether the sky and the time of day are seen from it |
| `materials` | By name: a `layer` of assets in `rooms/materials`, a `tint`, how many meters a `tile` of it is, `rough`, `metal`, `sheen`, `grain`, and a `kind`. `Lamp` and `Guide` shed light, `sheds` times as much as others: the second is on by night as well. `Sunk` is what a pool stands over, and `wear` from 0 to 1 is how stained a surface is |
| `things` | Shapes that stand together at 0, by name, for what there is more than one of |
| `shapes` | All that stands in the room: `block`, `sheet`, `lathe`, `pipe`, `ring`, or a `thing` with how many `times` and by what `step` |
| `chairs`, `seats`, `home` | What a chair is made of, what holds whoever is in it, rows of them, and the seat taken at first |
| `outline`, `parts` | The room on the seat map, the walls `inside` it, and each place with a screen of its own, up to three. More screens there are its `tvs`, and the film is on all of them at once |
| `floors`, `walls` | Where one stands, each floor over those before it and with a `slope` if it has one, and what is in the way. Chairs and piles are without being named |
| `pool` | Water that comes in waves, see below |
| `items` | What can be taken along, see below |
| `light` | Two corners of each part and where its reflections are seen from, how much sun gets in, and how bright each kind of light is |
| `sounds` | How each part sounds: its size, what floor, walls and ends swallow, how long it rings, and how much of that is heard. `ambience` is what it is heard to do by itself while nothing plays, a file in assets/ambience |

## What is printed on things

A `layer` that begins with `@` is a picture of the world's own: `rooms/<world>/print-N.jpg`
with a relief beside each. `prints.json` there says which picture a name is in, and where in it
and how large the thing is, if it is cut out of one with others. scripts/prints.py draws
those of the wave pool: its tiles and deck, the logs and river stones of its two lodges,
the diner's menu, the signs, and the package of everything in the gift shop. Jokes belong on packages. All else is as plain as it
would be.

## The pool

`area` is the water from above, which has to be rectangular, and its surface is at 0.
The bottom falls from `shore` toward the screen by `slope` for each meter, down to
`deep`, and the floors under it have to say the same (a test compares them). Waves
are `high` at most, `every` so many seconds, and the highest of them come each
`sets` seconds. An hour is a whole number of both.

A wave is worked out from the time alone, so everyone in a lobby is lifted by the same
one, as well as their computers' clocks agree. It is written three times, and all three
are the same: world/waves.rs, web/src/ui/waves.ts and src/waves.glsl. src/water.glsl is
what water looks like, for any world that has a `pool`: nothing of it is the wave
pool's own. Its small ripples, and the light they gather on the floor, are a loop of
64 pictures that scripts/water.py works out by bending rays at the surface
(rooms/ripples.jpg), so a pixel only looks them up. Who is in it wades slower the deeper it gets, is carried forth and
back, and floats once it is over their chest (world/walk.rs). Whoever floats has weight:
they bob, go under when they fall in, and are set down softly.

What anyone does in it is on top of that (world/splash.rs, web/src/ui/splash.ts): one
layer of cells, 12.5 cm wide, in which rings go out, bend round each other and come back
from the walls, and up to 320 drops. Bodies, tubes and hands stir it, from where they are
seen, so a lobby sends nothing for it. The processor works it out in a tenth of a
millisecond, and only while anything moves. The GPU has it as a picture of 120 x 168 pixels
that src/splash.glsl reads: the cells, and below them the drops, which src/drops.vert
puts in the air. Rings rock whoever floats there, too.

## What a part is heard to do

`ambience` in a part's `sounds` names an Ogg file with Opus in it, in stereo, in
assets/ambience. It is as loud as it should be heard, about 20 dB below someone who
speaks. It is some whole seconds long and one more, which is the first again, so that it
goes round without a seam. Where there is a `pool` it should be as long as its `sets` and
begin with the highest wave, as the file is started where the waves are.
A `tread` in one of the `floors` says how steps on it sound: `Wood`, which it is without
one, `Boards`, `Carpet` or `Tile`. The last lies over those before it, so a rug is a floor
of its own.

scripts/ambience.py makes those there are, and a test listens for the seam and the
loudness. splash.ogg is for every world with a `pool`: eight splashes of 3 seconds, small
ones first.

## What can be taken along

An item is one of the `things`, and lies in `piles`: the middle of each and how wide it
is. Whoever stands at one takes it with Y, or by pointing at it, and puts it back the same
way. It is round their waist from then on (of an avatar without legs, round where it is
widest), until they sit down or change rooms, and
everyone in a lobby sees it. One that `floats` keeps their eyes so high above the water,
also where they could stand.

## Changing one, or adding another

    VERON_WRITE_WORLDS=1 cargo test the_shaders_know   # src/worlds.glsl, what shaders ask of files
    scripts/rooms.sh wave-pool 0.1                     # a rough draft of its light, a minute
    scripts/rooms.sh wave-pool                         # all of it, about ten
    cd web && bun run rooms                            # the browser's smaller pictures

    VERON_SCENE_DIR=/tmp VERON_LOOK="0 1 -4 0 0" cargo test file_views -- --ignored

The last draws it by day, at sunset and by night from a place, a yaw and a pitch, or
from the home seat. `light.much`, `lamps`, `lit` and `film` need only the first. Shapes,
materials, `sun` and `kept` need the light worked out again, and
the_rooms_are_lit_as_they_are_built fails until it is.

Another file wants its name in `World` (world.rs), a line in world/file.rs, its baked
files in interior.rs, a picture in `thumbnails/`, and in the browser `World` in
web/src/contract.ts with its place and folder in web/src/render/hall.ts and its file among
the `ROOM_SOURCES` of web/scripts/sync/rooms.ts.
