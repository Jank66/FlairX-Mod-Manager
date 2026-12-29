"use strict";

const $ = id => document.getElementById(id);
const wide = matchMedia("(min-width: 900px)");
const calm = matchMedia("(prefers-reduced-motion: reduce)");

let texts = {}, state = null, jobs = [], mark = "";

/** What this browser likes. It may keep nothing, as in a private window. */
const likes = { rows: false, size: 190, sort: "usual" };
try { Object.assign(likes, JSON.parse(localStorage.getItem("likes"))); } catch { /* the usual */ }
function like(what) {
  Object.assign(likes, what);
  try { localStorage.setItem("likes", JSON.stringify(likes)); } catch { /* until the page is closed */ }
}

/** An element: its tag, what it has, and what is in it. Texts stay texts. */
function el(tag, has = {}, ...inside) {
  const e = document.createElement(tag);
  for (const [name, value] of Object.entries(has)) {
    if (name.startsWith("on")) e.addEventListener(name.slice(2), value);
    else if (name in e) e[name] = value;
    else if (name.startsWith("aria-") && value !== null) e.setAttribute(name, value);
    else if (value !== undefined && value !== null && value !== false) e.setAttribute(name, value);
  }
  e.append(...inside.flat().filter(x => x !== null && x !== undefined && x !== false && x !== ""));
  return e;
}

const SVG = "http://www.w3.org/2000/svg";
function icon(name) {
  const svg = document.createElementNS(SVG, "svg"), use = document.createElementNS(SVG, "use");
  use.setAttribute("href", `#i-${name}`);
  svg.setAttribute("aria-hidden", "true");
  svg.append(use);
  return svg;
}
const key = (name, label, onclick, has = {}) => el("button", { className: "icon", title: label, "aria-label": label, onclick, ...has }, icon(name));
const format = (text, value) => text.replace("{0}", value);

// ---- Talking to FlairX ----

class Refused extends Error {
  constructor(status, body) {
    super(body.error || "");
    this.status = status;
    this.body = body;
  }
}

async function ask(path, body, signal) {
  const post = body && { method: "POST", body: JSON.stringify(body), headers: { "Content-Type": "application/json", "X-FlairX": "1" } };
  const r = await fetch(path, { ...post, signal, cache: "no-store" });
  const answer = await r.json().catch(() => ({}));
  if (r.ok) return answer;
  if (r.status === 401) showPairing();
  throw new Refused(r.status, answer);
}

let toastTimer;
function toast(text) {
  if (!text) return;
  $("toast").textContent = text;
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").hidden = true), 4200);
}
const complain = e => toast(e.message || texts.offline);

/** Does something and says how it went. `null` when it did not work. */
async function act(path, body, done) {
  try {
    const answer = await ask(path, body);
    toast(answer.failed?.length ? `${texts.failed} ${answer.failed.join(", ")}` : done);
    return answer;
  } catch (e) {
    complain(e);
    return null;
  }
}

// ---- Where one is. The back key of the phone goes back, and closes what lies on top. ----

let place = { kind: "all" }, layer = null;

