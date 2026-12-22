//! What there is to wear, and what of it the next lobby still has.
import { readFileSync } from "node:fs";
import { expect, test } from "bun:test";
import { Closet } from "./closet.ts";
import { needs } from "./folder.ts";
import { Avatar } from "./mod.ts";

const at = new URL("../../../assets/avatars/tworpian/", import.meta.url);
const plain = JSON.parse(readFileSync(new URL("avatar.json", at), "utf8"));
/** Bun's do not say which folder they were in. */
const file = (name: string, what: BlobPart) =>
  Object.assign(new File([what], name), { webkitRelativePath: "" });
/** A folder like the Tworpian's under this name, with this said of it. */
function folder(name: string, about = ""): Promise<Avatar> {
  const json = JSON.stringify({ ...plain, name, about });
  const others = needs(Avatar.tworpian.folder, plain.wardrobe.map((i: { id: string }) => i.id))
    .filter((n) => n !== "avatar.json")
    .map((n) => file(n, readFileSync(new URL(n, at))));
  return Avatar.open([file("avatar.json", json), ...others]);
}
test("who they were and what each had on is there the next time", async () => {
  const [fox, wolf] = [await folder("Fox"), await folder("Wolf")];
  const closet = new Closet();
  closet.add(fox);
  closet.toggle(0);
  const worn = closet.worn();
  closet.add(wolf);
  closet.choose(1);
  const kept = JSON.parse(JSON.stringify(closet.keeps()));
  const next = new Closet();
  for (const avatar of [wolf, fox]) next.hang(avatar);
  next.recall(kept);
  expect(next.avatar.key).toBe(fox.key);
  expect(next.worn()).toEqual(worn);
  // Without its folder they are the Tworpian, and nothing breaks.
  const bare = new Closet();
  for (const what of [kept, null, {}, { avatar: 3, worn: { "": "all" } }]) bare.recall(what);
  expect(bare.avatar).toBe(Avatar.tworpian);
});
test("one that is added again is there once, with what it had on", async () => {
  const closet = new Closet();
  const [was, now] = [await folder("Fox"), await folder("Fox", "newer")];
  closet.add(was);
  closet.toggle(0);
  const worn = closet.worn();
  expect(closet.add(now)).toEqual([was.key]);
  expect(closet.avatars.map((a) => a.key)).toEqual(["", now.key]);
  expect(closet.worn()).toEqual(worn);
  expect(closet.add(now)).toEqual([]);
});
