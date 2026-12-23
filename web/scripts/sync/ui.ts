//! Has Rust draw every state of theater's interface into web/generated/ui.
//! src/ui/shell/web.rs has the states.
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const WEB = resolve(import.meta.dir, "../..");
const ROOT = resolve(WEB, "..");
export const OUT = join(WEB, "generated/ui");
const STAMP = join(OUT, "stamp");
/** What the states and their drawings come from. */
const SOURCES = [
  "src/ui/**/*.rs",
  "src/{chrome,environment,geom,glyph,icons,input,layout,registry}.rs",
  "src/environment/world.rs",
  "src/environment/world/{cabin,cinema,lake,penthouse,splash,walk,waves}.rs",
  "src/environment/world/penthouse/*.rs",
  "assets/**/*",
  "thumbnails/*",
  "web/scripts/sync/ui.ts",
];
function stamp(): string {
  const hash = new Bun.CryptoHasher("sha256");
  for (const source of SOURCES) {
    for (const file of [...new Bun.Glob(source).scanSync(ROOT)].sort())
      hash.update(file).update(readFileSync(join(ROOT, file)));
  }
  return hash.digest("hex");
}
export async function sync(): Promise<void> {
  const now = stamp();
  if (existsSync(STAMP) && readFileSync(STAMP, "utf8") === now) return;
  // Kept apart until all of it is there.
  const fresh = `${OUT}.new`;
  rmSync(fresh, { recursive: true, force: true });
  mkdirSync(fresh, { recursive: true });
  const test = "ui::shell::web::export_web";
  const run = Bun.spawn(["cargo", "test", "--bin", "veron", test, "--", "--exact", "--ignored"], {
    cwd: ROOT,
    env: { ...process.env, VERON_WEB_UI: fresh },
    stdout: "pipe",
    stderr: "inherit",
  });
  const said = await new Response(run.stdout).text();
  if ((await run.exited) !== 0 || !existsSync(join(fresh, "index.json")))
    throw new Error(`${test} did not draw the interface:\n${said}`);
  writeFileSync(join(fresh, "stamp"), now);
  rmSync(OUT, { recursive: true, force: true });
  renameSync(fresh, OUT);
}