function read() {
  const [kind, name] = location.hash.replace(/^#\/?/, "").split("/");
  let known = "";
  try { known = decodeURIComponent(name || ""); } catch { /* not ours */ }
  place = PLACES[kind] ? { kind, name: known } : { kind: "all" };
  // A list of GameBanana may be one that was searched for.
  $("search").value = isGb() && /^s(?!kins$)/.test(known) ? known.slice(1) : "";
}
const address = p => `#/${p.kind}${p.name ? `/${encodeURIComponent(p.name)}` : ""}`;

function go(to) {
  // What lies on top has an entry of its own, which becomes this one.
  if (layer) {
    const close = layer;
    layer = null;
    close();
    history.replaceState(null, "", address(to));
  } else if (address(to) !== address(place)) history.pushState(null, "", address(to));
  read();
  arrive();
  scrollTo(0, 0);
}

/** Another place comes in from the side it is on in the menu. */
let order = 0;
function arrive() {
  const now = NAV.indexOf(place.kind), at = now < 0 ? NAV.length : now, from = at < order ? -22 : 22;
  order = at;
  draw(true);
  if (!calm.matches) $("content").animate([{ opacity: 0, transform: `translateX(${from}px)` }, { opacity: 1, transform: "none" }], { duration: 260, easing: "cubic-bezier(.2, .9, .3, 1)" });
}

/** Something lies over the page until `close`. */
function cover(close) {
  if (layer) layer();
  else history.pushState({ over: true }, "", location.href);
  layer = close;
}
const uncover = () => layer && history.back();

addEventListener("popstate", () => {
  if (!state) return;
  if (layer) {
    const close = layer;
    layer = null;
    return close();
  }
  read();
  if (state) arrive();
});

// ---- The side ----

function openSide() {
  cover(() => {
    document.documentElement.classList.remove("drawer");
    $("menu").setAttribute("aria-expanded", "false");
    $("page").inert = $("bottom").inert = false;
    $("menu").focus({ preventScroll: true });
  });
  document.documentElement.classList.add("drawer");
  $("menu").setAttribute("aria-expanded", "true");
  $("page").inert = $("bottom").inert = true;
  $("side-close").focus({ preventScroll: true });
}

/** It follows the finger out, and a stroke to the right brings it in. */
function strokes() {
  let from = null, moved = 0;
  addEventListener("touchstart", e => {
    const t = e.touches[0], open = document.documentElement.classList.contains("drawer");
    const free = !wide.matches && state && !$("sheet").open && e.touches.length === 1 && !e.target.closest?.("input, .fan");
    from = free ? { x: t.clientX, y: t.clientY, open } : null;
    moved = 0;
  }, { passive: true });
  addEventListener("touchmove", e => {
    if (!from) return;
    const dx = e.touches[0].clientX - from.x, dy = e.touches[0].clientY - from.y;
    if (!moved && Math.abs(dy) > 12 && Math.abs(dy) > Math.abs(dx)) return void (from = null);
    if (Math.abs(dx) > 14) moved = dx;
    if (from.open && moved < 0) {
      $("side").classList.add("drag");
      $("side").style.transform = `translateX(${dx}px)`;
    }
  }, { passive: true });
  const end = () => {
    if (!from) return;
    $("side").classList.remove("drag");
    $("side").style.transform = "";
    if (from.open && moved < -70) uncover();
    else if (!from.open && moved > 80) openSide();
    from = null;
  };
  addEventListener("touchend", end);
  addEventListener("touchcancel", end);
}

const link = (to, inside, has = {}) => el("a", {
  className: "go", href: address(to), "aria-current": to.kind === place.kind && (to.name || "") === (place.name || "") ? "page" : null,
  onclick: e => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    e.preventDefault();
    go(to);
  }, ...has,
}, inside);

const NAV = ["all", "active", "favorites", "outdated", "broken", "presets", "queue", "gb", "settings"];

function drawSide() {
  const open = jobs.filter(isOpen).length;
  document.documentElement.classList.toggle("asks", !!(cropAsked || wanted));
  const count = kind => ({ presets: state.presets.length || "", queue: open || "", gb: "", settings: "" })[kind]
    ?? state.mods.filter(PLACES[kind].fits).length;
  // Nobody looks for what is broken where nothing is.
  const shown = NAV.filter(k => !(k === "outdated" || k === "broken") || count(k) || place.kind === k);
  const at = $("side-scroll").scrollTop;
  $("places").replaceChildren(...shown.map(k => link({ kind: k }, [icon(PLACES[k].icon), el("span", {}, k === "gb" ? "GameBanana" : texts[k]), el("small", {}, String(count(k)))], k === "gb" && isGb() ? { "aria-current": "page" } : {})));

  const tags = new Map();
  for (const m of state.mods) for (const t of m.tags) tags.set(t, (tags.get(t) || 0) + 1);
  $("tags").hidden = !tags.size;
  $("tags").replaceChildren(el("div", { className: "side-head" }, el("h3", {}, texts.tags)),
    el("div", { className: "chips" }, [...tags].sort((a, b) => a[0].localeCompare(b[0])).map(([t, n]) => link({ kind: "tag", name: t }, [el("span", {}, `#${t}`), el("small", {}, String(n))], { className: "chip" }))));
  drawCategories();
  $("side-scroll").scrollTop = at;

  $("bottom").replaceChildren(...["all", "gb", "presets", "queue"].map(k => {
    const own = place.kind === k || k === "all" && !["gb", "presets", "queue", "settings"].includes(place.kind);
    const a = link({ kind: k }, [icon(PLACES[k].icon), el("span", {}, k === "all" ? texts.library : k === "gb" ? "GameBanana" : texts[k]), k === "queue" && open ? el("b", {}, String(open)) : ""], { className: "" });
    if (own) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
    return a;
  }));
}

/** The field stays the same element, or it would lose what is typed. */
let find;
function drawCategories() {
  find ??= el("input", { id: "find", type: "search", autocomplete: "off", oninput: drawCategories });
  find.placeholder = texts.find_category;
  find.setAttribute("aria-label", texts.find_category);
  const needle = plain(find.value.trim());
  const list = state.categories.filter(c => plain(c.name).includes(needle)).map(c => {
    const [n, on] = counted.get(c.name) || [0, 0];
    const picture = c.icon ? el("img", { src: categoryPicture(c, "icon"), alt: "", loading: "lazy" }) : el("i", { className: "none" });
    return link({ kind: "category", name: c.name }, [picture, el("span", {}, c.name), el("small", {}, on ? el("b", {}, String(on)) : "", on ? `/${n}` : String(n))]);
  });
  const typing = document.activeElement === find;
  $("categories").replaceChildren(link({ kind: "categories" }, [icon("grid"), el("span", {}, texts.categories), el("small", {}, String(state.categories.length))]), ...(state.categories.length > 8 ? [find] : []), ...list);
  if (typing) find.focus({ preventScroll: true });
}

