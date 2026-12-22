//! src/icons.rs: pictures for the interface. They load in the background, and
//! until one is there, or when it cannot be read, there is none.
import type { Pair } from "./geom.ts";

export type Picture = { image: CanvasImageSource; size: Pair };
/** Where pictures come from. The page and `bun run parity` each have their
 *  own. */
export interface Gallery {
  /** The icon of an app, by its name. */
  icon(app: string): Picture | null;
  /** A picture file. */
  art(path: string): Picture | null;
  /** The picture of a room or an environment, by its name. */
  preview(name: string): Picture | null;
  /** Counts what has loaded, for a drawing to be made again with it. */
  loaded: number;
}
export let gallery: Gallery = {
  icon: () => null,
  art: () => null,
  preview: () => null,
  loaded: 0,
};
export function use(other: Gallery): void {
  gallery = other;
}
/** Pictures by where the page has them. */
export class Files implements Gallery {
  loaded = 0;
  private known = new Map<string, Picture | null>();
  constructor(
    private icons: Record<string, string>,
    private previews: Record<string, string>,
    /** Those that are made here, by what they are called. */
    private made: (name: string) => Picture | null = () => null,
  ) {}
  icon(app: string): Picture | null {
    const at = this.icons[app];
    return at ? this.art(at) : null;
  }
  preview(name: string): Picture | null {
    const at = this.previews[name];
    return at ? this.art(at) : null;
  }
  art(path: string): Picture | null {
    if (!path) return null;
    const made = this.made(path);
    if (made) return made;
    const known = this.known.get(path);
    if (known !== undefined) return known;
    this.known.set(path, null);
    const image = new Image();
    image.onload = () => {
      this.known.set(path, { image, size: [image.naturalWidth, image.naturalHeight] });
      this.loaded += 1;
    };
    image.src = path;
    return null;
  }
}
