# For whoever works on Veron

- **The browser version is always up to date.** Whatever changes in veron changes
  in `web/` in the same commit, for every part that a browser has too: rooms, the
  interface, avatars, lobbies, sound, how one moves and what buttons do. That is as
  much a part of the work as its tests. What a browser cannot have goes on the list
  in [docs/WEB.md](docs/WEB.md#what-a-guest-does-not-have), with why.
- Before a change is done, `bun run check`, `bun run parity` and `bun run build`
  pass in `web/`. Parity compares only the states that are played to it, so a new
  panel, button or behavior gets a step in `cases` of src/ui/shell/web.rs. Its limits
  are not loosened to have it pass.
- After a merge, run `bun run sync` and `bun run build` in the checkout veron runs
  from: `web/generated` and `web/dist` are not in git, and lobbies hand out what is
  in `web/dist`.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) says how it all fits together, and is
  kept true too.
