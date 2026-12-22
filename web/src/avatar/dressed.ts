//! src/avatar/dressed.rs: someone in their avatar, and how they get there:
//! getting one takes a moment, which nobody waits for. What they had on before
//! stays until then.
import type { Skin, Wear } from "../contract.ts";
import { Figure, type Now } from "./figure.ts";
import { type Look as Style, settle } from "./folder.ts";
import { Avatar, type Fetch, type Look, type Parts, sameParts } from "./mod.ts";
import { BONES } from "./model.ts";
import { Frame } from "./photo.ts";
import { rigOf } from "./rig.ts";

/** What is not there yet, because someone is still sending it, is asked for
 *  again: this long apart, in milliseconds, and longer each time, this many
 *  times. */
const AGAIN = 700;
const TRIES = 9;

export class Dressed {
  private constructor(
    readonly figure: Figure,
    /** As they are after the last `frame`. */
    readonly wears: Wear[],
  ) {}
  /** Gets all that is worn. */
  static async of(avatar: Avatar, worn: string[], seed: number): Promise<Dressed> {
    const rig = rigOf(avatar.folder, await avatar.models(worn), worn);
    const skin = async (look: Style): Promise<Skin> => ({
      look,
      picture: look.picture == null ? null : await avatar.picture(look.picture),
    });
    const wears = rig.models.map(async ({ model, looks, morphs }): Promise<Wear> => ({
      model,
      skins: await Promise.all(looks.map(skin)),
      bones: new Float32Array(BONES * 12),
      morphs,
    }));
    return new Dressed(new Figure(rig, seed), await Promise.all(wears));
  }
  step(now: Now, since: number): void {
    this.figure.step(now, since);
    for (const [i, wear] of this.wears.entries()) {
      this.figure.bones(i, wear.bones);
      wear.morphs = this.figure.morphs[i]!;
    }
  }
}
/** Someone who has something on, or is about to. */
export class Dressing {
  private wanted: { parts: Parts; worn: string[] } | null = null;
  /** The avatar they have, whose files need not be got again. */
  private avatar: Avatar | null = null;
  private dressed: Dressed | null = null;
  /** What a picture of all of them shows, if they are shown off. */
  whole: Frame | null = null;
  /** As they were at the last step. */
  seen: Wear[] = [];
  /** Why they are not dressed as they want to be. */
  trouble: string | null = null;

  private wants(parts: Parts, worn: string[]): boolean {
    const w = this.wanted;
    return w !== null && sameParts(w.parts, parts) && `${w.worn}` === `${worn}`;
  }
  /** Whether they wear what someone who looks like this does, or will soon. */
  has(look: Look): boolean {
    return this.wants(look.parts, look.worn);
  }
  /** Have them wear one that is here from now on. */
  wear(avatar: Avatar, worn: string[], seed: number): void {
    if (!this.wants(avatar.parts, worn)) void this.change(avatar.parts, worn, seed, async () => avatar, 1);
  }
  /** Have them look like someone else, whose files are got like that. */
  copy({ parts, worn }: Look, fetch: Fetch, seed: number): void {
    if (!Object.keys(parts).length) this.wear(Avatar.tworpian, worn, seed);
    else if (!this.wants(parts, worn))
      void this.change(parts, worn, seed, () => Avatar.of(parts, fetch), TRIES);
  }
  private async change(
    parts: Parts,
    worn: string[],
    seed: number,
    get: () => Promise<Avatar>,
    tries: number,
  ): Promise<void> {
    const wanted = { parts, worn: [...worn] };
    this.wanted = wanted;
    this.trouble = null;
    const known = this.avatar && sameParts(this.avatar.parts, parts) ? this.avatar : null;
    const wear = async (avatar: Avatar, worn: string[]) => {
      const dressed = await Dressed.of(avatar, settle(avatar.folder, worn), seed);
      if (this.wanted === wanted) [this.avatar, this.dressed, this.whole] = [avatar, dressed, null];
    };
    // Nobody is invisible while their avatar is on its way.
    if (!this.dressed && Object.keys(parts).length)
      await wear(Avatar.tworpian, []).catch(console.error);
    let avatar = known;
    for (let i = 1; this.wanted === wanted; i++) {
      try {
        avatar ??= await get();
        return await wear(avatar, worn);
      } catch (e) {
        if (this.wanted !== wanted) return;
        if (i >= tries) {
          console.error("avatar:", e);
          this.trouble = (e as Error).message;
          return;
        }
        await new Promise((done) => setTimeout(done, AGAIN * i));
      }
    }
  }
  /** Their avatar and what they have on of it, once it has come. */
  on(): [Avatar, string[]] | null {
    const { avatar, wanted } = this;
    return avatar && wanted && sameParts(avatar.parts, wanted.parts) ? [avatar, wanted.worn] : null;
  }
  /** Go on to how they are now. */
  step(now: Now, since: number): void {
    const { dressed } = this;
    if (!dressed) return;
    dressed.step(now, since);
    if (now.stance === "Shown") this.whole ??= Frame.whole(dressed.figure);
    this.seen = dressed.wears;
  }
  figure(): Figure | null {
    return this.dressed?.figure ?? null;
  }
}