function drawTools() {
  const sure = (title, about, path) => question(title, about, texts.continue, () => act(path, {}, texts.done));
  $("tools").replaceChildren(
    key("reload", texts.reload, () => act("/api/reload", {}, texts.done)),
    key("shuffle", texts.shuffle, () => sure(texts.shuffle, texts.shuffle_ask, "/api/shuffle")),
    key("power", texts.all_off, () => sure(texts.all_off, texts.all_off_ask, "/api/all_off")),
    key("key", texts.f10, async () => {
      const r = await act("/api/f10", {});
      if (r) toast(r.sent ? texts.done : texts.f10_none);
    }),
    key("leave", texts.leave, () => question(texts.leave, texts.leave_ask, texts.continue, async () => {
      if (await act("/api/leave", {})) showPairing();
    })));
}

// ---- Sheets ----

function sheet(kind, ...inside) {
  const s = $("sheet");
  cover(() => {
    s.close();
    opened = null;
  });
  s.className = `pane ${kind}`;
  s.replaceChildren(...inside);
  s.showModal();
  s.scrollTop = 0;
}
$("sheet").addEventListener("cancel", e => { e.preventDefault(); uncover(); });
$("sheet").addEventListener("click", e => {
  if (e.target !== $("sheet")) return;
  const r = $("sheet").getBoundingClientRect();
  if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) uncover();
});

function question(title, about, yes, action) {
  sheet("", el("h2", {}, title), el("p", { className: "dim" }, about), el("div", { className: "buttons" },
    el("button", { onclick: uncover }, texts.cancel),
    el("button", { className: "main", onclick: () => { uncover(); action(); } }, yes)));
}

const SORTS = {
  usual: null,
  az: (a, b) => a.name.localeCompare(b.name),
  za: (a, b) => b.name.localeCompare(a.name),
  new: (a, b) => (b.updated || 0) - (a.updated || 0),
  size: (a, b) => b.size - a.size,
  active: (a, b) => b.on - a.on,
};

function lookSheet() {
  const again = () => { draw(); lookSheet.fill(); };
  lookSheet.fill = () => {
    const shape = (rows, name, text) => el("button", { "aria-pressed": likes.rows === rows, onclick: () => { like({ rows }); again(); } }, icon(name), text);
    const size = el("input", {
      type: "range", min: 130, max: 320, step: 10, value: likes.size, "aria-label": texts.size,
      oninput: e => { like({ size: Number(e.target.value) }); applyLikes(); },
    });
    $("sheet").replaceChildren(
      el("div", { className: "two" }, shape(false, "grid", texts.tiles), shape(true, "list", texts.list)),
      wide.matches && !likes.rows ? el("label", {}, el("h3", {}, texts.size), size) : "",
      el("h3", {}, texts.sort),
      el("div", { className: "choices", role: "radiogroup", "aria-label": texts.sort }, Object.keys(SORTS).map(s => el("button", {
        role: "radio", "aria-checked": String(likes.sort === s), onclick: () => { like({ sort: s }); uncover(); draw(true); },
      }, texts[`sort_${s}`]))));
  };
  sheet("");
  lookSheet.fill();
}

function applyLikes() {
  if (wide.matches) document.documentElement.style.setProperty("--tile", `${likes.size}px`);
  else document.documentElement.style.removeProperty("--tile");
}

// ---- Mods ----

const plain = t => t.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "").replace(/ł/g, "l");
const tilePicture = m => m.picture ? `/picture?id=${encodeURIComponent(m.id)}&v=${m.picture}` : null;
/** The one for the shape tiles have now: over the whole phone they are wide. */
const shaped = m => m.wide && !wide.matches && !likes.rows ? `/picture?id=${encodeURIComponent(m.id)}&v=${m.wide}&wide=1` : tilePicture(m);
const categoryPicture = (c, what) => c[what] ? `/picture?category=${encodeURIComponent(c.name)}&v=${c[what]}${what === "icon" ? "" : `&tile=${what}`}` : null;

/** Shows the change at once; FlairX says soon how it really is. */
async function toggle(m, force) {
  const on = !m.on;
  const show = is => { m.on = is; tiles.get(m.id)?.show(m); fillInfo(); };
  show(on);
  try {
    await ask("/api/toggle", { id: m.id, on, force });
  } catch (e) {
    show(!on);
    if (e.status === 409) question(m.name, `${texts.conflict} ${e.body.active.join(", ")}`, texts.on, () => toggle(m, true));
    else complain(e);
  }
}

function favorite(m) {
  m.favorite = !m.favorite;
  tiles.get(m.id)?.show(m);
  fillInfo();
  act("/api/favorite", { id: m.id });
}

/** The tiles by mod. They stay the same elements, so pictures do not blink. */
const tiles = new Map();

