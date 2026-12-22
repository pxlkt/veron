//! Joins a lobby with a browser of its own and looks round in it:
//! `bun scripts/guest.ts <address> <password> [directory for pictures]`.
//! src/smoke.rs runs it against a host. It leaves with an error if anything of
//! it does not work.
import { join } from "node:path";
import { browse } from "./parity/ui/browser.ts";

const [address, password, out] = process.argv.slice(2);
if (!address) throw new Error("which lobby?");
// The host says where it is only once it can be found.
for (let i = 0; ; i++) {
  const about = await fetch(new URL("/lobby/about", address)).catch(() => null);
  if (about?.ok) break;
  if (i === 5) throw new Error(`${address} does not answer`);
  await Bun.sleep(1000);
}
const browser = await browse(address, [
  "--window-size=1600,900",
  "--use-gl=angle",
  "--use-angle=vulkan",
  "--enable-features=Vulkan",
  "--ignore-gpu-blocklist",
  "--autoplay-policy=no-user-gesture-required",
]);
const until = async (what: string, script: string) => {
  for (let i = 0; i < 150; i++) {
    if (await browser.run<boolean>(script)) return;
    await Bun.sleep(100);
  }
  throw new Error(`never ${what}: ${await browser.run("document.body.innerText")}`);
};
const shot = async (name: string) => {
  if (out) await Bun.write(join(out, `${name}.png`), await browser.shot());
};
const enter = (key: string) =>
  browser.run(`{
    document.querySelector("#name").value = "Fox";
    document.querySelector("#password").value = ${JSON.stringify(key)};
    document.querySelector("#join button").click();
  }`);
const key = async (code: string, ms: number) => {
  await browser.run(`dispatchEvent(new KeyboardEvent("keydown", { code: "${code}" }))`);
  await Bun.sleep(ms);
  await browser.run(`dispatchEvent(new KeyboardEvent("keyup", { code: "${code}" }))`);
};
/** Press what is at this part of the page. */
const press = async (x: number, y: number) => {
  for (const [type, wait] of [["pointermove", 200], ["pointerdown", 100], ["pointerup", 100]]) {
    await browser.run(`document.querySelector("canvas").dispatchEvent(
      new PointerEvent("${type}", {
        bubbles: true, clientX: innerWidth * ${x}, clientY: innerHeight * ${y},
      }))`);
    await Bun.sleep(wait as number);
  }
};
// How much of the film was shown and heard, by what the page does with it.
await browser.run(`{
  window.seen = { pictures: new Set(), peak: 0, sounds: 0 };
  const upload = WebGL2RenderingContext.prototype.texImage2D;
  const part = WebGL2RenderingContext.prototype.texSubImage2D;
  const look = (all) => {
    const frame = all[all.length - 1];
    if (frame instanceof VideoFrame) seen.pictures.add(frame.timestamp);
  };
  WebGL2RenderingContext.prototype.texImage2D = function (...all) {
    look(all);
    return upload.apply(this, all);
  };
  WebGL2RenderingContext.prototype.texSubImage2D = function (...all) {
    look(all);
    return part.apply(this, all);
  };
  const start = AudioBufferSourceNode.prototype.start;
  AudioBufferSourceNode.prototype.start = function (...all) {
    seen.sounds++;
    for (const v of this.buffer.getChannelData(0)) seen.peak = Math.max(seen.peak, Math.abs(v));
    return start.apply(this, all);
  };
}`);
try {
  await until("asked", `!document.querySelector("#join").hidden`);
  await Bun.sleep(1500);
  await shot("web-join");
  if (password) {
    await enter("not it");
    await until("refused", `document.querySelector("output").value !== ""`);
  }
  await enter(password ?? "");
  await until("in", `document.querySelector("#join").hidden`);
  await Bun.sleep(6000);
  await shot("web-film");
  const film = `({ ...seen, pictures: seen.pictures.size })`;
  type Seen = { pictures: number; peak: number; sounds: number };
  const before = await browser.run<Seen>(film);
  await Bun.sleep(3000);
  const seen = await browser.run<Seen>(film);
  const rate = Math.round((seen.pictures - before.pictures) / 3);
  console.log(`${rate} pictures and ${Math.round((seen.sounds - before.sounds) / 3)} sounds a second, peak ${seen.peak}`);
  if (rate < 20) throw new Error("the film does not play");
  if (!seen.peak) throw new Error("the film is silent");
  await browser.run(`document.querySelector("#menu").click()`);
  await Bun.sleep(1500);
  await shot("web-menu");
  // A seat of the second row, on the plan.
  await press(0.428, 0.489);
  await Bun.sleep(2000);
  await shot("web-seat");
  await key("KeyX", 100);
  await key("ArrowRight", 900);
  await Bun.sleep(500);
  await shot("web-beside");
  await key("ArrowLeft", 1800);
  await shot("web-other-side");
  await key("ArrowRight", 900);
  await key("KeyS", 1500);
  await key("KeyE", 400);
  await Bun.sleep(300);
  await shot("web-walked");
  await until("over", `!document.querySelector("#join").hidden`);
  await shot("web-over");
} finally {
  await browser.close();
}
