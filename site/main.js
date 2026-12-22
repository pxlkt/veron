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

// Everything below the first screen waits to be scrolled to.
if (!still) {
  const seen = new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) {
      if (!isIntersecting) continue;
      target.classList.replace("wait", "seen");
      seen.unobserve(target);
    }
  }, { rootMargin: "0px 0px -12% 0px" });
  for (const part of document.querySelectorAll(".words, .shots")) {
    part.classList.add("wait");
    seen.observe(part);
  }
}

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
for (const button of list.querySelectorAll("button")) {
  const draw = (path) => {
    button.innerHTML = `<svg viewBox="0 -960 960 960" aria-hidden="true"><path d="${path}"/></svg>`;
  };
  draw(COPY);
  let back;
  button.addEventListener("click", async () => {
    await navigator.clipboard.writeText(button.previousElementSibling.href);
    draw(DONE);
    clearTimeout(back);
    back = setTimeout(draw, 1600, COPY);
  });
}
// Until there is a release the links lead nowhere. If GitHub does not say, they
// may well be there.
let known;
const isOut = () =>
  (known ??= fetch("https://api.github.com/repos/pxlkt/veron/releases/latest").then((r) => r.status !== 404, () => true));
document.getElementById("get").addEventListener("click", async (e) => {
  if (e.ctrlKey || e.metaKey || e.shiftKey) return;
  e.preventDefault();
  const out = await Promise.race([isOut(), new Promise((r) => setTimeout(r, 1500, true))]);
  list.hidden = !out;
  files.querySelector(".soon").hidden = out;
  files.showModal();
});
// Asked before it is pressed, so that the menu comes at once.
document.getElementById("get").addEventListener("pointerenter", isOut, { once: true });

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

document.getElementById("join").addEventListener("click", () => dialog.showModal());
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