class Tile {
  constructor(id) {
    const mod = () => state.mods.find(m => m.id === id);
    this.name = el("b");
    this.about = el("small");
    this.badges = el("span", { className: "badges" });
    this.picture = el("button", { className: "picture", onclick: () => openMod(mod()) });
    this.star = el("button", { className: "star", onclick: () => favorite(mod()) }, icon("star"));
    this.strip = el("button", { className: "strip", onclick: () => toggle(mod()) }, el("span", {}, this.name, this.about), el("span", { className: "switch" }));
    this.e = el("article", { className: "tile" }, this.picture, this.badges, this.star, this.strip);
    this.e.tile = this;
  }

  show(m) {
    this.e.classList.toggle("on", m.on);
    this.e.classList.toggle("cover", m.cover);
    this.name.textContent = m.name;
    this.about.textContent = place.kind === "category" && !searching() ? m.author : m.category;
    this.picture.setAttribute("aria-label", m.name);
    this.strip.setAttribute("aria-pressed", m.on);
    this.strip.title = m.on ? texts.off : texts.on;
    this.star.setAttribute("aria-pressed", m.favorite);
    this.star.title = texts.favorite;
    const src = shaped(m);
    if (src !== this.src) {
      this.src = src;
      this.picture.replaceChildren(src ? el("img", { src, alt: "", loading: "lazy", decoding: "async" }) : icon("layers"));
    }
    this.badges.replaceChildren(...[m.outdated && el("span", { title: texts.outdated }, icon("update")), m.broken && el("span", { className: "b", title: texts.broken }, icon("broken"))].filter(Boolean));
    return this.e;
  }
}

function tile(m) {
  if (!tiles.has(m.id)) tiles.set(m.id, new Tile(m.id));
  return tiles.get(m.id).show(m);
}

/** Puts `list` into the page. Those that were in sight glide to their new places. */
function arrange(to, list, fresh) {
  const now = [...to.children];
  if (now.length === list.length && now.every((e, i) => e === list[i])) return;
  const focus = to.contains(document.activeElement) ? document.activeElement : null;
  const seen = new Map();
  if (!fresh && !calm.matches) {
    for (const e of now) {
      const r = e.getBoundingClientRect();
      if (r.bottom > 0 && r.top < innerHeight) seen.set(e, r);
    }
  }
  to.replaceChildren(...list);
  if (focus?.isConnected) focus.focus({ preventScroll: true });
  for (const [e, was] of seen) {
    if (!e.isConnected) continue;
    const is = e.getBoundingClientRect(), dx = was.left - is.left, dy = was.top - is.top;
    if (dx || dy) e.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }], { duration: 380, easing: "cubic-bezier(.2, .9, .3, 1)" });
  }
}

/** The tile under the pointer leans, as in the program. */
function lean() {
  let last = null;
  addEventListener("pointermove", e => {
    const t = e.pointerType === "mouse" && !likes.rows && !calm.matches ? e.target.closest?.(".tile") : null;
    if (last && last !== t) { last.style.setProperty("--x", 0); last.style.setProperty("--y", 0); }
    last = t;
    if (!t) return;
    const r = t.getBoundingClientRect();
    t.style.setProperty("--x", (((e.clientX - r.left) / r.width) * 2 - 1).toFixed(2));
    t.style.setProperty("--y", (((e.clientY - r.top) / r.height) * 2 - 1).toFixed(2));
  }, { passive: true });
}

// ---- One mod ----

let opened = null;

/** Pictures as they are, one at a time, over a strip of small ones. `ready` once it is on the page. */
function gallery(count, src, small, cover, name) {
  const slides = Array.from({ length: count }, (_, n) => el("div", { className: `slide${cover ? " cover" : ""}`, onclick: e => e.currentTarget.classList.remove("cover") },
    el("img", { src: src(n), alt: `${name}, ${n + 1}`, loading: n ? "lazy" : "eager", decoding: "async" })));
  const stage = el("div", { className: "stage", tabIndex: 0 }, count ? slides : el("div", { className: "slide" }, icon("layers")));
  const film = el("div", { className: `film${cover ? " cover" : ""}` });
  let at = 0;
  const to = n => stage.scrollTo({ left: Math.max(0, Math.min(count - 1, n)) * stage.clientWidth, behavior: calm.matches ? "auto" : "smooth" });
  const back = el("button", { className: "arrow", "aria-label": texts.previous, onclick: () => to(at - 1) }, icon("left"));
  const next = el("button", { className: "arrow next", "aria-label": texts.next, onclick: () => to(at + 1) }, icon("right"));
  const marked = () => {
    [...film.children].forEach((b, n) => n === at ? b.setAttribute("aria-current", "true") : b.removeAttribute("aria-current"));
    const b = film.children[at];
    if (b) film.scrollTo({ left: b.offsetLeft - film.offsetLeft - (film.clientWidth - b.offsetWidth) / 2, behavior: "smooth" });
    back.hidden = at === 0;
    next.hidden = at >= count - 1;
  };
  if (count > 1) film.append(...slides.map((_, n) => el("button", { "aria-label": `${n + 1} / ${count}`, onclick: () => to(n) }, el("img", { src: small(n), alt: "", loading: "lazy", decoding: "async" }))));
  stage.addEventListener("scroll", () => {
    const n = Math.round(stage.scrollLeft / Math.max(1, stage.clientWidth));
    if (n !== at) { at = n; marked(); }
  }, { passive: true });
  return { e: el("div", { className: "gallery" }, stage, count > 1 && film, back, next), to: d => to(at + d), ready: marked };
}

