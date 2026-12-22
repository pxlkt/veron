//! What veron itself knows of its rooms, from generated/worlds.json.
import type { World } from "../contract.ts";
import worldsData from "../../generated/worlds.json";

export interface WorldInfo {
  readonly name: string;
  readonly inPenthouse: boolean;
  readonly hasDaylight: boolean;
  readonly level: boolean;
  readonly screen: {
    readonly center: readonly [number, number, number];
    readonly half: readonly [number, number];
    readonly angles: readonly [number, number, number];
  };
}

export const WORLDS = worldsData as unknown as Record<World, WorldInfo>;
