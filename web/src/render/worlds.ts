//! What veron itself knows of its rooms, from generated/worlds.json.
import type { World } from "../contract.ts";
import worldsData from "../../generated/worlds.json";

type Three = readonly [number, number, number];
interface WorldInfo {
  readonly name: string;
  readonly hasDaylight: boolean;
  readonly plan: {
    readonly parts: readonly {
      readonly level: boolean;
      readonly screen: {
        readonly center: Three;
        readonly half: readonly [number, number];
        readonly angles: Three;
      };
    }[];
    readonly seats: readonly {
      readonly part: number;
      readonly row: string;
      readonly number: number;
      readonly eye: Three;
    }[];
    readonly home: number;
  };
}

export const WORLDS = worldsData as unknown as Record<World, WorldInfo>;
