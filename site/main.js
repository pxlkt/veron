const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

// The sky: Veron's own Sclimmer scene. It keeps the sunset palette as it
// drifts, which is what the glass in img/windows.webp has baked in.
try {
  const sky = new Sclimmer(document.getElementById("sky"), {
    seed: "pxlkt",
    settings: { exposure: 0.85 },
    motion: !still && { palettes: [["#ff8a3d", "#ff2e6e", "#7b2cff"]] },
  });
  if (still) addEventListener("resize", () => sky.render());
} catch {
  document.getElementById("sky").remove();
}

// The scenes. Each is pinned while the page goes on, and the next dissolves in
// over it, or, where that is all sky, as the one before goes.
document.documentElement.classList.add("js");
const scenes = [...document.querySelectorAll(".scene")].map((el) => ({ el, in: 0, out: 0, near: false, here: false, there: false, told: [] }));
const smooth = (v) => ((v = Math.min(Math.max(v, 0), 1)), v * v * (3 - 2 * v));
const stage = document.querySelector(".stage");
function place() {
  // As the scenes are, whether or not a phone shows its address bar.
  const high = stage.offsetHeight;
  const tops = scenes.map((s) => s.el.getBoundingClientRect().top);
  // As --turn in style.css.
  const turn = high * 0.8;
  for (const [i, s] of scenes.entries()) {
    const film = s.el.classList.contains("film");
    const next = scenes[i + 1];
    const into = i ? -tops[i] / turn : 1;
    const away = next ? -tops[i + 1] / turn : 0;
    const under = next?.el.classList.contains("film");
    const between = i && !film && scenes[i - 1].el.classList.contains("film") === false;
    // Words of two scenes are hardly there at once.
    s.in = film ? smooth(into) : smooth(between ? into * 1.5 - 0.5 : into * 2 - 1);
    s.out = under ? (film ? 0 : smooth(away * 2)) : smooth(film ? away : away * 1.5);
    // Under a film that covers it, it is gone.
    const gone = away >= 1;
    s.along = Math.min(Math.max((-tops[i] - (i ? turn : 0)) / (s.el.offsetHeight - high - (i ? turn : 0) || 1), 0), 1);
    s.el.style.setProperty("--in", s.in);
    s.el.style.setProperty("--out", gone ? 1 : s.out);
    s.el.style.setProperty("--go", s.along);
    s.el.style.setProperty("--said", smooth(into * 2 - 1) * (1 - smooth(away * 2)));
    const here = into > 0 && !gone;
    const near = into > -1.5 && away < 2;
    s.el.classList.toggle("here", into > 0.5 && away <= 0.5);
    const there = here && into > 0.75;
    if (here !== s.here || near !== s.near || there !== s.there) {
      [s.here, s.near, s.there] = [here, near, there];
      for (const f of s.told) f(s);
    }
  }
}
let placing = false;
const again = () => {
  if (placing) return;
  placing = true;
  requestAnimationFrame(() => {
    placing = false;
    place();
  });
};
addEventListener("scroll", again, { passive: true });
addEventListener("resize", again);
const sceneOf = (el) => scenes.find((s) => s.el.contains(el));
// What the keyboard gets to is in sight.
document.querySelector("main").addEventListener("focusin", (e) => {
  const i = scenes.indexOf(sceneOf(e.target));
  if (scenes[i].el.classList.contains("here")) return;
  scrollTo({ top: scrollY + scenes[i].el.getBoundingClientRect().top + (i ? stage.offsetHeight * 0.85 : 0), behavior: "instant" });
});

const draw = (button, path) => {
  button.innerHTML = `<svg viewBox="0 -960 960 960" aria-hidden="true"><path d="${path}"/></svg>`;
};
// The films. Each is fetched whole once it is nearly in sight, as the server does
// not send parts of a file, without which Safari plays none.
const PLAY = "M320-200v-560l440 280-440 280Z";
const PAUSE = "M560-200v-560h160v560H560Zm-320 0v-560h160v560H240Z";
const AV1 = {
  type: "file",
  video: { contentType: 'video/mp4; codecs="av01.0.09M.10"', width: 1920, height: 1080, bitrate: 4e6, framerate: 60 },
};
const large = matchMedia("(min-width: 761px)").matches
  ? Promise.resolve(navigator.mediaCapabilities?.decodingInfo(AV1)).then((can) => !!can?.smooth, () => false)
  : Promise.resolve(false);
