//! What veron itself knows of its rooms, from generated/worlds.json.
import type { World } from "../contract.ts";
import type { Pool } from "../ui/waves.ts";
import worldsData from "../../generated/worlds.json";

type Three = readonly [number, number, number];
interface WorldInfo {
  readonly name: string;
  readonly hasDaylight: boolean;
  readonly plan: {
    readonly parts: readonly {
      readonly screen: {
        readonly center: Three;
        readonly half: readonly [number, number];
        readonly angles: Three;
      };
      readonly copies: readonly unknown[];
    }[];
    readonly seats: readonly {
      readonly part: number;
      readonly row: string;
      readonly number: number;
      readonly eye: Three;
    }[];
    readonly home: number;
    readonly ground: { readonly pool: Pool | null };
  };
  readonly items: readonly unknown[];
  /** What a world that is a file has in place of code of its own: how many of its
   *  parts have a picture all round. */
  readonly own?: { readonly tiles: number };
}

export const WORLDS = worldsData as unknown as Record<World, WorldInfo>;
