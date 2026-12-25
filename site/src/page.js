// The page works without this file. It adds the look switch, the clips, the
// scenery player, the moving garden, the growing bars and the copy buttons.

const root = document.documentElement;
const night = matchMedia("(prefers-color-scheme: dark)");
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const files = new URL(".", document.currentScript.src);

// Look ------------------------------------------------------------------------

const look = () => root.dataset.look ?? (night.matches ? "dark" : "light");
const button = document.querySelector(".look");

// Without a choice the pictures follow the system. A choice turns their dark
// sources on or off, whatever the system says.
function arrange() {
  const chosen = root.dataset.look;
  for (const source of document.querySelectorAll("source")) {
    const width = source.dataset.night;
    if (width === undefined) continue;
    const media = !chosen
      ? (width === "all" ? "" : width + " and ") + "(prefers-color-scheme: dark)"
      : chosen === "dark" ? width : "not all";
    if (source.media !== media) source.media = media;
  }
  for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
    meta.dataset.look ??= meta.media.includes("dark") ? "dark" : "light";
    meta.media = chosen ? (meta.dataset.look === chosen ? "all" : "not all") : "(prefers-color-scheme: " + meta.dataset.look + ")";
  }
  button.setAttribute("aria-checked", String(look() === "dark"));
}

arrange();
button.hidden = false;
button.addEventListener("click", async () => {
  const next = look() === "dark" ? "light" : "dark";
  const change = () => {
    root.dataset.look = next;
    arrange();
    dispatchEvent(new Event("look"));
  };
  try {
    localStorage.setItem("look", next);
  } catch {}
  if (!document.startViewTransition || calm.matches || document.hidden) return change();

  // Fetch the other garden first, then day turns into night in one go.
  const now = look();
  const visible = [...document.querySelectorAll("picture img")].filter((image) => {
    const box = image.getBoundingClientRect();
    return box.bottom > 0 && box.top < innerHeight && image.currentSrc;
  });
  const ready = visible.map((image) => {
    const other = new Image();
    other.src = image.currentSrc.replace("-" + now, "-" + next);
    return other.decode().catch(() => {});
  });
  await Promise.race([Promise.all(ready), new Promise((done) => setTimeout(done, 1500))]);
  if (document.hidden) return change();
  const transition = document.startViewTransition(async () => {
    change();
    await Promise.all(visible.map((image) => image.decode().catch(() => {})));
  });
  // A tab can go into the background while the new images decode.
  transition.ready.catch(() => {});
});
night.addEventListener("change", () => {
  arrange();
  dispatchEvent(new Event("look"));
});

// Desktop and garden ------------------------------------------------------------

const strip = document.querySelector(".top-strip");
const menu = document.querySelector(".bar");
new IntersectionObserver(([entry]) => menu.classList.toggle("at-start", entry.isIntersecting)).observe(strip);
const viewport = document.querySelector(".viewport");
new ResizeObserver(() => {
  if (viewport.scrollWidth > viewport.clientWidth) viewport.tabIndex = 0;
  else viewport.removeAttribute("tabindex");
}).observe(viewport);

const decorations = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    entry.target.classList.add("near");
    decorations.unobserve(entry.target);
  }
}, { rootMargin: "70% 0px" });
for (const item of document.querySelectorAll(".download, .truss, .flowers, .fruit")) decorations.observe(item);

// Scenery sounds ---------------------------------------------------------------
// Give each selection its own element. A late play error from the previous
// place cannot switch off the one the visitor just chose.
const player = document.querySelector(".listen");
const statusLine = player.querySelector('[role="status"]');
const hint = statusLine.textContent;
let current = null;

function labelPlace(place, playing) {
  const action = playing ? player.dataset.stop : player.dataset.play;
  place.setAttribute("aria-pressed", String(playing));
  place.setAttribute("aria-label", place.textContent.trim() + " · " + action);
}

function stop() {
  if (!current) return;
  const { place, audio } = current;
  current = null;
  audio.pause();
  audio.removeAttribute("src");
  audio.load();
  labelPlace(place, false);
  statusLine.textContent = hint;
}

for (const place of player.querySelectorAll("button")) {
  labelPlace(place, false);
  place.addEventListener("click", () => {
    const same = current?.place === place;
    stop();
    if (same) return;
    const audio = new Audio();
    current = { place, audio };
    audio.loop = true;
    labelPlace(place, true);
    const failed = () => {
      if (current?.audio !== audio) return;
      stop();
      statusLine.textContent = player.dataset.error;
    };
    audio.addEventListener("error", failed);
    audio.src = new URL("media/sounds/" + place.dataset.sound + ".m4a", files).href;
    audio.play().catch(failed);
  });
}
player.hidden = false;
addEventListener("pagehide", stop);

// Clips ------------------------------------------------------------------------
// Load each still only when its figure approaches. No video requests in
// reduced motion or data saving mode until the visitor presses play.
const control = document.querySelector("#control").content.firstElementChild;
const thrifty = () => calm.matches || navigator.connection?.saveData === true;
root.classList.toggle("calm", thrifty());
const figures = [...document.querySelectorAll(".clip")];
const stills = figures.map((figure) => figure.querySelector("img"));