async function openMod(m) {
  if (!m) return;
  let more;
  try {
    more = await ask(`/api/mod?id=${encodeURIComponent(m.id)}`);
  } catch (e) {
    return complain(e);
  }
  const src = n => `/picture?id=${encodeURIComponent(m.id)}&v=${more.pictures[n]}&n=${n}`;
  const g = gallery(more.pictures.length, src, src, m.cover, m.name), info = el("div", { className: "info" });
  sheet("mod", g.e, info);
  opened = { id: m.id, more, info, to: g.to };
  fillInfo();
  g.ready();
}

/** What there is to know about the open mod, also after it changed. */
function fillInfo() {
  if (!opened?.info) return;
  const m = state?.mods.find(x => x.id === opened.id);
  if (!m) return uncover();
  const { more, info } = opened;
  const top = info.scrollTop, focus = info.contains(document.activeElement) && document.activeElement.className;
  const facts = [m.author, more.version && `v${more.version.replace(/^v/i, "")}`, m.size && weight(m.size)].filter(Boolean).map(t => el("span", {}, t));
  info.replaceChildren(
    el("header", {}, el("div", {}, el("h2", {}, m.name), link({ kind: "category", name: m.category }, m.category, { className: "dim" })), key("pencil", texts.edit, () => editSheet(m, more.note)), key("close", texts.close, uncover)),
    el("div", { className: "facts" }, facts, m.tags.map(t => link({ kind: "tag", name: t }, `#${t}`, { className: "" }))),
    more.note ? el("section", {}, el("h3", {}, texts.note), el("p", { className: "note" }, more.note)) : "",
    el("section", {}, el("h3", {}, texts.hotkeys), more.hotkeys.length
      ? el("div", { className: "keys" }, more.hotkeys.map(h => hotkey(m, h)))
      : el("p", { className: "dim" }, texts.no_hotkeys)),
    el("section", {}, el("h3", {}, texts.gb_pictures), el("div", { className: "buttons" },
      more.pictures.length ? el("button", { className: "with", onclick: () => pictureJob(m, "tiles") }, icon("crop"), texts.tiles_again) : "",
      m.gb ? el("button", { className: "with", onclick: () => more.pictures.length ? picturesSheet(m) : pictureJob(m, "add") }, icon("photo"), texts.gb_get_pictures) : "")),
    m.gb ? el("div", { className: "buttons" }, el("button", { onclick: () => openGb(m.gb) }, texts.gb_details),
      m.outdated ? el("button", { className: "main", onclick: () => gbForm(m.gb, m.id) }, texts.gb_renew) : "") : "",
    more.url && !m.gb ? el("a", { className: "button", href: more.url, target: "_blank", rel: "noopener noreferrer" }, icon("out"), texts.open_page) : "",
    el("div", { className: "act" },
      el("button", { className: `switcher${m.on ? " on" : ""}`, "aria-pressed": m.on, onclick: () => toggle(m) }, m.on ? texts.off : texts.on, el("span", { className: `switch${m.on ? " on" : ""}` })),
      key("star", texts.favorite, () => favorite(m), { className: `icon${m.favorite ? " stars" : ""}`, "aria-pressed": m.favorite })));
  info.scrollTop = top;
  if (focus) info.querySelector(`.${focus.split(" ")[0]}`)?.focus({ preventScroll: true });
}

/** A shortcut of a mod. FlairX is told which one it is, never what to press. */
function hotkey(m, h) {
  const inside = [el("kbd", {}, h.key), el("span", {}, h.about)];
  if (!h.id) return el("div", {}, inside);
  return el("button", { title: m.on ? texts.press : texts.press_off, disabled: !m.on, onclick: async e => {
    const b = e.currentTarget;
    if (b.classList.contains("sent")) return;
    b.classList.add("sent");
    try { await ask("/api/hotkey", { id: m.id, hotkey: h.id }); } catch (e) { complain(e); }
    b.classList.remove("sent");
  } }, inside, icon("key"));
}

const weight = b => b >= 1 << 30 ? `${(b / (1 << 30)).toFixed(1)} GB` : `${Math.max(1, Math.round(b / (1 << 20)))} MB`;

// ---- What a place shows ----

