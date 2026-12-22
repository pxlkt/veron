//! src/avatar/closet.rs: the avatars there are to wear and what each has on:
//! the Tworpian, those a guest has opened, which app/wardrobe.ts keeps, and those
//! the lobby's host has sent, for as long as the lobby is.
import { change, outfit, outfits, settle, toggle, without } from "./folder.ts";
import { Avatar, type Fetch, type Look } from "./mod.ts";

/** How many avatars a host can send, and what their keys begin with. */
const LENT = 8;
const FROM = "lent/";

/** Which of their own they are, by its key, and what each has on. */
export interface Kept {
  avatar: string;
  worn: Record<string, string[]>;
}
export class Closet {
  avatars = [Avatar.tworpian];
  /** Which folders are no avatars, and why. */
  troubles: string[] = [];
  /** The one they wear, and the expression they have. */
  avatar = Avatar.tworpian;
  expression: string | null = null;
  /** What each avatar has on, once they have chosen it. */
  private kept = new Map<string, string[]>();
  /** Who has just sent them which avatar, until they look. */
  news: string | null = null;
  /** The one of their own they last wore. */
  private own = Avatar.tworpian;
  /** How many are on their way, of this lobby's. */
  private sent = 0;
  private lobby = {};
  /** Have one there is not yet among theirs. */
  hang(avatar: Avatar): void {
    const { avatars } = this;
    if (avatars.some((a) => a.key === avatar.key)) return;
    const lent = avatars.findIndex((a) => a.theirs);
    avatars.splice(lent < 0 ? avatars.length : lent, 0, avatar);
  }
  /** Wear one that has come, instead of what they had of the same name. Returns
   *  the keys of those. */
  add(avatar: Avatar): string[] {
    this.troubles = [];
    const { key, folder } = avatar;
    const same = (a: Avatar) => a.key !== key && a.key && !a.theirs && a.folder.name === folder.name;
    const old = this.avatars.filter(same).map((a) => a.key);
    for (const was of old) {
      const worn = this.kept.get(was);
      if (worn && !this.kept.has(key)) this.kept.set(key, worn);
      this.kept.delete(was);
    }
    this.avatars = this.avatars.filter((a) => !same(a));
    this.hang(avatar);
    this.choose(this.avatars.findIndex((a) => a.key === key));
    return old;
  }
  /** Someone called `from` has sent them this one. Who has chosen none has it on
   *  at once. */
  async lend({ parts, worn }: Look, fetch: Fetch, from: string): Promise<void> {
    const { lobby } = this;
    if (this.avatars.filter((a) => a.theirs).length + this.sent >= LENT) return;
    this.sent++;
    try {
      const avatar = await Avatar.of(parts, fetch, FROM + Object.entries(parts).sort().join());
      await avatar.models(worn);
      if (this.lobby !== lobby) return;
      this.news = `${from} sent you ${avatar.folder.name}`;
      if (this.avatars.some((a) => a.key === avatar.key)) return;
      this.kept.set(avatar.key, worn);
      this.avatars.push(avatar);
      const plain = `${this.worn()}` === `${outfit(this.avatar.folder)}`;
      if (this.avatar === Avatar.tworpian && plain) this.choose(this.avatars.length - 1);
    } finally {
      if (this.lobby === lobby) this.sent--;
    }
  }
  /** The lobby is over, and with it what its host has sent. */
  giveBack(): void {
    [this.lobby, this.sent, this.news] = [{}, 0, null];
    for (const { key, theirs } of this.avatars) if (theirs) this.kept.delete(key);
    this.avatars = this.avatars.filter((a) => !a.theirs);
    if (this.avatar.theirs) [this.avatar, this.expression] = [this.own, null];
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
    return { parts, worn: this.worn(), expression: this.expression };
  }
  /** What `recall` takes. */
  keeps(): Kept {
    const own = this.avatars.filter((a) => !a.theirs).map((a) => a.key);
    const worn = [...this.kept].filter(([key]) => own.includes(key));
    return { avatar: this.own.key, worn: Object.fromEntries(worn) };
  }
  /** Have them be who they were, with everything on as it was. */
  recall(kept: Partial<Kept> | null): void {
    for (const [key, worn] of Object.entries(kept?.worn ?? {}))
      if (Array.isArray(worn)) this.kept.set(key, worn.filter((id) => typeof id === "string"));
    this.choose(this.avatars.findIndex((a) => !a.theirs && a.key === kept?.avatar));
  }
  choose(i: number): void {
    const avatar = this.avatars[i];
    if (!avatar) return;
    [this.avatar, this.expression] = [avatar, null];
    if (!avatar.theirs) this.own = avatar;
  }
  /** Have all clothes of the outfit with this place on and no others, or take
   *  off those of it that are. */
  change(outfit: number, on: boolean): void {
    const { folder, key } = this.avatar;
    const name = outfits(folder)[outfit];
    if (name !== undefined) this.kept.set(key, (on ? change : without)(folder, this.worn(), name));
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
