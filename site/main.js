const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

// The sky: Veron's own Sclimmer scene. It keeps the sunset palette as it
// drifts, which is what the glass in img/windows.png has baked in.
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

// Lobby codes, as in ../web/src/app/wire.ts and main.ts: the code is the name
// of the host's tunnel, and its page takes it from there.
const DOMAIN = ".trycloudflare.com";
function codeIn(text) {
  const [host] = text.trim().toLowerCase().replace(/^.*:\/\//, "").split(/[/?#]/);
  const code = host.endsWith(DOMAIN) ? host.slice(0, -DOMAIN.length) : host;
  return /^[a-z0-9-]{1,63}$/.test(code) ? code : null;
}
const dialog = document.querySelector("dialog");
const words = [...dialog.querySelectorAll("input")];
const to = (i) => words[Math.min(Math.max(i, 0), words.length - 1)].focus();

document.getElementById("join").addEventListener("click", () => dialog.showModal());
// The form fills the dialog but for its padding: only a press outside closes it.
dialog.addEventListener("pointerdown", (e) => {
  const r = dialog.getBoundingClientRect();
  const inside = e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
  if (!inside) dialog.close();
});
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
