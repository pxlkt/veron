//! Joins a lobby with a browser of its own and looks round in it:
//! `bun scripts/guest.ts <address> <password> [directory for pictures]`.
//! src/smoke.rs runs it against a host. It leaves with an error if anything of
//! it does not work.
import { join } from "node:path";
import { browse } from "./parity/ui/browser.ts";

const [address, password, out] = process.argv.slice(2);
/** The folder of an avatar to wear. Without, they are as anyone new is. */
const avatar = process.env.VERON_AVATAR;
/** What they say into their microphone. Without, it beeps. */
const speech = process.env.VERON_SPEECH_SAMPLE;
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
  // Nobody at this computer hears it, or is heard by it.
  "--mute-audio",
  "--use-fake-ui-for-media-stream",
  "--use-fake-device-for-media-stream",
  ...(speech ? [`--use-file-for-fake-audio-capture=${speech}`] : []),
]);
/** Where the page has the button for the microphone, with their menu open. */
const MIC = [0.466, 0.641] as const;
/** And the one for the camera. */
const CAMERA = [0.373, 0.237] as const;
const until = async (what: string, script: string) => {
  for (let i = 0; i < 300; i++) {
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
  window.seen = { pictures: new Set(), sounds: 0, peak: 0, voices: 0, loudest: 0 };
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
  // Both are looked at as often, and count while they are not silent.
  const listen = (node, count, peak) => {
    const ear = new AnalyserNode(node.context, { fftSize: 4096 });
    node.connect(ear);
    const heard = new Float32Array(ear.fftSize);
    setInterval(() => {
      ear.getFloatTimeDomainData(heard);
      const most = Math.max(...heard.map(Math.abs));
      seen[count] += most > 0.001;
      seen[peak] = Math.max(seen[peak], most);
    }, 50);
  };
  window.AudioWorkletNode = class extends AudioWorkletNode {
    constructor(context, name, options) {
      super(context, name, options);
      if (name === "player") listen(this, "sounds", "peak");
      if (name === "speaker") listen(this, "voices", "loudest");
    }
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
  type Seen = Record<"pictures" | "peak" | "sounds" | "voices" | "loudest", number>;
  const before = await browser.run<Seen>(film);
  await Bun.sleep(3000);
  const seen = await browser.run<Seen>(film);
  const rate = Math.round((seen.pictures - before.pictures) / 3);
  console.log(`${rate} pictures a second, sound ${seen.sounds} times, peak ${seen.peak}`);
  if (rate < 20) throw new Error("the film does not play");
  if (!seen.peak) throw new Error("the film is silent");
  console.log(`a voice ${seen.voices} times, peak ${seen.loudest}`);
  if (seen.voices < 20 || seen.loudest < 0.02) throw new Error("the host is not heard");
  if (avatar) {
    await browser.choose("#folder", avatar);
    await Bun.sleep(3500);
    await shot("web-dressing");
    // It has opened the menu by itself.
    await browser.run(`document.querySelector("#menu").click()`);
    await Bun.sleep(800);
  }
  await browser.run(`document.querySelector("#menu").click()`);
  await Bun.sleep(1500);
  await shot("web-menu");
  // Off, and on again.
  await press(...MIC);
  await Bun.sleep(1000);
  await shot("web-muted");
  await press(...MIC);
  // A seat of the second row, on the plan.
  await press(0.305, 0.364);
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
  await Bun.sleep(300);
  await shot("web-walked");
  // Out until the end, for the host to see.
  await key("KeyX", 100);
  await Bun.sleep(1200);
  await press(...CAMERA);
  await Bun.sleep(1500);
  await shot("web-camera");
  await until("over", `!document.querySelector("#join").hidden`);
  await shot("web-over");
} finally {
  await browser.close();
}
