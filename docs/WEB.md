# The browser client

`web/` is theater mode for whoever has no veron: the same rooms, the same
light and the same interface, in a page or a headset's browser (WebXR). It is
TypeScript on WebGL 2, with no library under it. It runs from `bun`:

```sh
cd web
bun install
bun run sync     # take over what changed in the Rust source
bun run dev
bun run check    # types and tests
bun run parity   # compare the interface and the rooms with veron's own
```

A page that a lobby's host serves asks for a name, and the password if there is
one, and goes in: see Lobbies in [ARCHITECTURE](ARCHITECTURE.md#lobbies). Any
other asks for a code and goes to the host's own page, or plays a film of one's
own or a test pattern.

In a room the page takes the mouse, which looks around without a button held.
Esc gives it back, and a click on the room takes it again. WASD walks, Shift
runs, space jumps and Y sits down or gets up; held, it brings the world round. The
view bobs a little with each step, unless the system asks for less motion.
X, or the Menu button, brings up the panel, where a seat takes one back. Panels
are flat on the page there, and the mouse is free to be the laser. In a headset it is
all as in veron.

A gamepad does it all as well, a Steam Deck's own too: the left stick walks, run by
pressing it in, and the right one looks around. A jumps, Y sits down or gets up, X or
Start brings up the panel and B puts it away. Panels are for the mouse or a finger.
On a Deck, Steam has to hand its buttons on as a gamepad, not as a mouse and keys.

The camera is held by pressing it anywhere but on its buttons, and the wheel brings
it nearer. Its drone flies with WASD, and the arrows turn it and have it rise, or
tilt it with Shift held; on a gamepad that is both sticks and the right trigger.
Photos are downloaded, and copied where the browser allows it. In the Dressing
Room a drag, the wheel, the arrows or the right stick go along the list, or turn who
is in the mirror.

Bare hands work in a headset that tracks them, as its browser reports each joint
(`Headset` in web/src/app/hands.ts): fingers are seen by the others as they are, a
pinch presses, a fist holds, and a pinch of the left hand on nothing brings up the
panel. They have no sticks, so they do not walk.

Avatars that were added are kept by the browser, with which one was worn and what it
had on (web/src/app/wardrobe.ts). Browsers keep things for each address, so that
is for lobbies under a domain of the host's own: a quick tunnel has another
address each time, and starts with the Tworpian.

In a lobby it asks for the microphone; without one they are muted and still hear
everyone. web/src/app/speech.ts lets only speech through, as veron does (mic.rs), with
the same RNNoise built for browsers: `@jitsi/rnnoise-wasm`, which is Apache-2.0, as RNNoise
is BSD-3-Clause. The browser is only left to take out echoes.

## One source

The Rust program is where things are decided. The client is made to follow it
with as little work as there can be:

- **Shaders** are not copied. The client compiles the `.glsl`, `.vert` and
  `.frag` files in `src/`, which `sync` turns into GLSL ES 3.
- **Rooms** are not modeled again. `sync` exports each world's mesh, plan,
  seats, screen and what can be taken along from src/environment/world.rs. The meshes of the lit rooms
  come straight from `rooms/`, and their pictures from there at half the size.
- **The interface** is written in TypeScript, one file for each Rust file
  under the same name (`src/ui/shell/theater.rs` is
  `web/src/ui/shell/theater.ts`),
  with the same functions in the same order. Both draw through a `Canvas` with
  the same methods, so a change in one reads the same in the other.
- **Parity** finds what was missed. veron writes down what it draws in many
  states, item by item, and the client has to draw the same list. A
  difference is reported with the state, the item, both values and the file
  to change.

web/src/contract.ts is what the interface and the renderer know of each other.

## Changing the interface

Change the Rust, run `bun run parity ui`, and do what it says:

```
cinema, 5.00 s, after {"Press":{"Open":"Theater"}}
  theater items[22].Text.text "The Marquee · Take a seat"
    Rust  "The Marquee · Take a seat"
    here  "The Marquee · Pick a seat"
    src/ui/shell/theater.rs, web/src/ui/shell/theater.ts
```

The same name is in the other file, a few lines from the same place. Tried with
a number (`WIDTH`), a label and a new button in theater.rs, it told of all three
at once, and each was the same one line in theater.ts. A run takes 20 seconds.
What nothing in the states shows is not compared, so a new panel, tab or button
that leads somewhere wants a step in `cases` of src/ui/shell/web.rs.

| Rust | here |
| --- | --- |
| src/ui/shell/{theater,lobby,dressing,camera,grab,tags,now,activity,share,splash,steps,taskbar,talk,canvas,control,pins,notifications,services,mod}.rs | web/src/ui/shell/ |
| src/ui/{anim,highlight,mod}.rs, src/hold.rs | web/src/ui/ |
| src/{geom,layout,registry,input,chrome,environment,icons,glyph}.rs, as far as theater goes by them | web/src/ui/ |
| Pango, Cairo's part in canvas.rs | web/src/ui/pango.ts, web/src/ui/shell/canvas.ts |
| pulldown-cmark, in talk.rs | web/src/ui/markdown.ts |
| src/lobby/wire.rs | web/src/app/wire.ts |
| src/environment/world/{walk,waves,splash}.rs | web/src/ui/{walk,waves,splash}.ts |
| src/avatar | web/src/avatar |
| src/vulkan/figure.rs | web/src/render/figures.ts |
| src/lobby/guest.rs, player.rs | web/src/app/{lobby,stream}.ts |
| src/lobby/{due,track}.rs | web/src/app/{due,track}.ts, in worklet.ts for sound |
| src/lobby/voice/mic.rs | web/src/app/speech.ts |
| src/lobby/voice, with Web Audio for its mixer | web/src/app/{voice,worklet}.ts |
| src/ambience.rs | web/src/app/ambience.ts |
| src/main.rs, src/vr.rs | web/src/app |

Rooms, seats, screens, glyphs, previews and the names of environments are not
in the TypeScript at all. They come with `sync`.

`parity` compares, in this order:

- every item, button, pose, highlight and request of each state, number for
  number. Rust counts in singles, so to 2 in 10 000.
- where each letter stands, to a pixel of the surface.
- Cairo's pixels with the browser's. They are left side by side in
  web/parity/ui, the difference on the right. Cairo hints letters, which has
  them up to a pixel taller.

Letters the font does not have (日本語, ☐) come from whatever font a machine
has. They are told of and do not count.

## Changing the rooms

Change the Rust or the shaders and run `bun run parity rooms`. It exports them
anew, draws 346 views in both and holds each to an average, to its structure
and to its worst patch of 16 x 16 pixels, so that a missing lamp counts.

The client runs the same room shaders, and light is worked out beforehand for
both: see [ARCHITECTURE](ARCHITECTURE.md#how-the-rooms-are-lit). Once
scripts/rooms.sh or scripts/materials.py have been run, `bun run rooms` makes the
client's own pictures in web/assets, which are checked in too. Stillwater's land is
as well: `bun run land` draws it. New shapes and
moved furniture need nothing here.

web/src/render/hall.ts draws the depth of a room first and then only what shows,
near and far with a shader each. It also watches the time between frames. If
that stays over 22 ms it changes to a light version of the shader, without
reliefs and with reflections on metal alone, and asks the headset for four fifths
of the resolution. If that does not help, the room was not what was slow, and it
changes back.

`bun run bench` measures a frame for both eyes on the weakest GPU it finds, and one of a
small screen with the light shader (`setSmallGpu`). With `VERON_BENCH_BIG=1` it
measures on the Radeon RX 7800 XT instead. Each room has a page to itself, or
they would crowd each other out of the GPU's memory. It aims at 6 and 3 ms, which is
more than can be had: on a Radeon 610M most views take 11 to 16 for both eyes of a
headset and those of the wave pool 13 to 20, and 3 to 6.5 on the small screen. A Radeon
RX 7800 XT takes under 2 ms for both eyes of any view of the wave pool. Someone who
splashes there (`Pool-splash`) adds up to 0.2 ms on either, and a quarter of a
millisecond of JavaScript for four of them at once.

## What a guest does not have

- the taskbar, and all that opens from it: X brings up the theater panel alone.
  In a lobby that is the seats, who is there, the microphone and the Dressing
  Room, as the room is the host's.
- dictation, captures, the porthole, game mode and the radial menu
- apps' windows, and so no dragging in them or from one to another
- `Cinema sound` is there and does nothing, as on a machine without its filter.
  It could be done with Web Audio, and is not.
- passthrough. A headset's browser could show its cameras, but the switch for it is
  on the taskbar, and a lobby is always in the host's room.
- lobbies of their own: those need a server on the host's computer
- sending an avatar to someone, which only a host does
- the list of notifications, which is on the taskbar. Toasts tell of who joins a
  lobby.
- the sounds of cues, which are the user's own files. Controllers do pulse.
- a room that goes quiet for music elsewhere: a page cannot tell
  what else plays, only its own film. The room is silent before the first press, as pages
  have to be, and while the page is not looked at.
- walking on a phone, which has no keys or sticks. Seats, panels and looking round
  work with a finger.

The states play calls, threads, shared windows and small windows too. Those
are drawn as in veron, but nothing here tells of any yet.

## Driving it from elsewhere

Whatever a press does goes through `click(r, button)` in web/src/ui/shell/mod.ts,
what the interface asks for comes out of `Shell.services`, and what it is told
goes in by `Shell.told`, both in the companion's own words. A host can stand on
the other side of the three.