const searching = () => !isGb() && $("search").value.trim() !== "";
const isOpen = j => j.state === "waits" || j.state === "runs";
/** How many mods a category has, and how many are on. */
let counted = new Map();

const PLACES = {
  all: { icon: "grid", fits: () => true },
  active: { icon: "power", fits: m => m.on },
  favorites: { icon: "star", fits: m => m.favorite },
  outdated: { icon: "update", fits: m => m.outdated },
  broken: { icon: "broken", fits: m => m.broken },
  category: { icon: "layers", fits: m => m.category === place.name },
  tag: { icon: "tag", fits: m => m.tags.includes(place.name) },
  categories: { icon: "layers", draw: drawGroups },
  presets: { icon: "layers", draw: drawPresets },
  queue: { icon: "list", draw: drawQueue },
  gb: { icon: "globe", draw: drawGb },
  settings: { icon: "gear", draw: drawOptions },
};

/** Every word, anywhere in the library. Those with # are tags. */
function found() {
  const words = plain($("search").value).split(/\s+/).filter(Boolean);
  return state.mods.filter(m => {
    const text = plain([m.name, m.category, m.author, ...m.tags, ...m.tags.map(t => `#${t}`)].join("\n"));
    return words.every(w => text.includes(w));
  });
}

const empty = (name, text, ...more) => el("div", { className: "empty" }, icon(name), el("p", {}, text), ...more);
const showAll = () => el("button", { onclick: () => go({ kind: "all" }) }, texts.show_all);

function drawMods(to, fresh) {
  let list = searching() ? found() : state.mods.filter(PLACES[place.kind].fits);
  if (SORTS[likes.sort]) list = [...list].sort(SORTS[likes.sort]);
  to.className = likes.rows ? "rows" : "tiles";
  $("count").textContent = list.length;
  const inside = list.map(tile);
  if (!state.game) inside.push(empty("grid", texts.no_game));
  else if (!list.length) inside.push(empty(searching() ? "search" : "grid", searching() ? texts.nothing : texts.nothing_here, searching() || place.kind !== "all" ? showAll() : ""));
  else if (place.kind === "all" && !searching() && state.hidden) inside.push(el("p", { className: "end" }, format(texts.hidden, state.hidden)));
  arrange(to, inside, fresh);
}

function drawGroups(to) {
  to.className = "tiles";
  $("count").textContent = state.categories.length;
  to.replaceChildren(...state.categories.map(c => {
    const [n, on] = counted.get(c.name) || [0, 0], src = !wide.matches && categoryPicture(c, "wide") || categoryPicture(c, "tile") || categoryPicture(c, "icon");
    return el("article", { className: "tile group" },
      el("button", { className: "picture", "aria-label": c.name, onclick: () => go({ kind: "category", name: c.name }) }, src ? el("img", { src, alt: "", loading: "lazy", decoding: "async" }) : icon("layers")),
      el("div", { className: "strip" }, el("span", {}, el("b", {}, c.name), el("small", {}, on ? `${on} / ${n}` : String(n)))));
  }));
}

/** The field stays the same element, as the one above the categories. */
let presetName;
function drawPresets(to) {
  to.className = "cards";
  $("count").textContent = state.presets.length || "";
  const mods = new Map(state.mods.map(m => [m.id.toLowerCase(), m]));
  const cards = state.presets.map(p => {
    const pictures = p.mods.map(id => mods.get(id.toLowerCase())).filter(m => m?.picture && !m.cover).slice(0, 5);
    return el("article", { className: `card pane${p.on ? " on" : ""}` },
      el("div", { className: "fan" }, pictures.map(m => el("img", { src: tilePicture(m), alt: "", title: m.name, loading: "lazy" }))),
      el("div", { className: "line" }, el("div", {}, el("b", {}, p.name), el("small", { className: "dim" }, format(texts.mods, p.mods.length))),
        p.on ? "" : key("save", texts.overwrite, () => question(p.name, format(texts.preset_over, p.name), texts.overwrite, () => savePreset(p.name, true))),
        el("button", { className: p.on ? "" : "main", disabled: p.on, onclick: () => act("/api/preset", { name: p.name }, texts.done) }, p.on ? texts.in_effect : texts.apply)));
  });
  presetName ??= el("input", { maxLength: 80, autocomplete: "off" });
  presetName.placeholder = texts.new_preset;
  presetName.setAttribute("aria-label", texts.new_preset);
  const typing = document.activeElement === presetName;
  const save = el("form", { className: "card pane save", onsubmit: async e => { e.preventDefault(); if (await savePreset(presetName.value)) presetName.value = ""; } },
    el("b", {}, texts.save_preset), el("div", { className: "line" }, presetName, el("button", { className: "main" }, texts.save)));
  to.replaceChildren(save, ...(cards.length ? cards : [empty("layers", texts.no_presets)]));
  if (typing) presetName.focus({ preventScroll: true });
}

