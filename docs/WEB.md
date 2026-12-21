# The browser client

`web/` is theater mode for whoever has no veron: the same rooms, the same
light and the same interface, in a page or a headset's browser (WebXR). It is
TypeScript with three.js under it. It runs from `bun`:

```sh
cd web
bun install
bun run sync     # take over what changed in the Rust source
bun run dev
bun run check    # types and tests
bun run parity   # compare the interface and the rooms with veron's own
```

## One source

The Rust program is where things are decided. The client is made to follow it
with as little work as there can be:

- **Shaders** are not copied. The client compiles the `.glsl`, `.vert` and
  `.frag` files in `src/`, which `sync` turns into GLSL ES 3.
- **Rooms** are not modeled again. `sync` exports each world's mesh, plan,
  seats and screen from src/environment/world.rs.
- **The interface** is written in TypeScript, one file for each Rust file
  under the same name (`src/ui/shell/theater.rs` is `web/src/ui/theater.ts`),
  with the same functions in the same order. Both draw through a `Canvas` with
  the same methods, so a change in one reads the same in the other.
- **Parity** finds what was missed. veron writes down what it draws in many
  states, item by item, and the client has to draw the same list. A
  difference is reported with the state, the item, both values and the file
  to change.

web/src/contract.ts is what the interface and the renderer know of each other.