for (const [index, figure] of figures.entries()) {
  const knob = control.cloneNode(true);
  let video = null;
  let visible = false;
  let wanted = null; // the visitor's own choice, null as long as there is none

  const address = () => new URL("media/clips/" + figure.dataset.clip + "-" + look() + "-" + root.lang + ".mp4", files).href;
  const wish = () => visible && (wanted ?? !thrifty());
  const show = (playing) => {
    figure.classList.toggle("playing", playing);
    knob.setAttribute("aria-label", (playing ? knob.dataset.pause : knob.dataset.play) + ". " + stills[index].alt);
  };
  // A clip can stop without being asked, for instance when the browser saves
  // power. An older refusal must not touch a clip that runs again.
  const stopped = () => {
    if (wish() && video.paused) show(false);
  };
  const load = () => {
    if (!video) {
      video = document.createElement("video");
      Object.assign(video, { muted: true, loop: true, playsInline: true, preload: "auto", disablePictureInPicture: true });
      video.setAttribute("aria-hidden", "true");
      video.tabIndex = -1;
      video.addEventListener("playing", () => figure.classList.add("moving"));
      video.addEventListener("pause", stopped);
      figure.insertBefore(video, knob);
    }
    if (video.src !== address()) {
      const at = video.currentTime;
      figure.classList.remove("moving");
      video.src = address();
      video.currentTime = at;
    }
  };
  const settle = () => {
    show(wish());
    if (!wish()) return video?.pause();
    load();
    video.play().catch(stopped);
  };

  knob.addEventListener("click", () => {
    wanted = !figure.classList.contains("playing");
    settle();
  });
  figure.append(knob);
  show(false);
  new IntersectionObserver(([entry]) => {
    if (!entry.isIntersecting) return;
    figure.classList.add("near");
    stills[index].loading = "eager";
    if (!thrifty()) load();
  }, { rootMargin: "60% 0px" }).observe(figure);
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    settle();
  }, { threshold: 0.35 }).observe(figure);
  addEventListener("look", () => {
    figure.classList.remove("moving");
    settle();
  });
  calm.addEventListener("change", () => {
    root.classList.toggle("calm", thrifty());
    settle();
  });
}

// Garden -----------------------------------------------------------------------

for (const scene of document.querySelectorAll(".scene, .desktop")) {
  const goal = { px: 0, py: 0, scroll: 0 };
  const now = { px: 0, py: 0, scroll: 0 };
  let frame = 0;
  const step = () => {
    let moving = false;
    for (const key in goal) {
      const rest = goal[key] - now[key];
      if (Math.abs(rest) > 0.002) moving = true;
      now[key] += Math.abs(rest) > 0.002 ? rest * 0.09 : rest;
      scene.style.setProperty("--" + key, now[key].toFixed(4));
    }
    frame = moving ? requestAnimationFrame(step) : 0;
  };
  const move = (change) => {
    if (calm.matches) return;
    Object.assign(goal, change);
    frame ||= requestAnimationFrame(step);
  };
  let visible = false;
  new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; }).observe(scene);
  addEventListener("pointermove", (event) => {
    if (event.pointerType !== "mouse" || !visible) return;
    move({ px: (event.clientX / innerWidth) * 2 - 1, py: (event.clientY / innerHeight) * 2 - 1 });
  }, { passive: true });
  addEventListener("scroll", () => {
    if (visible) move({ scroll: Math.max(0, -scene.getBoundingClientRect().top / innerHeight) });
  }, { passive: true });
}

// Plate --------------------------------------------------------------------------

for (const label of document.querySelectorAll(".labels li")) {
  const leader = label.closest(".figure").querySelector('.leaders [data-mark="' + label.dataset.mark + '"]');
  label.addEventListener("pointerenter", () => leader.classList.add("lit"));
  label.addEventListener("pointerleave", () => leader.classList.remove("lit"));
}

// Bars ----------------------------------------------------------------------------

const speed = document.querySelector(".speed");
const chart = document.querySelector(".chart");
new IntersectionObserver(([entry], observer) => {
  if (!entry.isIntersecting) return;
  speed.classList.add("seen");
  observer.disconnect();
}, { rootMargin: "0px 0px -25% 0px" }).observe(chart);
addEventListener("beforeprint", () => speed.classList.add("seen"));

// Menu ------------------------------------------------------------------------------

const places = [...document.querySelectorAll('.bar nav a[href^="#"]')].map((link) => [link, document.querySelector(link.hash)]);
const here = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    const [link] = places.find(([, place]) => place === entry.target);
    link.classList.toggle("here", entry.isIntersecting);
  }
}, { rootMargin: "-45% 0px -54% 0px" });
for (const [, place] of places) here.observe(place);

// Copy --------------------------------------------------------------------------------

for (const copy of document.querySelectorAll(".copy")) {
  if (!navigator.clipboard) continue;
  const word = copy.firstElementChild;
  const before = word.textContent;
  let timer = 0;
  copy.hidden = false;
  copy.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(document.getElementById(copy.dataset.copy).textContent);
    } catch {
      return;
    }
    word.textContent = copy.dataset.done;
    clearTimeout(timer);
    timer = setTimeout(() => (word.textContent = before), 2000);
  });
}
