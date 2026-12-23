//! The pictures of what rooms are made of, for all of them.
/** As Layer in src/environment/world/finish.rs. */
export const MATERIALS = [
  "velvet", "leather", "quilt", "carpet", "walnut", "parquet", "deck", "plaster", "linen",
  "teddy", "wool", "concrete", "marble", "metal", "leaf",
];
const TILE = 512;
/** The most of them that one mesh has: SLOTS in src/environment/world/bake.rs. */
const MOST = 24;
const ANISOTROPY = 4;

const materialUrl = (name: string) => new URL(`../../assets/materials/${name}.avif`, import.meta.url).href;

export async function ask(url: string): Promise<Response> {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`Failed to fetch ${url}: ${answer.status}`);
  return answer;
}

export async function picture(url: string): Promise<ImageBitmap> {
  return createImageBitmap(await (await ask(url)).blob(), {
    colorSpaceConversion: "none",
    premultiplyAlpha: "none",
  });
}

/** Pictures go up as they are. */
export function plain(gl: WebGL2RenderingContext): void {
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, 0);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
}

/** The stack that is bound looks right from the side too. */
export function slanted(gl: WebGL2RenderingContext): void {
  const has = gl.getExtension("EXT_texture_filter_anisotropic");
  if (has) gl.texParameterf(gl.TEXTURE_2D_ARRAY, has.TEXTURE_MAX_ANISOTROPY_EXT, ANISOTROPY);
}

type Stacks = [colors: WebGLTexture, reliefs: WebGLTexture];
/** Layers from here on are printed for one world alone: `PRINTS` in
 *  src/environment/world/file.rs. */
const PRINTS = 64;
/** What the rooms are made of, one stack of pictures for all of them. */
export class Materials {
  private small: Stacks | null = null;
  private large: Stacks | null = null;
  private readonly asked = new Map<number, Promise<void>>();

  private readonly own = new Map<string, Stacks>();

  constructor(private readonly gl: WebGL2RenderingContext) {}

  /** Of one pixel each: the mean of every picture, and flat. */
  get bare(): Stacks {
    if (this.small) return this.small;
    const { gl } = this;
    gl.activeTexture(gl.TEXTURE0);
    this.small = [this.stack(1, MOST), this.stack(1, MOST)];
    for (const [i, gray] of [[90, 90, 90, 255], [128, 128, 160, 255]].entries()) {
      gl.bindTexture(gl.TEXTURE_2D_ARRAY, this.small[i]!);
      const all = new Uint8Array(MOST * 4).map((_, i) => gray[i % 4]!);
      gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, 1, 1, MOST, gl.RGBA, gl.UNSIGNED_BYTE, all);
    }
    return this.small;
  }
  get full(): Stacks {
    if (this.large) return this.large;
    this.gl.activeTexture(this.gl.TEXTURE0);
    return (this.large = [this.stack(TILE, MATERIALS.length), this.stack(TILE, MATERIALS.length)]);
  }

  private stack(size: number, layers: number): WebGLTexture {
    const { gl } = this;
    const texture = gl.createTexture()!;
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
    gl.texStorage3D(gl.TEXTURE_2D_ARRAY, Math.log2(size) + 1, gl.RGBA8, size, size, layers);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D_ARRAY, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    slanted(gl);
    return texture;
  }

  /** Done once `full` has all of `layers`. */
  async load(layers: number[]): Promise<void> {
    const missing = layers.filter((l) => !this.asked.has(l));
    if (missing.length > 0) {
      const batch = this.fetch(missing);
      for (const layer of missing) this.asked.set(layer, batch);
      // They can be asked for again.
      batch.catch(() => missing.forEach((l) => this.asked.delete(l)));
    }
    await Promise.all(layers.map((l) => this.asked.get(l)));
  }

  /** The stack of a room that has prints: they and its materials, in the order of
   *  its mesh. */
  async dress(room: string, layers: number[]): Promise<Stacks> {
    let made = this.own.get(room);
    if (!made) {
      const urls = layers.map((l) => (l < PRINTS ? MATERIALS[l]! : `../rooms/${room}/print-${l - PRINTS}`));
      const pictures = await this.pictures(urls);
      this.gl.activeTexture(this.gl.TEXTURE0);
      made = [this.stack(TILE, layers.length), this.stack(TILE, layers.length)];
      this.own.set(room, made);
      this.fill(made, layers.map((_, i) => i), pictures);
    }
    return made;
  }

  private pictures(names: string[]): Promise<ImageBitmap[][]> {
    return Promise.all(
      ["", "-relief"].map((kind) => Promise.all(names.map((name) => picture(materialUrl(name + kind))))),
    );
  }

  private async fetch(layers: number[]): Promise<void> {
    const pictures = await this.pictures(layers.map((l) => MATERIALS[l]!));
    this.fill(this.full, layers, pictures);
  }

  private fill(stacks: Stacks, layers: number[], pictures: ImageBitmap[][]): void {
    const { gl } = this;
    plain(gl);
    gl.activeTexture(gl.TEXTURE0);
    stacks.forEach((texture, kind) => {
      gl.bindTexture(gl.TEXTURE_2D_ARRAY, texture);
      for (const [i, layer] of layers.entries()) {
        const from = pictures[kind]![i]!;
        gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, layer, TILE, TILE, 1, gl.RGBA, gl.UNSIGNED_BYTE, from);
        from.close();
      }
      gl.generateMipmap(gl.TEXTURE_2D_ARRAY);
    });
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, null);
  }

  dispose(): void {
    for (const t of [...(this.small ?? []), ...(this.large ?? []), ...[...this.own.values()].flat()]) this.gl.deleteTexture(t);
  }
}
