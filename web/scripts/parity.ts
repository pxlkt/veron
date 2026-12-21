//! Compares the client with veron: `bun run parity [ui|rooms]`.
import { parity as interfaces } from "./parity/ui.ts";
import { parity as rooms } from "./parity/rooms.ts";

const only = process.argv[2];
let same = true;
if (only !== "rooms") same = (await interfaces()) && same;
if (only !== "ui") same = (await rooms()) && same;
process.exit(same ? 0 : 1);