function drawQueue(to) {
  to.className = "jobs";
  $("count").textContent = jobs.filter(isOpen).length || "";
  const does = (j, what, name) => key(name, texts[what], () => act("/api/queue", { id: j.id, act: what }));
  const locked = wanted ? el("article", { className: "job pane line" }, el("div", {}, el("b", {}, texts.password), el("small", { className: "dim" }, wanted.file)), el("button", { className: "main", onclick: passwordSheet }, texts.continue)) : null;
  const waiting = jobs.filter(j => j.state === "waits"), asks = j => cropAsked?.job === j.id;
  const rows = jobs.map(j => el("article", { className: "job pane" },
    el("div", { className: "line" },
      el("div", {}, el("b", {}, j.title), el("small", { className: j.error ? "bad" : "dim" }, j.error || (j.state === "waits" ? texts.waits : asks(j) ? texts.asks : j.detail))),
      asks(j) ? el("button", { className: "main", onclick: cropSheet }, texts.continue) : j.state === "runs" && j.progress !== null ? el("span", { className: "dim" }, `${j.progress}%`) : "",
      j.state === "waits" && j.id !== waiting[0].id ? does(j, "first", "up") : "",
      j.state === "waits" && j.joins ? does(j, "now", "play") : "",
      isOpen(j) && j.stops ? does(j, "stop", "close") : "",
      j.state === "failed" || j.state === "cancelled" ? does(j, "retry", "reload") : "",
      isOpen(j) ? "" : does(j, "remove", "close")),
    j.state === "runs" ? el("progress", { max: 100, "aria-label": j.title, ...(j.progress === null ? {} : { value: j.progress }) }) : ""));
  if (locked) rows.unshift(locked);
  if (jobs.some(j => !isOpen(j))) rows.push(el("button", { className: "clear", onclick: () => act("/api/queue", { act: "clear" }) }, texts.clear_done));
  to.replaceChildren(...(rows.length ? rows : [empty("list", texts.queue_empty)]));
}

/** A picture of what is open, far behind the glass. */
function drawBehind() {
  const c = place.kind === "category" && state.categories.find(x => x.name === place.name);
  const from = c && (c.tile || c.icon) ? categoryPicture(c, c.tile ? "tile" : "icon")
    : tilePicture(state.mods.find(m => m.on && m.picture && !m.cover) || state.mods.find(m => m.picture && !m.cover) || {});
  const b = $("behind"), last = b.lastElementChild;
  if ((last?.getAttribute("src") ?? null) === from) return;
  if (!from) return b.replaceChildren();
  const img = el("img", { src: from, alt: "" });
  img.addEventListener("load", () => {
    img.classList.add("on");
    setTimeout(() => { while (b.firstElementChild && b.firstElementChild !== img && b.lastElementChild === img) b.firstElementChild.remove(); }, 1000);
  });
  b.append(img);
}

function drawContent(fresh) {
  const own = PLACES[place.kind], to = $("content"), c = place.kind === "category" && state.categories.find(x => x.name === place.name);
  const search = searching();
  const name = isGb() ? gbTitle() : search ? texts.search_all : place.kind === "tag" ? `#${place.name}` : place.name || texts[place.kind];
  $("title").textContent = name;
  document.title = `${name} – FlairX`;
  $("top-icon").hidden = search || !c || !c.icon;
  if (!$("top-icon").hidden) $("top-icon").src = categoryPicture(c, "icon");
  $("search").placeholder = isGb() ? texts.gb_search : texts.search;
  $("clear").hidden = !$("search").value;
  const mods = search || !own.draw;
  $("look").hidden = !mods;
  $("top").classList.toggle("bare", !mods && place.kind !== "categories" && !isGb());
  if (mods) drawMods(to, fresh);
  else own.draw(to, fresh);
}

/** Everything. `fresh`: another place, so nothing glides. */
function draw(fresh) {
  const root = document.documentElement;
  root.style.setProperty("--accent", state.accent);
  root.classList.toggle("light", state.light);
  root.classList.toggle("dark", state.dark);
  applyLikes();
  counted = new Map();
  for (const m of state.mods) {
    const [n, on] = counted.get(m.category) || [0, 0];
    counted.set(m.category, [n + 1, on + (m.on ? 1 : 0)]);
  }
  if (place.kind === "category" && !counted.has(place.name) && !state.categories.some(c => c.name === place.name)) place = { kind: "all" };
  const ids = new Set(state.mods.map(m => m.id));
  for (const id of tiles.keys()) if (!ids.has(id)) tiles.delete(id);
  if (document.activeElement !== $("game")) {
    const games = state.games.map(g => el("option", { value: g.id, selected: g.id === state.game }, g.name));
    if (!state.game) games.unshift(el("option", { value: "", selected: true, disabled: true }, texts.no_game));
    $("game").replaceChildren(...games);
  }
  drawSide();
  drawContent(fresh);
  drawBehind();
  fillInfo();
}

