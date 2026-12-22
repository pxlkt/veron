//! What everyone in a lobby looks like for now: the grey Tworpian of
//! scripts/tworpian.ts. src/app/avatar.ts says where its parts stand.
import shape from "../../../assets/tworpian.json";

const { head, body, upper, fore } = shape.parts;
/** Head, body, then each side's upper arm and forearm. */
export const everyPart = [head, body, upper[0]!, fore[0]!, upper[1]!, fore[1]!];
export const skin = shape.palette.flatMap((v) => [v, v, v, 255]);
