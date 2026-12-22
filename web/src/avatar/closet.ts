//! src/avatar/closet.rs: the avatars there are to wear and what each has on:
//! the Tworpian, and those a guest has opened, for as long as the page is.
import { outfit, settle, toggle } from "./folder.ts";
import { Avatar, type Look, PLAIN } from "./mod.ts";

export class Closet {
  avatars = [Avatar.tworpian];
  /** Which folders are no avatars, and why. */
  troubles: string[] = [];
  /** The one they wear, and the expression they have. */
  avatar = Avatar.tworpian;
  expression: string | null = null;
  /** What each avatar has on, once they have chosen it. */
  private kept = new Map<string, string[]>();
  /** Wear one that has come. */
  add(avatar: Avatar): void {
    this.troubles = [];
    const known = this.avatars.findIndex((a) => a.key === avatar.key);
    if (known < 0) this.avatars.push(avatar);
    this.choose(known < 0 ? this.avatars.length - 1 : known);
  }
  /** What it has on. */
  worn(): string[] {
    const { folder, key } = this.avatar;
    const worn = this.kept.get(key);
    return worn ? settle(folder, worn) : outfit(folder);
  }
  /** The same, as others are told. */
  shown(): Look {
    const { parts } = this.avatar;
    const { expression } = this;
    if (!Object.keys(parts).length) return { ...PLAIN, expression };
    return { parts, worn: this.worn(), expression };
  }
  choose(i: number): void {
    const avatar = this.avatars[i];
    if (avatar) [this.avatar, this.expression] = [avatar, null];
  }
  /** Put the item with this place in the wardrobe on, or take it off. */
  toggle(item: number): void {
    const { folder, key } = this.avatar;
    const id = folder.wardrobe[item]?.id;
    if (id !== undefined) this.kept.set(key, toggle(folder, this.worn(), id));
  }
  /** Have the expression with this place, or none if they have it. */
  express(i: number): void {
    const id = this.avatar.folder.face.expressions[i]?.id ?? null;
    this.expression = id === this.expression ? null : id;
  }
}
