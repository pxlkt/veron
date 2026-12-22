//! src/avatar/dressed.rs: someone in their avatar, and how they get there:
//! getting one takes a moment, which nobody waits for. What they had on before
//! stays until then.
import type { Skin, Wear } from "../contract.ts";
import { Figure, type Now } from "./figure.ts";
import { type Item, type Look as Style, seen, settle } from "./folder.ts";
import { Avatar, type Fetch, type Look, type Parts, controllers, sameParts } from "./mod.ts";
import { BONES, type Model, REST } from "./model.ts";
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
    readonly controllers: Wear,
  ) {}
  /** Gets all that is worn. */
  static async of(avatar: Avatar, worn: string[], seed: number): Promise<Dressed> {
    const rig = rigOf(avatar.folder, await avatar.models(worn), worn, await controllers());
    const skin = async (look: Style): Promise<Skin> => ({
      look,
      picture: look.picture == null ? null : await avatar.picture(look.picture),
    });
    const items = seen(avatar.folder, worn);
    const wears = rig.models.map(async ({ model, looks, morphs }, i): Promise<Wear> => ({
      model,
      skins: await Promise.all(looks.map(skin)),
      // Clothes hide what they cover of the body, and of nothing else.
      left: i === 0 ? await leftOf(avatar, model, items) : model.parts.map(() => null),
      near: rig.models[i]!.bones.map((b) => rig.near[b]!),
      bones: new Float32Array(BONES * 12),
      morphs,
    }));
    return new Dressed(new Figure(rig, seed), await Promise.all(wears), await controllersOf());
  }
  step(now: Now, since: number): void {
    this.figure.step(now, since);
    for (const [i, wear] of this.wears.entries()) {
      this.figure.bones(i, wear.bones);
      wear.morphs = this.figure.morphs[i]!;
    }
    this.figure.controllers(this.controllers.bones);
  }
  /** All of it that is seen by others, or by their own eyes. Those have the
   *  real controllers before them. */
  frame(): Wear[] {
    const { own, held, rig } = this.figure;
    // Whatever else is in a hand that has a controller is put away.
    const all = this.wears.filter((_, i) => !rig.models[i]!.held.some((has, h) => has && held[h]));
    if (!own && held.some(Boolean)) all.push(this.controllers);
    return all;
  }
}
const GREYS: Record<string, number> = { Shell: 0.86, Plate: 0.13, Button: 0.24 };
/** What is in their hands while they use the taskbar. */
export async function controllersOf(): Promise<Wear> {
  const model = await controllers();
  return {
    model,
    skins: model.parts.map(({ material }) => {
      const grey = GREYS[material]!;
      const color: Style["color"] = [grey, grey, grey];
      return { look: { color, look: "plain", solid: 1, holes: false, thin: false }, picture: null };
    }),
    left: model.parts.map(() => null),
    near: [true, true],
    bones: new Float32Array(BONES * 12),
    morphs: [],
  };
}
/** By the body's parts, the indices of the triangles these items leave of it,
 *  where they hide any. A triangle goes if its middle is on black. */
async function leftOf(avatar: Avatar, body: Model, items: Item[]): Promise<Wear["left"]> {
  const left: Wear["left"] = body.parts.map(() => null);
  for (const [material, file] of items.flatMap((i) => Object.entries(i.hides))) {
    const image = await avatar.picture(file);
    const { width: w, height: h } = image;
    const context = new OffscreenCanvas(w, h).getContext("2d", { willReadFrequently: true })!;
    context.drawImage(image, 0, 0);
    const { data } = context.getImageData(0, 0, w, h);
    const at = (v: number, n: number) => Math.min(Math.max(Math.trunc(v * n), 0), n - 1);
    for (const [i, part] of body.parts.entries()) {
      if (part.material !== material) continue;
      const rest = new DataView(part.rest.buffer, part.rest.byteOffset);
      const all = left[i] ?? part.indices;
      const stays: number[] = [];
      for (let k = 0; k < all.length; k += 3) {
        const corners = [all[k]!, all[k + 1]!, all[k + 2]!];
        const [u, v] = [0, 4].map(
          (to) => corners.reduce((sum, c) => sum + rest.getFloat32(c * REST + to, true), 0) / 3,
        );
        if (data[(at(v!, h) * w + at(u!, w)) * 4]! >= 128) stays.push(...corners);
      }
      left[i] = new Uint32Array(stays);
    }
  }
  return left;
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
  /** Whether that is for their own eyes. */
  own = false;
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
    dressed.figure.own = this.own;
    dressed.step(now, since);
    if (now.stance === "Shown") this.whole ??= Frame.whole(dressed.figure);
    this.seen = dressed.frame();
  }
  figure(): Figure | null {
    return this.dressed?.figure ?? null;
  }
}