async function loadTexts() {
  texts = await ask("/texts");
  document.title = "FlairX";
  $("search").placeholder = texts.search;
  $("search").setAttribute("aria-label", texts.search_all);
  $("offline").textContent = texts.offline;
  document.querySelectorAll("[data-text]").forEach(e => (e.textContent = texts[e.dataset.text]));
  document.querySelectorAll("[data-label]").forEach(e => { e.title = texts[e.dataset.label]; e.setAttribute("aria-label", texts[e.dataset.label]); });
  drawTools();
}

// ---- News ----

let following = null;

/** Waits for news and draws them, until the page is left or sent away. */
async function follow() {
  following?.abort();
  const own = (following = new AbortController());
  while (following === own) {
    try {
      const known = state ? state.revision : 0;
      const news = await ask(`/api/news?revision=${known}&jobs=${mark}`, null, own.signal);
      [jobs, mark] = [news.queue, news.jobs];
      if (state) { password(news.question); cropNews(news.crop); }
      if (!state || news.revision !== known) {
        const code = state?.code, first = !state, game = state?.game;
        const fresh = await ask("/api/state", null, own.signal);
        if (!first && code !== fresh.code) await loadTexts();
        state = fresh;
        document.documentElement.lang = (state.code || "en").replace(".json", "");
        $("pair").hidden = true;
        $("app").hidden = false;
        if (!first && game !== state.game && isGb()) place = { kind: "gb", name: "" };
        draw(first || game !== state.game);
        if (first) { password(news.question); cropNews(news.crop); }
      } else {
        drawSide();
        if (place.kind === "queue" && !searching()) drawContent();
      }
      $("offline").hidden = true;
    } catch (e) {
      if (own.signal.aborted || e.status === 401) return;
      if (!(e instanceof Refused) && !(e instanceof TypeError)) console.error(e);
      $("offline").hidden = false;
      await new Promise(go => setTimeout(go, 2500));
    }
  }
}

function showPairing() {
  following?.abort();
  following = state = null;
  tiles.clear();
  if (layer) { layer(); layer = null; }
  $("content").replaceChildren();
  $("behind").replaceChildren();
  $("app").hidden = true;
  $("pair").hidden = false;
}

async function pair(code) {
  $("pair-error").textContent = "";
  try {
    await ask("/api/pair", { code });
    $("code").value = "";
    follow();
  } catch (e) {
    $("pair-error").textContent = e.message || texts.offline;
  }
}

/** The code of a QR code is behind the #, which never leaves the browser as an
    address. A browser that is known keeps it for another one. */
async function comeIn() {
  const code = location.hash.slice(1);
  if (!code || code.startsWith("/")) return;
  history.replaceState(null, "", "/");
  const known = await fetch("/api/known", { cache: "no-store" }).then(r => r.ok, () => false);
  if (!known) await pair(code);
}
// The page may be open already, and gets another code.
addEventListener("hashchange", () => { if (!state) comeIn(); });

$("pair-form").addEventListener("submit", e => { e.preventDefault(); pair($("code").value); });
$("menu").addEventListener("click", openSide);
$("side-close").addEventListener("click", uncover);
$("shade").addEventListener("click", uncover);
$("look").addEventListener("click", lookSheet);
$("search").addEventListener("input", () => {
  if (isGb()) return void ($("clear").hidden = !$("search").value);
  drawContent(true);
  scrollTo(0, 0);
});
// Far away it is looked for once, not with every letter.
$("search").addEventListener("keydown", e => { if (e.key === "Enter" && isGb()) gbSearch($("search").value.trim()); });
$("clear").addEventListener("click", () => {
  $("search").value = "";
  if (isGb() && place.name) go(gbOf(""));
  else drawContent(true);
  $("search").focus();
});
$("game").addEventListener("change", e => { e.target.blur(); act("/api/game", { game: e.target.value }); });
wide.addEventListener("change", () => {
  if (document.documentElement.classList.contains("drawer")) uncover();
  if (state) draw(true);
});
addEventListener("keydown", e => {
  const writes = /INPUT|SELECT|TEXTAREA/.test(document.activeElement?.tagName);
  if (opened && (e.key === "ArrowLeft" || e.key === "ArrowRight")) { e.preventDefault(); opened.to(e.key === "ArrowLeft" ? -1 : 1); }
  else if (e.key === "/" && !writes && !$("sheet").open && state) { e.preventDefault(); $("search").focus(); }
  else if (e.key === "Escape" && document.activeElement === $("search")) { $("search").value = ""; $("search").blur(); drawContent(true); }
  else if (e.key === "Escape" && document.documentElement.classList.contains("drawer")) uncover();
});
// A phone stops waiting while the page is out of sight.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && state) follow();
});
strokes();
lean();

(async () => {
  while (true) {
    try { await loadTexts(); break; } catch { await new Promise(go => setTimeout(go, 1500)); }
  }
  await comeIn();
  read();
  // With an old code it may be paired already.
  if (!following) follow();
})();