/** Seconds over which one film dissolves into the next, as in style.css. */
const DISSOLVE = 1.4;
for (const film of document.querySelectorAll(".film")) {
  const shots = [...film.querySelectorAll(".reel > div")];
  const videos = shots.map((s) => s.querySelector("video"));
  const tabs = [...film.querySelectorAll(".tabs button")];
  const pause = film.querySelector(".pause");
  const scene = sceneOf(film);
  const alone = videos.length === 1;
  const waits = "waits" in videos[0].dataset;
  let [now, was, paused] = [0, -1, still || !!navigator.connection?.saveData];
  const got = [];
  const get = (i) =>
    (got[i] ??= (async () => {
      const name = `video/${videos[i].dataset.film}${(await large) ? ".av1" : ""}.mp4`;
      const file = await fetch(name);
      if (!file.ok) throw new Error(`${name}: ${file.status}`);
      videos[i].src = URL.createObjectURL(await file.blob());
    })().catch((e) => {
      got[i] = undefined;
      throw e;
    }));
  const update = async () => {
    draw(pause, paused ? PLAY : PAUSE);
    pause.ariaLabel = paused ? "Play the video" : "Pause the video";
    // What happens at once in this one is not to be missed.
    if (waits && !scene.here) videos[0].currentTime = 0;
    const runs = (waits ? scene.there || videos[0].currentTime > 0 : true) && scene.here && !paused;
    for (const [i, video] of videos.entries()) if (!runs || (i !== now && i !== was)) video.pause();
    if (paused || !scene.near) return;
    const i = now;
    try {
      await get(i);
      if (i !== now || !scene.here || paused || (waits && !scene.there)) return;
      await videos[i].play();
      // The next one is there by the time this one is over.
      get((i + 1) % videos.length).catch(console.warn);
    } catch (e) {
      // Being paused before it began is no trouble. Else its picture stays, and the
      // button says that it does not play: an iPhone that saves power has it asked for.
      if (e.name === "AbortError" || i !== now || paused) return;
      console.warn(e);
      paused = true;
      update();
    }
  };
  let gone;
  const show = (i) => {
    if (i === now) return;
    [was, now] = [now, i];
    if (videos[i].src) videos[i].currentTime = 0;
    for (const [k, shot] of shots.entries()) {
      shot.classList.toggle("was", k === was);
      shot.classList.toggle("on", k === i);
    }
    for (const [k, tab] of tabs.entries()) {
      tab.ariaPressed = String(k === i);
      tab.style.setProperty("--done", 0);
    }
    clearTimeout(gone);
    gone = setTimeout(() => {
      shots[was]?.classList.remove("was");
      was = -1;
      update();
    }, DISSOLVE * 1000);
    update();
  };
  for (const [i, tab] of tabs.entries()) tab.addEventListener("click", () => show(i));
  // Those on their own have the dissolve into their beginning in them.
  if (alone) videos[0].loop = true;
  pause.hidden = false;
  pause.addEventListener("click", () => {
    paused = !paused;
    update();
  });
  const follow = () => {
    if (!scene.here || alone) return;
    const { currentTime, duration } = videos[now];
    if (duration) {
      tabs[now].style.setProperty("--done", Math.min(currentTime / (duration - DISSOLVE), 1));
      if (!paused && currentTime > duration - DISSOLVE) show((now + 1) % videos.length);
    }
    requestAnimationFrame(follow);
  };
  let went = false;
  scene.told.push(() => {
    update();
    if (scene.here && !went) follow();
    went = scene.here;
  });
}

// The pills turn with the pointer.
const glance = document.querySelector(".glance");
if (!still) {
  let [x, y, px, py, turns] = [0, 0, 0, 0, false];
  const ease = () => {
    [px, py] = [px + (x - px) * 0.08, py + (y - py) * 0.08];
    glance.style.setProperty("--px", px);
    glance.style.setProperty("--py", py);
    turns = sceneOf(glance).here && Math.abs(x - px) + Math.abs(y - py) > 0.001;
    if (turns) requestAnimationFrame(ease);
  };
  addEventListener("pointermove", (e) => {
    [x, y] = [(e.clientX / innerWidth) * 2 - 1, (e.clientY / innerHeight) * 2 - 1];
    if (!turns) ease();
  }, { passive: true });
}

// The sentence is written as it is said, and its voice goes by below.
{
  const scene = sceneOf(document.querySelector(".speech"));
  const title = scene.el.querySelector("h2");
  const canvas = scene.el.querySelector("canvas");
  const c = canvas.getContext("2d");
  const parts = title.textContent.split(" ");
  title.ariaLabel = title.textContent;
  title.innerHTML = parts.map((p) => `<span aria-hidden="true">${p}</span>`).join(" ");
  const spans = [...title.children];
  /** When each word is said, in seconds, and when it all begins again. */
  const at = parts.map((p, i) => 0.7 + i * 0.5);
  const LASTS = 7;
  const loud = (t) => at.reduce((sum, a) => sum + Math.exp(-(((t - a - 0.12) / 0.13) ** 2)), 0);
  let began = 0;
  const frame = (ms) => {
    if (!scene.here && !still) return;
    // It is not begun before it can be read.
    if (!still && scene.in < 0.5) began = ms;
    const t = still ? 60 : ((ms - began) / 1000) % LASTS;
    for (const [i, span] of spans.entries()) {
      span.classList.toggle("unsaid", t < at[i] || t > LASTS - 0.4);
      span.classList.toggle("fresh", t < at[i] + 0.7);
    }
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    const ratio = Math.min(devicePixelRatio, 2);
    if (canvas.width !== Math.round(w * ratio)) canvas.width = Math.round(w * ratio);
    if (canvas.height !== Math.round(h * ratio)) canvas.height = Math.round(h * ratio);
    c.setTransform(ratio, 0, 0, ratio, 0, 0);
    c.clearRect(0, 0, w, h);
    c.fillStyle = "#3ee8d6";
    const step = Math.max(w / 90, 9);
    for (let i = 0; i * step < w; i++) {
      // It is said in the middle, and goes out to both sides.
      const off = Math.abs(((i + 0.5) * step) / w - 0.5) * 2;
      const voice = Math.min(loud(still ? 0.8 + off * 2 : t - off * 0.5), 1) * (1 - off * 0.55);
      const wave = 0.55 + 0.45 * Math.sin(i * 1.9 + t * 9) * Math.sin(i * 0.7 - t * 6);
      const high = step * 0.5 + voice * wave * h * 0.85;
      c.globalAlpha = 0.25 + 0.75 * voice;
      c.beginPath();
      c.roundRect(i * step + step * 0.25, h - high - step, step * 0.5, high, step * 0.25);
      c.fill();
    }
    if (!still) requestAnimationFrame(frame);
  };
  if (still) {
    requestAnimationFrame(frame);
    addEventListener("resize", () => frame(0));
  }
  let went = false;
  scene.told.push(() => {
    if (scene.here && !went) requestAnimationFrame((ms) => frame((began = ms)));
    went = scene.here;
  });
}
place();

