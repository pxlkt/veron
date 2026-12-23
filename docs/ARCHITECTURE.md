# How veron works

Notes for working on veron. For what it is and how to use it, see the
[README](../README.md).

veron is a Wayland compositor without a monitor. Its windows stand in a 3D
scene that it draws itself, for each eye. To SteamVR it is a scene
application, like a game, with no overlays; but it runs by itself, and it and
its apps stay when SteamVR, Steam or the headset go.

```
 apps (Wayland, or X11 through Xwayland)
        | buffers                 ^ input
        v                         |
+- veron -------------------------+------------+
| Compositor thread, at the headset's rate     |
|   hands -> layout -> shell -> GPU            |
|        | a Scene                             |
|        v                                     |
| Presenter thread, at the headset's rate      |--> SteamVR
|   latest Scene + head and hands right now    |
+------+---------------------------+-----------+
       | JSON lines                | JSON lines
       v                           v
 services/desktop.py         veron --dictation-worker
 apps, media, Steam, calls,  speech to text
 sharing
```

## Run

`scripts/deps.sh` installs all of this on Arch, Debian, Ubuntu, Fedora and
openSUSE, and .github/workflows/build.yml builds veron with it on each.

Use Linux with Rust, Bun, CMake, a C++ compiler, libclang, libxkbcommon,
PangoCairo, GdkPixbuf, glslc, FFmpeg's libraries with pkg-config, and a
Vulkan 1.1 graphics/compute device with VK_KHR_push_descriptor. Install
Xwayland for X11 clients. The binary uses the actions, services, scripts and
assets of the checkout it was built in, or those in `share/veron` beside its
`bin` once installed (src/files.rs).

The speech engine's Vulkan backend needs the Vulkan and SPIR-V headers to
build (`vulkan-headers` and `spirv-headers` on Arch). Without the packages,
run `scripts/vulkan-sdk.sh` once: it fetches the headers into `.vulkan-sdk`,
where `.cargo/config.toml` points the build.

The shell's desktop services (app list, notifications, the now bar, sounds
and audio routing) run in a Python companion, `services/desktop.py`. It needs
python-gobject and PipeWire with pipewire-pulse (`pactl`, `pw-cat`).
Without it the desktop still runs, with an empty launcher and no sound.

The now bar below the taskbar shows what plays, the call in Discord's desktop
app and the threads of T3 Code. **Calls and threads** in the control panel
turns each on and off, which
`~/.config/veron/taskbar.json` remembers, and connect to them the first time.
Discord asks in its own window, for StreamKit, which is
one of the few apps it lets see calls. T3 Code asks on a page in the browser,
and gives leave to read for 30 days. The tokens are in `~/.local/state/veron`.
Discord puts mute and deafen back as they were when veron ends.

A thread has the status its row in T3 Code's sidebar has, as far as T3 lets
other apps know. It does not say that a thread has been read, so Failed, Woke
and Done stay for an hour. It does not say that a snooze ran out, so a thread
shows as Woke only if veron was running then. Limited shows as Failed, Goal as
Working, and Request not at all.

Selecting a thread, the people in a call or a player opens more of it,
hovering over its pill (src/ui/shell/activity.rs). While a thread is open the companion
reads its last 12 messages every 1.5 s. src/ui/shell/talk.rs sets them, off the
frame thread, with the sizes and spacing of T3 Code's `.chat-markdown` styles
but in veron's fonts, Google Sans Flex and Google Sans Code. It does not color
code. A picture in a message shows if it is a file here.

Cinema sound in theater also needs the SWH LADSPA plugins (`swh-plugins` on
Arch); without them its button says so and stays off.

```sh
cargo build
cargo run -- -- foot
cargo run -- --headless -- env GDK_BACKEND=wayland zenity --info --timeout=3
cargo run -- --headless -- xmessage hello
```

The child inherits the nested WAYLAND_DISPLAY and, when available, DISPLAY.
The compositor prints both for other clients. Ctrl+C shuts it down, its
clients with it. Headless mode runs the client compositor without SteamVR, the scene or live input.

### As a service, in and out of the headset

veron is a service of the desktop session (`scripts/veron.service`), so it
is nobody's child but systemd's. `veron --install`, run with SteamVR closed,
installs the unit and puts veron in SteamVR's library, with the pictures in
assets/steam. It neither enables nor starts anything, and `veron --uninstall`
takes it all out again. Both run scripts/steam-install.py. That script with
`--steam`, and Steam closed, also puts veron in Steam's own library, with a
poster, banner, hero, logo and icon.

```sh
systemctl --user start veron     # start it
veron --attach                   # go into the headset, and say why if it cannot
veron --status                   # in the headset, waiting, or out of it, and why
veron --quit                     # end veron and every app in it
journalctl --user -u veron -f    # its log, and each app's under the app's name
```

(`veron` is target/release/veron.) The library entry does the first two
and ends. In VR the control panel has Quit veron, which asks once more.
Only one veron runs: it listens on `$XDG_RUNTIME_DIR/veron.control`
(src/control.rs). Headless ones do not listen, and there may be many.

src/vr/headset.rs goes into the headset and out of it, on threads of its own
so that the apps never wait for SteamVR:

- veron never starts SteamVR. It looks for `vrserver` every two seconds and
  goes in once that has been up for eight, unless a game has the scene by
  then. A headset that is not connected yet (error 215) or a SteamVR that is
  on its way out (119) means trying again.
- SteamVR asks applications to quit when it ends, when a game takes the
  scene, and half a minute after the headset is gone, and kills those still
  connected five seconds later. veron disconnects at once instead. Its apps
  run on at ten frames a second until somebody can see them.
- SteamVR refuses every other application while it waits for one chosen in its
  library. The service is not what SteamVR started, so it says which entry it
  is with `STEAMVR_APPKEY`, as SteamVR does for its own children.
- After SteamVR has gone and come back veron goes back in by itself. If the
  same SteamVR is still up, a game has the scene or the user closed
  veron there, so it stays out until the library entry or `--attach` asks.
  Asked, it goes in whoever has the scene.
- The Vulkan device is made without SteamVR, with every sharing extension
  its client library knows of; `Gpu::suits` checks what SteamVR really wants
  when connecting. OpenVR's function tables live and die with a `Session`,
  and the thread that draws the eyes is joined before that ends.

## Packages and releases

`packaging/PKGBUILD` packages the checkout it is in: `makepkg -si` there
builds and installs it. To release, set the version in Cargo.toml, push, and
push a tag of the same number, such as `v0.1.0`. GitHub then builds
everything and publishes it (.github/workflows/release.yml):

| File | For | Made by |
|---|---|---|
| `veron-x86_64.pkg.tar.zst` | Arch | packaging/PKGBUILD |
| `veron-amd64.deb` | Ubuntu 24.04, Debian 13 and newer | packaging/portable.sh |
| `veron-x86_64.rpm` | Fedora, openSUSE | packaging/portable.sh |
| `veron-x86_64.tar.gz` | other Linux with glibc 2.39 | packaging/portable.sh |

The names never change, so `releases/latest/download/<file>` is always the
newest. portable.sh builds one binary in Ubuntu 24.04 with its own FFmpeg and
x264 linked in, which puts that binary under the GPL. packaging/files.sh says
where the files of every package go. `packaging/install.sh`, the one-line
install, finds out which package a system takes and has its package manager
install that.

