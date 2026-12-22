import { expect, test } from "bun:test";
import { type Film, act, player } from "./film.ts";

const film = (): Film => ({
  title: "A film",
  size: [1920, 804],
  picture: () => null,
  playing: false,
  position: 5,
  length: 60,
  loud: 1,
  volume: 0.95,
  close() {},
});
test("the player's buttons stay within the film", () => {
  const f = film();
  act(f, "back");
  expect(f.position).toBe(0);
  for (let i = 0; i < 7; i++) act(f, "forward");
  expect(f.position).toBe(60);
  act(f, "louder");
  expect(f.volume).toBe(1);
  act(f, "toggle");
  expect(f.playing).toBe(true);
});
test("a film of unknown length is not sought in", () => {
  expect(player({ ...film(), length: 0 }, true).seeks).toBe(false);
  expect(player({ ...film(), volume: null }, true).volume).toBe(false);
});