// The content fills a dialog but for its padding: only a press outside closes it.
for (const dialog of document.querySelectorAll("dialog")) {
  dialog.addEventListener("pointerdown", (e) => {
    const r = dialog.getBoundingClientRect();
    const inside = e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    if (!inside) dialog.close();
  });
}

// The download button is a link to the releases, and with this a menu of them.
const files = document.getElementById("files");
const list = files.querySelector("ul");
const COPY = "M360-240q-33 0-56.5-23.5T280-320v-480q0-33 23.5-56.5T360-880h360q33 0 56.5 23.5T800-800v480q0 33-23.5 56.5T720-240H360ZM200-80q-33 0-56.5-23.5T120-160v-560h80v560h440v80H200Z";
const DONE = "M382-240 154-468l57-57 171 171 367-367 57 57-424 424Z";
for (const button of document.querySelectorAll("#files li button, [data-copy]")) {
  draw(button, COPY);
  let back;
  button.addEventListener("click", async () => {
    await navigator.clipboard.writeText(button.previousElementSibling.href ?? button.previousElementSibling.textContent);
    draw(button, DONE);
    clearTimeout(back);
    back = setTimeout(draw, 1600, button, COPY);
  });
}
// Until there is a release the links lead nowhere. If GitHub does not say, they
// may well be there.
let known;
const isOut = () =>
  (known ??= fetch("https://api.github.com/repos/pxlkt/veron/releases/latest").then((r) => r.status !== 404, () => true));
for (const get of document.querySelectorAll("[data-get]")) {
  get.addEventListener("click", async (e) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    const out = await Promise.race([isOut(), new Promise((r) => setTimeout(r, 1500, true))]);
    list.hidden = !out;
    files.querySelector(".soon").hidden = out;
    files.showModal();
  });
  // Asked before it is pressed, so that the menu comes at once.
  get.addEventListener("pointerenter", isOut, { once: true });
}

// Lobby codes, as in ../web/src/app/wire.ts and main.ts: the code is the name
// of the host's tunnel, and its page takes it from there.
const DOMAIN = ".trycloudflare.com";
function codeIn(text) {
  const [host] = text.trim().toLowerCase().replace(/^.*:\/\//, "").split(/[/?#]/);
  const code = host.endsWith(DOMAIN) ? host.slice(0, -DOMAIN.length) : host;
  return /^[a-z0-9-]{1,63}$/.test(code) ? code : null;
}
const dialog = document.getElementById("code");
const words = [...dialog.querySelectorAll("input")];
const to = (i) => words[Math.min(Math.max(i, 0), words.length - 1)].focus();

for (const join of document.querySelectorAll("[data-join]")) join.addEventListener("click", () => dialog.showModal());
for (const [i, box] of words.entries()) {
  box.addEventListener("keydown", (e) => {
    if (e.key === "Backspace" && !box.value) to(i - 1);
    else if (e.key === " " || e.key === "-") {
      if (box.value) to(i + 1);
    } else return;
    e.preventDefault();
  });
  box.addEventListener("input", () => {
    // Touch keyboards say what was typed only here.
    const [typed, ...more] = box.value.toLowerCase().split(/[ -]/);
    box.value = typed;
    if (more.length && typed) to(i + 1);
  });
  box.addEventListener("paste", (e) => {
    const parts = codeIn(e.clipboardData.getData("text"))?.split("-");
    if (!parts || parts.length < 2) return;
    e.preventDefault();
    for (const [i, word] of words.entries())
      word.value = i < words.length - 1 ? (parts[i] ?? "") : parts.slice(i).join("-");
    to(parts.length);
  });
}
dialog.querySelector("form").addEventListener("submit", (e) => {
  e.preventDefault();
  const code = codeIn(words.map((w) => w.value.trim()).filter(Boolean).join("-"));
  if (code) location.assign(`https://${code}${DOMAIN}/`);
});