The website is site/, plain files. `bunx wrangler deploy` in there puts it on
veron.pxlkt.com (site/wrangler.jsonc). Its download menu links to the files
above, and says that there is no release for as long as GitHub knows of none.
Each section stays while the next dissolves in over it, by how far one has scrolled
(`place` in site/main.js). What is on the page is real: `python3 site/panels.py` makes
the pills of the now bar from the real panels, and `site/film/render.ts` films the videos
in the real rooms, with the renderer browsers have (web/src/render). On the screens there
are Spring and SuperTuxKart, whose makers the footer names, as their licenses want;
render.ts says where they come from. Where the camera flies and who is there is in
site/film/shots.ts. Film them again when a room changes, or there is a new one. The page
fetches each whole, as the server does not send parts of a file, which Safari wants of a
video.

An installed veron has its own `veron.service`. `veron --install` removes the
one a checkout left in `~/.config/systemd/user`, which would win over it.

## Window controls

Normal toplevels are offered 1440 × 810 logical pixels. At 1200 pixels per
meter that gives 1.20 × 0.675 m at 1.5 m distance. Transient dialogs keep
their own sizes. The center starts at (0, 1.45, 0) facing −Z in standing space.

Windows stand anywhere, at any distance, and once they stand
nothing turns them, lines them up or puts them back (src/layout.rs). A
new window opens 1.5 m away a little below eye level, facing you, or as near
to there as it can be seen whole without covering another: to the right,
then the left, then above, then farther round.

What is held slides straight for a small move and turns to face you on the
way round you (src/hold.rs). The laser slides the point it holds over the
plane the thing faced along; reaching out or in, or the stick
at up to 1 m/s, takes that plane along, from 0.2 to 9 m. A reach along the
laser counts for three times the distance the thing is at, so 15 cm takes a
window from 1.5 m to well over 2, and never for less than itself. Toward 30°
off straight at that plane, the point passes into swinging round at the
distance it has there.
Whatever you let go of looks straight at your eyes from where you put it, and
stands like that until it is taken again: one touch squares it. In the hand it
gets there on the way. It keeps what it is off by where it was taken, and ever
less of that the farther round you it has gone (`SLIDE`), so a small move
hardly turns it, there is no jump, and it can go to your side, behind you or
overhead. Coming back does not turn it askew again. Let go, it comes round the
rest of the way about the point you held (`Hold::squared`), in about 0.2 s. If
it has to slide clear of another window, it faces you from there. Looking
around while holding it does not turn it; your eyes have to move 25 cm first.
What nobody touches never turns, wherever you go. The taskbar, the separate
keyboard and the window into the real world do the same. What is shown trails
the hand by about 0.1 s (`Trail`), which keeps a hand's tremor out of it.

The one rule kept is that windows do not go through or cover one another
where they stand together. Two windows, pill and bar included, have to be
clear of each other, or one has to be 12 cm nearer. A held window that would
break that slides past the other in its own plane, by the shortest way.

A group is columns of windows side by side, each column as wide as its
widest window, with no limit to either way; one bar under the bottom window
nearest its middle moves it all. Its windows tilt toward you a little the
farther they are from its middle, 0.42 radians a meter and at most 0.8. They
are hinged at the edges they share, so they meet there and never cross.
Carried, a group turns so that the part of it in front of you, where you
look, is straight before you: slide it along and each window in turn faces
you squarely. All of it to one side, it faces you with its middle.
Joining, resizing or taking a window out moves the group only as far as
the others make it.

- A window opens in the group you face: beside the window your head points
  at if that is at an end of its row, or else at the nearest free place, right
  before left and the side before above. None of the others moves for it.
  Facing no group, or with no room there, it opens on its own in front of you.
- Windows replace each other: a browser's profile picker closes and its window
  opens, in either order. A window that opened in a group takes a place in it if
  the one you faced closes within 4 seconds, and one that opens within 4 seconds of
  another closing goes where that was. Moved by hand, it stays where it is.
- Grip a pill with either controller and release it on a drop zone above,
  below, left or right of a window in another group to join it there:
  above or below any column, or beside the outermost window of a row.
  Release elsewhere to stand it there on its own.
- Grip the bar, or anywhere on a window, to move its group; it stays held
  where the laser met it. The grip never reaches the client, and neither
  does a trigger pressed while holding. Either stick or pad pushes and
  pulls it.
- Use either trigger on the three round pill buttons. Minimize takes the
  window out of the world, freeing its space while its group closes up: it
  collapses into its pill, which flies into the app's taskbar icon and
  fades there. Restoring plays that backward and puts it back beside the
  same window of its group, or where it stood, or the nearest free spot.
  The seat puts the window on the theater's screen. The ⌟ resize
  handle stands just outside a window's bottom-right corner and fades in
  while a laser is within 15 cm of it; it is pressed only off the window,
  so a press anywhere on the window, its corner included, reaches the
  client. Hovered it brightens; held with the trigger it presses in and
  glows, rides the laser and a dashed outline previews the new size,
  resized about the center within the client's size hints and 64–8192
  pixels per axis. The client is asked for a new size only once it has
  answered the last one (a Wayland client acknowledged the configure and
  committed a frame for it), and for the final size on release, so a slow
  client catches up instead of drowning in configures. A missing hicolor
  app icon falls back to a window glyph.
- Apps' icons are found by the freedesktop icon theme rules (src/themes.rs):
  the theme picked in KDE's settings or GTK's, its dark variant first, then
  those it builds on, hicolor and /usr/share/pixmaps.
- The interface's icons are SVG files in `assets/icons`, built into the binary
  and drawn as paths by `src/glyph.rs`: Material Symbols Rounded (filled), and
  Lucide for T3 Code's statuses, as in its sidebar. To add one, put its file
  there and a line in the list at the top of that module.

## The scene

Everything is drawn in one scene with depth, for each eye, at the size
SteamVR asks for: the environment, the windows, their pills and bars, drop
zones, every shell surface, the controllers and the lasers. What is nearer
hides what is farther, except that a theater room never hides the desktop:
the taskbar and the windows are drawn over its seats and walls. Only the
theater's screen (`ZOrder::Room`) stands in the room.

- Each frame the compositor describes the world as a `Scene` (src/scene.rs):
  the sky, optional room geometry, a list of `Quad`s (a picture on a `Placement`: pose, size in
  meters and bend) and the lasers. `Placement` (src/geom.rs) is the one
  shape that is both drawn and pointed at, so a laser meets a surface
  exactly where it is seen, flat or bent.
- A render thread (src/scene/presenter.rs) waits on the headset's frame
  clock, takes the latest scene and draws it for both eyes with the head
  and hand poses of that moment. The Wayland loop only ever hands it a new
  scene, so it never waits on the headset, and the world stays steady in
  the headset when a client makes the compositor late. The two threads
  share the GPU's one queue under a lock (`Gpu::work`).
- src/vulkan/raster.rs draws it at 4× MSAA with a reversed, infinite depth
  buffer: the sky (src/eye.frag evaluates src/environment.glsl along every
  pixel's ray, in the world's level frame (`Layout::ground`), so the environment
  turns with the user and never leans) or the room with its screen,
  after which the depth is cleared, then the controllers' SteamVR render
  models with their moving parts, then the quads from far to near (src/sheet.vert,
  src/sheet.frag), then the lasers, whose dot faces the eye and is drawn over
  what is up to 10 cm in front of it. Surfaces on one plane are ordered by
  their layer (`ZOrder`).
