//! Takes over what the Rust source decides, into web/generated. Each part
//! only does again what its sources changed.
import { sync as interfaces } from "./sync/ui.ts";
import { sync as rooms } from "./sync/rooms.ts";

await rooms();
await interfaces();