- A laser stops at the first thing it meets: a shell surface anywhere on
  it (`ui::touch`), a window's controls or a window. What is behind is
  neither lit nor pressed. An open panel has the pointer to itself, also where
  a laser misses it (`Shell::holds`): the apps and chairs behind feel nothing,
  and a press beside it only closes it. The keyboard is the exception, as it
  types into what is behind it. The render thread re-aims each laser from where
  its hand is now, so it stays on the controller between the compositor's
  frames.

## Environments

Sclimmer uses the mockup shader with two baked scenes, pxlkt and aurora,
a 55-second morph each way and continuous rotation. Undertow, Orrery and
Lanterns use spherical directions with reduced contrast in front. Black
clears the eyes and draws no sky. Passthrough is the real world, see below.

The control panel picks the desktop environment and the theater panel picks
theater's own, which goes back when theater ends. Switching cross-fades.
Theater opens in The Marquee, an Art Deco cinema. The Rooms tab shows the
room's own plan, seen from above, with your seat on it, and switches for the
house lights and screen glow. It opens from **Change Seat** under the rooms.
Press another seat to sit there: the view goes
dark for a blink and the room is then seen from that seat. Sitting down, also with
**Sit** or Y, turns you to where the chair faces: in the dark, the desktop comes round
to your head (`shell::turn`). Once you sit, only your head moves: your body stays with
the chair. The room stands so that the seat's eyes are where your head
was when you sat down, however low you sit, and from every seat the whole
picture clears the chairs in front for someone as tall as people are. The left stick stands you up and walks,
1.7 m a second, the way you look: your avatar's eyes as high as it has them over
the floor, 1.6 m for one as tall as people are, which knows the
rows' steps, and round furniture and walls (src/environment/world/walk.rs, from
the plan's `ground`). It takes a moment to set off and to stop, and pushing
against something slides along it. What is more than 0.65 m up is no step.
Held in, the stick runs. A jumps, or gets
you up, and a tap of Y sits you down on a seat within 0.8 m or gets you up.
A seat is yours until you are 0.6 m away from it. Press a seat to sit down again, or point at a chair in the room
and press **Sit**: while standing, or while the taskbar is out with no panel. Only the
pill itself can be pressed, from up to 4 m, and it stays away while you point at the film's
screen or right beside it. Every chair, stool and sofa of a room is a seat.
On the seat map a part that is far from the others, such as the cabin, has a place and a scale of
its own (`Chart` in src/environment/world.rs). A lobby is always in a room: Ambient is not offered in one,
and opening one from there leads to the last room. Otherwise, Ambient restores the sky choices and the adjustable
size and curve. The room
fits the film to its flat screen and stays fixed when the desktop moves.

**Penthouse** is one flat above the city that you can walk all through, with
the names of its parts on the seat map. **Deck** has a 6.96 m screen at the
railing and three loungers, the middle one being the home seat. **Living Room**
has three sofa seats facing a 3.16 m TV. **Bed** has three places on it, with a
2.74 m TV pitched down from the ceiling. Every room stays level, also when the
desktop leans back with you. The chairs of the deck and The Marquee stand 0.2 m back,
which leaves room for your head.

The film is on in the part you are in. Walk through a door and it goes dark
there and comes on where you are now; the other screens stay dark.
Choose **Day**, **Sunset** or **Night** beside the seat map. The whole
penthouse eases between them, starting at sunset and keeping the choice
for the session. The film lights the penthouse most strongly at night.

**Stillwater** is a round cedar deck on a mountain lake, with seven chaises in
two rows, two bowls of fire and a 20 m screen that stands in the water 16 m
off. The lake mirrors the film, and by night the aurora over the peaks slowly
takes up its colors. It has the same three times of day. Nothing keeps you on
the deck: off its last step, or with a leap, you fall into the lake. The view
drops without turning or shaking until your eyes are just over the water, all
color drains away (src/drained.glsl), **WASTED** comes up before you in red, and 3.2
seconds later you are back in your seat, or beside it if someone has taken it.
Others see you fall and then sitting there again. A plan whose `ground` has
`water` works like that. The other rooms have none.

From the back of the deck a jetty leads to a cabin on stilts, which can be
walked into: a porch, and a room with a stove, a sofa, a bed, a kitchen and a
television, which has the film while you are in there
(src/environment/world/cabin.rs). The fires, two bowls beside the deck and the stove, are
marched through by src/fire.frag after the people are drawn, as they are see-through. No
seat has one before its screen (`no_fire_is_before_the_screen`). It stands no farther off than where others in
a lobby can still be told of: src/lobby/wire.rs refuses places over 50 m away.

**Wave Pool** is an indoor pool with a wave machine, white loungers in two rows and a 14 m
screen over the deep end. The floor slopes down into the water: walk in, and from
about the chest on the waves lift you as they come and carry you a little forth and back.
Fall in, kick with the button that jumps or slap it with a hand, and it splashes.
Beside the loungers lies a pile of tubes. Y takes one along, or **Take a Tube** as you point
at it, and with it round you, you float higher and sooner. It is concrete all round, and
echoes like it. Two doors at the side lead to a diner and a gift shop, each with screens
of its own that show the same film. The room is
a file, worlds/wave-pool.json, and only its water has code of its own: see [WORLDS](WORLDS.md).

Each physical world in src/environment/world.rs supplies a plan, a preview
and a geometry builder. The plan (`Plan`) is its perimeter, its
stage and every seat with its shape and where its eyes are, in meters, made
from the same numbers as the geometry, so the picture on the panel is the
room. The compositor caches the indexed mesh.
Both eyes and screenshots draw it with their own perspective and depth.
At most once every 32 ms, src/swatch.comp filters the window into a
32 × 18 field of overlapping colour averages. Room surfaces sample that
field once, with distance, surface orientation and material controlling
how much screen light reaches them. In ambient mode it supplies the halo.

### How the rooms are lit

How light spreads in The Marquee, the penthouse, the cabin at Stillwater and the wave pool is
worked out beforehand, by src/environment/world/bake.rs, which only the tests
build. It takes the mesh of world.rs, dresses it in what world/finish.rs or the world's file says
each material is, follows light through the room, and writes to `rooms/`, which
is checked in and built into the binary:

- the mesh, with a place for each surface in the pictures of light
- the light on everything, by kinds: day, dusk, night (in the cinema its guide
  lights), lamps and the film, in the penthouse one for each part's screen
- where each kind mostly comes from, which lets the relief of a material show
- the room all round, for what is shiny in it

src/environment/interior.rs adds the kinds up on the GPU, for the time of day
and the house lights, whenever those change (src/room-light.comp, room-way.comp
and room-round.comp). So a frame looks its light up, and src/surface.glsl adds
the material, the film's light and what is mirrored.

A room is drawn twice: its depth first, and then only what shows is lit. Both times
its clusters go from the nearest to the farthest, and the city and the sky come last.
What goes by the time of day alone is worked out at the corners (src/rates.glsl), and so
is the color of what is plain, which the baker marks with `PLAIN` in its kind.

After a change to a room's shapes, finishes or lamps run

    scripts/rooms.sh                # all of them, some minutes each
    scripts/rooms.sh penthouse 0.1  # one, `cabin` or `wave-pool`, as a rough draft
    cd web && bun run rooms         # the browser's smaller pictures

The test the_rooms_are_lit_as_they_are_built fails until that is done. How much
there is of each kind of light is `amounts` in src/room.glsl, and needs none of
it. The water of a pool is drawn last, over all that stands in it: src/water.frag has the
hall and the film mirrored in it, and lets the bottom through. What people stir in it, and
the drops they throw, are in one small picture ([WORLDS](WORLDS.md#the-pool)). The slope of its waves
comes from the corners. The materials' pictures come from scripts/materials.py: photographs by
[Poly Haven](https://polyhaven.com), which are in the public domain (CC0), and
some it draws.

The rest of Stillwater has open sky for light, so nothing of it is baked:
src/lake.glsl lights it as it is drawn, with the same pictures of materials.
The cabin is drawn first and hides what is behind it from whoever is inside. By
day and by night it is as bright as the deck beside it, as `raised` in bake.rs
keeps it, and its room a good deal brighter than it would be. The deck lies
over itself a lot, so its depth is drawn first and then only what shows is lit.
Its land and stars are drawn by direction when it is first entered, a tile a
frame (src/environment/valley.rs).

### The panorama

The compositor also keeps a 1024 × 512 panorama of the sky or a soft room tint
(src/environment.comp, src/lighting.comp) at up to 30 Hz. Nothing shows it:
it is what glass and zone blur sample, with the nearest window behind. The
blur is the same from both eyes and costs nothing per eye, which sampling
the drawn scene behind each surface would not be.

## Sharing

Apps ask xdg-desktop-portal for something to show, and it has one backend for
the whole session. scripts/portal.py makes that services/portal.py, a small
router started by the session bus. It looks at the process that asks: one
whose `WAYLAND_DISPLAY` is a veron's is handed on to veron's companion
(services/sharing.py), and any other to the desktop's own backend, as when
veron is not running. So it works for every app that uses the portal.

An app asks for a screen, a window or either. For a window the user picks one,
and for a screen they say whether it may have their entire view. That becomes
a PipeWire stream (src/share.rs). The frame thread only asks the GPU for a copy
of the window, without its shadow and at most 2560 × 1440 pixels large, when it
has changed and up to 60 times a second. The stream's own thread waits for the
copy and hands it out. A shared window keeps
being drawn while it is minimized or out of sight in theater. An app that asks
again while it runs gets what it had, if its first request wanted that.

The entire view is drawn for it by the scene thread (src/scene/cast.rs): the
scene once more, 1920 × 1080 from between the eyes, up to every other frame at
90 Hz. It has the controllers and lasers, and follows the head a little softly,
as a head's own movement is tiring to watch. Out of the headset the last
picture stands still. The cameras are not in reach, so the real world is dark
in it.

## Passthrough

The control panel's Passthrough button opens a window into the real world. The
headset shows the room in it where the room really is, whatever the window
does, so the window is only the hole, and the hole is a thing of the room
too: it stands rigid where it was put, and the head, turning, theater and
SteamVR recentering leave it there. Nothing dims it. A grip carries it like
any window (src/hold.rs): round the user at the distance it has, turning to
face them, and the stick pushes it behind the windows or pulls it in front,
which depth alone decides. Face me turns it to the user where it stands. In
theater its pill and resize handle come and go with the taskbar. It
opens and closes as an iris, as half a green is a green tint and not half a
view. It needs SteamVR 2.19 and Steam Link 2.1 on the headset; without them
the window says so.

Passthrough is an environment too, for the desktop and for theater's Ambient
tab: the sky is the real world. It opens from straight ahead as an iris
(src/iris.frag), for the same reason. Screenshots leave it black, as do
headsets that do not show it, and then a notice says why.

SteamVR shows the headset's cameras wherever the picture is pure green
(src/resolve.frag). veron turns that on in its own section of SteamVR's
settings, `pxl.veron`, only while the window is open, as the cameras use
battery, and takes it out again after (src/vr/passthrough.rs). Meanwhile
strong greens elsewhere are held just under the threshold, so nothing else
is seen through. That happens as each pixel's samples become one color, after
all blending. Alpha tells the window's own green from every other. Screenshots show the window dark.

## Shell

The design is in design/SHELL.md. The taskbar sits 1 m from the center
point, 0.83 m below it, leaning back 34°, until it is moved. Panels stand
above it and its keyboard lies below it, and go where it goes. One panel is
open at a time and the surroundings dim around it. Every surface is glass:
src/glass.comp blurs the panorama and the nearest window behind it.

| Input | Action |
|---|---|
| Either trigger | Left click, and press shell buttons |
| Grip tap, either hand | Right click; holding the grip still grabs |
| Grip, either hand | Grab pills, windows and their group bars, the taskbar or a panel by any bare part, the separate keyboard; carry an app icon |
| Left stick, in a room | Stand up and walk, or run while it is held in; the right one turns and scrolls |
| Either stick left/right | Turn for as long as it is held, or choose a game in the launcher's Games tab |
| Either stick up/down | Scroll, also the launcher's games, turn its pages, one after another while held, or push and pull a held group |
| A | Dictation on and off; in a room without the taskbar, jump, or get up |
| Y, tapped in a room without the taskbar | Sit down or get up, or take a tube from its pile |
| B, held | Radial menu at that controller |
| X | In theater, call the taskbar back or send it away; without it the lasers leave the picture alone |
| Y, held half a second | Face me: bring the desktop round in front of you, leaning back with you when you lie back |
| Knock the controllers together twice | In theater, game mode on or off; a game from the Games tab starts with it on |

All of these are SteamVR actions in actions/ and can be rebound. Face is the
left B on Index controllers and shares the left menu button with the
taskbar on Vive wands.

Lying back, hold Y: the desktop eases round and leans back until the place
windows open in is straight along your gaze and faces your eyes, with the
taskbar's home about 25° below it, 1 m away. Only the desktop leans: the
environment, the rooms and everyone in them stay level (`Layout::ground`). The head stays resting where it is
and sees the desktop as a seated head looking a little down does. From a seat, a gaze that is level or down, at
a window or at the taskbar, stands the desktop upright with eye level at
the head's height. The lean eases in between 11° and 23° of upward gaze, so
it never jumps with a small change (`Layout::facing`). Hold Y again sitting
up and the desktop stands upright. Recenter in the control panel does the same. Windows
keep the arrangement they are in: if none is in front of you afterwards, all
turn about you together until the nearest is, and a taskbar or separate
keyboard left where you would not find it comes home. In theater X
brings the taskbar up in front of you, whichever way you face. The lean is one rigid
turn of all of the desktop (`Layout::lean`), so turning, grabbing and
placement work as they do upright. In game mode Y is the game's and the
desktop stays where it is.

- The launcher lists the session's visible .desktop entries. Its search
  field brings up its own keys. Its pages stack top to bottom, with their
  dots down the right side, and slide with a stick's up and down or
  a trigger-drag up or down the grid, the pages following the laser one to
  one. A press that does not move the laser by about 3.5° opens the app.
- The launcher's Games tab has the chosen game on top with Play, and under
  it a row of posters, the 12 installed games last played. A stick's left and
  right, or a press, chooses one (the stick does not turn you there), and
  Play starts it here while Steam stays on the desktop. Below, every game
  has a small banner under the categories you made in Steam; the stick's up
  and down or a trigger-drag scrolls there, and a press brings that game to
  the top. Games that are not installed are dimmed, and Install opens Steam's
  dialog, which SteamVR shows in its menu. The pictures are those Steam has cached. What is
  hidden in Steam is left out, and so are games never played, categorized or
  looked at in the library, as only Steam can read the list of all you own.
  Categories Steam fills by itself are not on disk either. Steam's own entry
  for a game, in the Apps tab or on the taskbar, does the same. A game's
  windows (Proton's class, `steam_app_<app ID>`) are only ever on theater's
  screen, in game mode, in place of anything there: the newest shows,
  whether it is fullscreen, borderless or neither, and nothing is asked.
  Exit quits the game: all its windows are asked to close, as their × would,
  and a notice says so when one is still there after 10 s. Its taskbar icon
  turns to its next window. Theater ends with the game, 1.5 s after its last window, as
  many trade one for another to change mode.
- services/steam.py starts the game itself, on veron's X11 display, with
  the Proton chosen in Steam and the game's launch options, and changes no
  file of Steam's. Steam sees it as running, counts the playtime and uploads
  its saves when it ends. Before it starts, the saves are copied to
  `~/.local/share/veron/saves/<app ID>/` (the last 5 different ones) and
  Steam is asked to fetch newer ones. If it cannot, Play anyway is offered;
  if the two differ, the save to keep is chosen in Steam and the game does
  not start. Nothing in veron restores a copy yet; they are plain files.
- Games made for Linux, VR games, and ones never started in Steam are left
  to Steam, which opens them outside veron. The Steam files this reads
  (appcache/appinfo, logs/cloud_log.txt) are undocumented, so a Steam update
  can empty the tab or end a sync with "Steam didn't answer".
- Hover and press light a button in its own shape, from the corner radius
  each surface registers with its target.
- A grip on any bare part of the taskbar, or of a panel open above it, moves
  the taskbar and what is attached to it (its panels, its keyboard, toasts)
  and nothing else, the way windows move: anywhere, facing you, pushed
  and pulled with the stick. The 2 × 4 dots are only the sign for it.
- Each frame reads the hands first and then lays out and draws what they
  did, so nothing held trails its hand by a frame.
- The radial menu's Keyboard opens a second keyboard that belongs to
  nothing: it opens in front of you, moves on its own by any bare part, and
  goes with its × or the same wedge.
- A taskbar icon launches its app when it is not open, brings back its
  minimized windows and focuses one when it is open, and minimizes all its
  windows when one of them has focus.
- A single-instance app already running on the host desktop only pokes
  that copy when launched here. When a launch shows no window within 4 s,
  src/host.rs looks for the app's processes outside veron, by its entry's
  program, StartupWMClass and ID, skipping anything descended from veron
  or on a veron display. If it is there, a notice offers Move here, which
  sends SIGTERM to its main processes (not their helpers), waits up to 10 s
  and launches it here; it never kills, and says so when the copy stays.
  Nothing on the host is touched without that press. Steam can be moved like
  any other app; since SteamVR may close along with it, its notice says so
  before the press, and veron goes back in once SteamVR is started again.
  An app veron itself runs inside, such as the terminal it was started
  from, is not offered.
- The taskbar shows the pinned apps, then open apps that are not pinned,
  with a line under the ones that are open. Nothing is pinned to begin
  with. Grip an icon in the launcher and let go of it over the taskbar to
  pin it there; grip a taskbar icon to slide it to another place, or drop
  it off the bar to unpin it. The list is `~/.config/veron/pinned.json`
  (under `XDG_CONFIG_HOME` when that is set), an array of .desktop IDs.
  A window belongs to the app whose .desktop ID or `StartupWMClass` matches
  its app ID or X11 class; a window of no known app gets an icon that
  cannot be pinned.
- Hold B anywhere for the radial menu: it opens on the laser, 12 cm beyond
  the controller whose B it is, tilted as the controller is, and stays there.
  Turn or move that controller (or push the stick) toward a wedge (Screenshot on top, Copy left, Keyboard
  at the bottom, Paste right) and let go; a trigger picks too. Only the direction counts,
  however far the hand goes; within 3 cm of where it opened nothing is
  picked. A controller pointing far aside opens it turned no more than 55° from
  facing you. Copy and Paste go to the window the laser was on when the menu
  opened, or else to the focused window, as Ctrl+C or Ctrl+V, so a
  terminal that wants Ctrl+Shift+C does not copy. Which hand's B it was
  comes from reading the action per hand; the default bindings put it on
  the right B only, since the left hand's spare button is face me.
- Screenshot frames the middle of the view with corner brackets locked to
  the head and counts 3 · 2 · 1; B cancels. At zero the render thread
  draws the scene once more as the left eye sees it, without the
  controllers and lasers (src/capture.rs; the brackets and the count are
  already gone from that frame), cropped to the frame, and veron saves
  it to `~/Pictures/Screenshots/veron-YYYY-MM-DD-HHMMSS.png` and puts it
  on the clipboard as `image/png` and as a file URI.
- The clipboard is shared between Wayland and X11 clients, veron itself
  and the host desktop, in every format and both ways. The host is
  reached as a client of its compositor through `ext-data-control-v1`,
  which KWin and the wlroots compositors offer and which needs no keyboard focus. Nothing is read until
  someone pastes: the paste gets a pipe straight to the copying app.
  Without the protocol veron says so once and the clipboard stays inside.
- Notifications are those of the desktop veron runs in, whichever it is. The
  companion listens on the session bus to the calls apps make to
  org.freedesktop.Notifications (services/notices.py) and leaves the name to
  the desktop, whose own notifications go on as before.
- Each client's audio is panned to where its window is, by stream volume.
- Dictation types what the default microphone hears into the focused
  window. The model is Parakeet Unified
  (`parakeet-unified-en-0.6b-Q8_0.gguf`) through transcribe.cpp 0.6.0 on
  Vulkan, with Silero (`silero-vad-v6.2-F32.gguf`) filtering silence on the
  CPU. `VERON_SPEECH_MODEL` and `VERON_SPEECH_VAD` name other files.
  Words are typed as the model commits them and a pause ends the sentence;
  a caption close above the taskbar, in theater too, shows what is being heard, with round
  Backspace and Enter buttons at its end. Backspace deletes a word, with
  Ctrl+Backspace, or with Ctrl+W in an app whose desktop entry says it is a
  terminal; held, it deletes more. The caption stays while a laser is on it, so the
  buttons can be reached after dictation stops. While it listens, other
  apps' microphones are muted (services/microphones.py), so a call does not
  hear what is typed. A turns dictation on and off, and its failures are
  notifications. **Dictation** in the control panel says how it writes, kept in
  `~/.config/veron/dictation.json`: **Smileys** (src/dictation/faces.rs)
  types “colon three” as :3 and “smiley face” as :), and **Capitals** starts
  sentences with one.
  `veron --install` downloads the models, and `veron --get-speech` only those,
  to `~/.local/share/veron/speech`.
  Without a Parakeet model dictation says so and stays off; without Silero it runs
  unfiltered. Hesitations (um, uh, erm) are left out. transcribe.cpp, ggml and Silero VAD are MIT licensed
  and linked into the binary; the Parakeet weights are under NVIDIA's Open
  Model License and are not distributed with veron.
- Buttons are felt, not heard. The other cues are a haptic in
  assets/haptics.json and a sound of the same name. veron comes with no
  sounds: it plays WAV files put in `~/.local/share/veron/sounds`, such as
  `pickup.wav`, and is silent without them. Game mode is felt only, with dictation's rising
  and falling patterns.
- Who joins a lobby is told of with a toast, in theater too, where those of apps
  stay away. Do Not Disturb has none.
- Game mode, in theater only: knock the controllers together twice and they
  become a virtual Xbox 360 pad for the game (a uinput device,
  045e:028e, with phys `veron/gamepad`), so SDL, Steam Input and Proton
  treat it as XInput. Sticks, clicks, triggers (analog), grips as bumpers
  and A/B/X/Y map straight across. One knock switches to a layer where Y is
  View, B is Menu and the left stick is the D-pad; knock again to switch
  back. A knock is a fast approach, of 0.35 m/s or more, that stops with less
  than 5 cm between the controllers' shapes, from their unsmoothed poses
  (src/gamepad/tap.rs). Bringing them together gently is not one. The first time ever,
  a dialog above the taskbar explains this with a diagram of the mapping, on
  outlines of the Quest 3's controllers and an Xbox pad at one scale. It stays
  until its × or a double knock closes it; until then the lasers work and the
  pad rests. `~/.config/veron/game.json` keeps that it was read. The game's
  rumble plays on the controllers, its strong motor on the left hand and its
  weak motor on the right. A pill says so when it turns on or off. Knock twice or leave
  theater to give the controllers back. The game's inputs are the
  `/actions/game` set in actions/, active only in game mode. The user
  needs write access to /dev/uinput.
- When an app in veron wants to show a screen or a window, as in a call, a
  panel offers veron's windows with a live picture of each
  (src/ui/shell/share.rs). Cancel, or putting the panel away, declines. The now
  bar tells of a shared window and has the button that stops it. See Sharing.
- When a client asks for fullscreen, a prompt offers theater mode. Kept as
  a window, it is fullscreen within its own window. A window on the theater's
  screen whose app leaves fullscreen leaves theater with it; in a lobby it goes
  beside the screen instead (`theater::request`), as others are still there. In
  theater the window fits the room’s screen (6.7 m wide in The Marquee).
  With the taskbar away theater is only for watching: lasers pass the
  picture by, so a stray hand does not bring up a player's controls.
  Its audio plays unpanned, as loud as the theater panel says, in steps of 10 %
  (`theater::Volume`, kept in `~/.config/veron/theater.json`): the companion sets
  the volume of the app's own streams. Guests hear a lobby's film as loud
  as ever, as src/lobby/sound.rs undoes it for them, and a browser has a volume of
  its own. Cinema sound routes it through
  services/cinema.conf, a
  PipeWire filter chain with a convolution room and a gentle compressor.
  Windows opened in theater, and open windows whose taskbar icon is
  clicked there, stand in an arc above the taskbar. Each app lays itself
  out at 1024 × 640 and is shown 80 cm wide. The seat button on its pill
  trades it for the window on the screen (`theater::swap`), and the minus button
  minimizes it into its taskbar icon, on the desktop too; press the icon to have
  it back. The pill is the desktop's own (`chrome::pill_buttons`). Leaving
  theater, pulled windows fly back to their spots and every mini window
  gets its own size back; those opened in theater open on the desktop.
- The camera, from the button in the corner of the theater panel, takes pictures
  of the room and whoever is in it. See Camera.

Motion is time-based: src/ui/anim.rs has the curves from the mockup's reel,
and src/ui/stage.rs eases every window to where the layout puts it and
brings it in and out.

## Camera

src/ui/shell/camera.rs is the camera's window: what it sees, and a row of buttons
under that. The window stands in the room's own frame, so walking, turning
and another seat leave it where it is, and a grip moves it like any window
(`grab::Handle::Camera`). It opens in front of you, again so in another room, and
closes with theater. While a panel is open its buttons are not there for the
lasers.

- It looks out of the window's back, away from you. **Flip** has it look out of
  the front, at you.
- The white button takes a photo. The **timer** takes one after 5 s, and is
  called off with a second press.
- A hand that holds the window tilts it freely, as a camera in the hand: it goes
  exactly as the controller does, and stays that way when let go. Other windows
  turn to the user instead.
- **−** and **+** zoom from 0.6 to 4 times.
- As a **drone** it leaves its window, which goes on showing what it sees. The
  left stick flies it level, ahead and to the sides. The right one turns it,
  slower when zoomed in, and moves it up and down, or tilts it while the right
  trigger is held. `camera::fly` takes both sticks before `theater::stride`
  gets them, so nobody walks or turns. A trigger whose laser is on something
  still presses that. Press **Drone** again and it stays where it is while the
  sticks and the trigger are yours again; once more, and it flies on from there.
  The × in the picture's corner has it back in its window. Flip turns it to you. It stays over the floor and within 20 m of its
  window, and goes through walls. You see it as a white circle.

`Backend::filmed` describes the world as the camera sees it: the room, the film,
the others, and you. Nothing else of the desktop is in it: no
window, panel, name tag, laser or controller, nor any camera, and it is not
dimmed by an open panel. `camera::people` is where it asks for everyone. You are
in it whole, in the avatar you wear, posed from your head and hands as others see
you (`lobby::body`). That avatar is loaded while the camera is out.

The picture in the window is 640 × 360, drawn at most 30 times a second on the
compositor's thread and only once the last one is done. A photo is 2560 × 1440,
one more drawing of the same (`Backend::photograph`), and is saved, copied and
told of as a screenshot is. a_camera_takes_pictures_of_everyone_here prints what each costs
beside an eye's view, and exports each mode and two photos to VERON_SCENE_DIR.

Others see a white circle where the camera is, with "Fox’s camera" over it. It is
one sheet, drawn by src/ui/shell/tags.rs beside the names over heads: it faces who
looks, and is seen through walls as those are. A browser has the same camera
(web/src/ui/shell/camera.ts), and downloads its photos.

## Lobbies

Friends watch the theater screen together (src/lobby). The host's veron is the
server, and nothing else is: it listens on 127.0.0.1 alone, and a Cloudflare
quick tunnel, which `cloudflared` opens without an account, usually makes that
reachable. The code friends type is the tunnel's name without its
`.trycloudflare.com`.

```
 host                                             guests
 the screen -> FFmpeg (H.264) -+                  +-> veron: a window (player.rs)
 its sound  -> PipeWire (Opus) +-> server -> tunnel
 room, seats, heads and hands -+   (axum)         +-> browser: web/dist
 everyone's voices  <- (Opus) -> server <- tunnel <- guests
```

- **One socket each.** Text messages are JSON: who joined, the room, the seats.
  Binary ones are pictures, sound, and where everyone's head, hands and
  fingers are (src/lobby/wire.rs). Guests send only their seat, those, their voice,
  the files of their avatar, whether they are muted, and how far they have got
  with the film. The screen is output only, and nothing of theirs reaches the
  host's apps.
- **The film** (film.rs) is the window on the theater screen, scaled on the GPU
  and encoded by the graphics card if it can. Resolution and frame rate are the
  host's, and set the most bandwidth it takes for each guest: 8 Mbit/s at 1080p
  and 60. A window that does not change is sent four times a second, and nothing
  is encoded while nobody watches. FFmpeg is a library here (codec.c, codec.rs):
  as a program it keeps a picture or two to itself. Whole pictures are large and
  take long to arrive, so there are none but for who joins or lost something.
- **Falling behind.** Guests say which picture was the last to reach them
  (`Seen`), and that they lost some or decode too slowly (`Lost`). To a guest
  who is 0.7 s behind the host sends nothing more of the film until they have
  caught up (server.rs), and then a whole picture. Without that the film would
  wait in the tunnel.
- **The sound** (sound.rs) is only that of the app on the screen, in packets of
  10 ms.
- **When it is due.** The host stamps every picture and packet of sound. Guests
  watch how long those take (due.rs) and show each at its stamp and nearly the
  longest of the last ten seconds, so the delay is what the connection needs and
  no more. What happens once in that time does not count. Pictures and sound
  share it. The sound follows by playing up to 1 % faster or slower, or by
  leaving out or repeating a piece where nobody hears it (track.rs), and what is
  missing is guessed. Sound may be 80 ms after its picture; if headphones take
  longer, the pictures wait.
- **The screen can be empty.** With others there, taking the window off it, or
  closing it, leaves theater open with a black screen, and any window goes on it
  next. Exiting theater asks first, as that closes the lobby or leaves it.
- **Voices** (voice/) are on unless muted, which is remembered. RNNoise
  (`nnnoiseless`) takes the noise out of the default microphone and says what is
  speech (mic.rs), and only that goes out, at 32 kbit/s. The host passes it on.
  Each listener mixes for themselves (mixer.rs): a voice waits for as long as
  its way here takes, as the film does, then reaches each ear as late, as loud
  and as dull as it would from where that head is and faces (space.rs). The
  beginning of a sentence is held back until it is known to be speech; its
  packets say for how long, and the listener makes up for it instead of being
  late from there on. Nothing takes out echoes, so wear headphones or the
  headset.
- **Every place sounds as it looks.** acoustics.rs has the size of each room, what
  its walls swallow and how long it rings, and works out its first
  reflections and its tail. All of it is quiet beside the voice. Under the sky (`open`) there is
  no tail, only what the floor and a wall nearby give back. Browsers fetch the same as WAV from
  `/lobby/acoustics/`. Passthrough adds nothing.
- **A room is heard by itself** while nothing plays: the wave pool laps and hums,
  a fridge runs in its diner, and Stillwater has small waves, wind in its pines and a stove
  in its cabin. The Marquee and the penthouse are silent. src/ambience.rs plays what
  acoustics.rs or the room's file names, one of
  assets/ambience, in a stream of its own, as loud as theater's volume says. It fades
  in 1.5 seconds once anything plays: a player on the desktop, or the sound of
  whatever is on the screen, which services/audio.py watches for games that tell
  nobody. It takes 4 to come back. In a lobby the host says when (`Room::plays`), so
  it is as quiet for everyone. scripts/ambience.py makes the files from recordings
  in the public domain and says whose they are. A wave is heard as it is seen
  to break: the loop is as long as the waves' own, and begins where they are.
- **People are heard to walk and splash**, from the side they are on, and all but
  silently while a film plays. src/ui/shell/steps.rs works out steps from where
  everyone is seen, as long as the avatars' own, so a lobby sends none. Each floor of a
  plan says what it is (`Tread` in world/walk.rs): wood, boards, carpet or tile, and what
  is under water is water. steps.ogg and splash.ogg have the sounds.
- **Captions** are the host's to turn on. A process of their own
  (`veron --captions-worker`, src/dictation/captions.rs) has dictation's models.
  One copy of the model takes everyone in turn: what someone has said since they
  last paused is read again for each 0.6 s more of it. It needs the Parakeet
  model, which knows English only.
- **Tags** (src/ui/shell/tags.rs) hang over heads: a picture, a name, and while
  they speak the color of dictation, with captions above. Further away they are
  larger, so they can be read from any seat.
- **The tunnel** (tunnel.rs) has its name before the world does. Whoever asks for
  it too early is told for a minute that there is none, so the code shows only
  once Cloudflare's own nameservers all know it, 3 to 15 seconds in. On some
  days that takes them minutes. The menu says so, and veron keeps waiting: the
  name does come, and another tunnel would wait as long again.
- **A domain of the host's own** (domain.rs), under **Address** in the menu, gives
  every lobby the same link and none of that wait. They sign in to Cloudflare
  in their browser and pick a domain, once. `cloudflared` then makes a tunnel
  and has `veron.` under that domain lead to it, or `veron-` and a number if that
  is taken: what is there already is never replaced. It runs in a home of its
  own, so the user's `~/.cloudflared` is neither read nor changed. What it signed
  in with is deleted, and only the key to that tunnel stays, in
  `~/.local/share/veron/cloudflare`. Picking another domain deletes the old
  tunnel if it is in the same account, but its name stays in that domain's DNS.
  The code of such a lobby is its whole name.
- **Guests in veron** (guest.rs) get the film as a window of veron's own
  (player.rs) that goes straight to theater. The graphics card decodes it, and
  its pictures reach the compositor without being copied. Their room follows the
  host's and their seat is their own. Closing the window or leaving theater
  leaves the lobby.
- **Guests in a browser** get web/dist from the host, so both are always of the
  same version. `scripts/build.sh` builds it with veron; without it no lobby opens.
  It is read when a lobby opens. If something it is built from has changed since
  (`old` in src/lobby/server.rs), Host Settings say that it is out of date.
- **Everyone** wears their avatar ([AVATARS](AVATARS.md), src/avatar): the head
  and hands go where theirs are, fingers curl as theirs do on the controllers,
  the seat or the way they walk poses the rest, and the mouth follows their
  voice. A walk is worked out from how the head moves over the floor
  (src/avatar/gait.rs), so it is the same for a stick and for real steps, and
  nothing more is sent for it. Whoever has chosen none is a Tworpian (assets/avatars/tworpian,
  made by web/scripts/tworpian.ts). The card on the right of the panel shows
  yours and leads to the Dressing Room (src/ui/shell/dressing.rs), where
  Tworpians choose a color and accessories.
- **You see yourself** in a room as well (src/ui/shell/me.rs), and nowhere else:
  your avatar without its head, and with a neck that ends under the collar. When you look
  down at yourself your neck bends and your chest stays behind your eyes. **You look out of its eyes** (`Build` in
  src/avatar/figure.rs, `Theater::world`): the room is scaled about your head by
  how much smaller than people your avatar is, so that you stand as high in it as
  others see you stand, sit as high as it sits, and your own hands fit its arms.
  A small one therefore sees less over the chairs in front. The room's frame is the only
  one with a scale (`Pose::scale`); panels, windows and the camera keep the size
  they have. What is told to others stays in people's measure
  (`Theater::human`), and `Theater::stance` and `Figure::step` go back from it, so
  it fits whatever they draw. Where a
  seat has them lower than a back is long, you lie farther down in it
  (`slouch` in src/avatar/figure.rs). Your hands take the place of the controllers.
- **Fingers** come from the headset if it tracks them. A controller only
  guesses, from what is touched. While it is not shown in the hand, those guesses
  make VRChat's gestures (`gesture` in src/avatar/figure.rs): fist, open hand,
  pointing, victory, rock and roll, finger gun, thumbs up.
- **Controllers** are in everyone's hands while the taskbar is out. Others see
  drawn ones (assets/controllers.glb, made by web/scripts/controllers.ts), in the
  palm of whatever hand an avatar has. You see the real ones, so your lower arms are drawn
  a second time in the desktop's layer: fingers go in front of a controller, and a
  panel does not cover the hand that points at it.
- **People here** leads to a page for each of the others: how loud they are for
  you, up to twice as loud, or muted for you alone. That is forgotten with the
  lobby. The host can send them an avatar from there.
- **Cameras** of others are a circle with whose it is over it. A `Body` has the camera's pose after the hands, if there is one, under a
  bit of its own.

Name, password, address, quality, microphone and captions are in
`~/.config/veron/lobby.json`.
Password, quality and captions are under **Host Settings**, beside Change Seat,
which opens with the code when a lobby does.

## Integration

- src/main.rs dispatches Wayland and calloop, polls input and renders.
  src/pace.rs tracks the headset's beat clock and starts each compositor frame
  so that it ends just before the headset asks for its next picture, keeping
  spare margin only as wide as the clock's observed waver; apps see a display
  with the headset's refresh rate (60 Hz without a headset). The presenter
  takes the scene only once the headset has asked. Between ticks the loop
  waits on Wayland and DMA-BUF fence readiness so the theater screen's frame
  callback can be held until just early enough for that client's recent render
  and fence time (with fast fallback after an overrun), and a late
  theater-screen commit or fence arriving right before the beat is still
  composed and published in time. At 90 Hz a vsynced game then sees about 7 ms
  of added lag from button press to presenter on steady frames (close to the
  5.6 ms half-frame floor). src/layout.rs owns group transitions and src/ui
  builds one frame of surface descriptions for rendering and picking.
  src/chrome.rs declares the window controls and their local hit regions.
- src/ui/shell has one module per shell surface. Each draws a `Canvas`
  display list in mockup pixels, where a button registers the rectangle it
  paints. src/ui/shell/services.rs is the typed protocol to the companion,
  which keeps that channel out of reach of the apps it launches: their output
  goes to veron's log.
- services/capture.py finds capture cards, which are whatever the kernel
  captures video from, webcams too, and **Captures** in the control panel
  opens one in a window. mpv shows it: 60 frames a second come before a larger
  picture, and the sound is that of the PipeWire source on the same hardware,
  about 0.1 s behind. Dictation does not mute it as it does microphones.
- src/gamepad holds game mode's mapping table, knock detector and rumble
  bookkeeping, and the uinput device; src/ui/shell/game.rs is the mode and the
  dialog. The pad has a thread of its own (src/gamepad/player.rs), which reads
  the controllers every 2 ms, also refreshes them immediately before the
  theater screen's frame callback fires, and answers the game's rumble
  requests at once, so none of it waits for a compositor tick. `Controllers`
  in src/input.rs lets it and the desktop read one at a time.
- src/dictation runs speech recognition in a second process of the same
  binary (`veron --dictation-worker`), so model loading and inference stay
  off the frame thread and a fault in the native engine cannot take the
  desktop down. src/link.rs is its JSON-lines pipe.
- src/registry.rs owns the window IDs, logical geometry, surface layers,
  Event and Command. Adjust SCALE and PIXELS_PER_METER in src/geom.rs. A rigid 3×4
  transform anchors the center of the window geometry. Overhanging client
  content expands the texture and offsets its center without moving the window.
- src/compositor.rs handles xdg-shell, popup grabs, the seat, viewport and
  scale protocols, DMA-BUF feedback and transaction blockers. src/x11.rs
  starts rootless XWayland and handles X11 mapping and configure requests.
  Override-redirect X11 windows are composited into their parent's picture.
- src/vulkan.rs and src/compose.comp
  import single-plane ARGB/XRGB/ABGR/XBGR8888 with queried modifiers, stage
  ARGB/XRGB shm directly and composite premultiplied layers. Source buffers
  survive through GPU completion. Synchronization is implicit only. Each
  changed panel is fully recomposed, with one submission in flight per panel.
- src/vr.rs interfaces with OpenVR, through a `Library` whose place
  src/vr/stand_in.rs takes in tests. src/input.rs reads actions, intersects
  both rays and routes one Wayland pointer. Each laser is steadied by a One
  Euro filter: held still it ignores the hand's tremor, and the smoothing
  eases off as the hand speeds up. The last trigger hand takes
  priority when both hit. Either trigger sends click. A quick still grip tap
  right-clicks where the grip went down (within 0.25 s and 6° of laser,
  `ui::SLACK`); a click lands where it was pressed.
  A trigger held down drags: from 3.4° of laser on within the first 0.25 s, and
  from 0.7° after that (`input::HELD`). The app has the drag to itself until the
  trigger lets go, also past the window's edges and behind veron's own controls
  (`Placement::reach`). Once an app starts a drag and drop, its icon is drawn at the pointer
  and any window can have it. An app that asks to be moved, by the title bar it
  draws, has its group held as a grip would, but not in theater.
  the_trigger_drags in src/smoke.rs plays all of it.
  Scroll uses either stick or pad: gentle for a light push, gliding to a
  start and a stop, and capped at 600 px/s. The face buttons are bound per
  controller in actions/; the generic binding is a template for compatible
  paths.

Drain Registry::events() each tick and enqueue Registry::command() values.
Hit coordinates are root-surface logical pixels, with hand 0 left and 1 right.
Use Command::Focus to select keyboard focus and Command::Key to forward an
evdev code, press state and timestamp. Host keyboard capture is not connected.
No global device grab runs. src/clipboard bridges the selection between
Wayland, X11, veron and the host. Command::Close and
Registry::request_size act on mapped IDs. For Event::Requested(id, mode, on),
respond with Command::Respond(id, mode, Some(on)) to accept or None to decline.
Choose size independently. Requests made before mapping are delivered on map.

## Checks

```sh
cargo clippy --all-targets -- -D warnings
cargo test
cargo test -- --include-ignored --test-threads=1
```

The ignored tests need Vulkan, Xwayland, Python, PyGObject, GTK3 and GTK4,
and write access to /dev/uinput and the joystick event node it creates.
With VERON_SPEECH_SAMPLE set to a 16 kHz mono 16-bit WAV of speech, the
transcribes_a_recording test runs the installed speech models over it.
They simulate controller poses, both grips and trigger transitions, check
popup mapping, dismissal and resizing, and read back window, panorama, zone
and eye pixels. Set VERON_SCENE_DIR to an existing directory to export
what an eye sees as PNGs: of every environment from the
each_eye_sees_a_sharp_whole_environment test, and of the whole desktop for
both eyes (windows, the taskbar with hands in front of and behind it, the
launcher, theater) from the_world_through_each_eye, of a tilted group,
windows, the taskbar and the separate keyboard put anywhere, the radial menu,
the control panel, the passthrough window (green where the headset shows its
cameras) and the desktop faced from a pillow from
windows_and_the_taskbar_put_anywhere_through_each_eye, and of the seat plan
and the views from three seats from a_seat_is_taken_on_the_plan.
apps_outlive_the_headset takes SteamVR and the headset away and brings them
back, with a stand-in for both, while a client stays open.
Set `VERON_GAMES` to a file with one `games` event of the companion's to see
the Games tab of shell_readback with real pictures.

two_verons_watch_together and a_browser_watches_along host a lobby and join it,
the second with Chrome through web/scripts/guest.ts. Set `VERON_AVATAR` to an
avatar's folder to have the browser wear it, and `VERON_AVATARS` to a folder of
them to have the verons wear the last. Both talk, into no real
microphone and out of no real speaker. Set `VERON_SPEECH_SAMPLE` to a 16 kHz mono
WAV of someone speaking English to have captions too. Set `VERON_TUNNEL=1` to have
them go through Cloudflare rather than stay on this computer.

Set `VERON_ART_DIR` to assets/steam when running library_art to draw the
library pictures again.

The companion's own tests are in services: run test_steam.py there as it is,
and test_desktop.py under dbus-run-session with VERON_PRIVATE_BUS=1.
The theater_light_and_parallax test exports bright and dark views of The
Marquee and all three times of day on the deck to VERON_SCENE_DIR.
With --nocapture it also reports full-resolution headless eye timings.
The penthouse_views test exports views around each pillow and sofa seat,
plus the terrace looking in and an exterior view, and lake_views those of
Stillwater. look_at_a_walk exports an avatar's steps: the one in VERON_AVATAR,
or else the Tworpian.
Set VERON_FILM to a local 16:9 still to replace the two-colour test
pattern. Set VERON_THUMBNAIL_DIR to an existing directory when running
the animated_scenes test to export RGBA8 thumbnails and 1024 × 512 panoramas.
Set WAYLAND_DEBUG=client to inspect the events delivered to GTK.
