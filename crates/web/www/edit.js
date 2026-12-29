"use strict";

// What the panel changes: the tiles a job asks about, and what is known about a mod.

// ---- The question what the tiles show ----

/** The one a job waits with: `{ id, job, name }`. The computer asks, too; the first answer counts. */
let cropAsked = null;
/** When this browser began a job that asks, whose question comes up by itself; 0 once all is done. */
let cropMine = 0;
/** The last one that was answered here. */
let cropDone = 0;

function cropNews(q) {
  const before = cropAsked;
  cropAsked = q || null;
  const open = $("sheet").open && $("sheet").classList.contains("crop");
  if (open && before && before.id !== q?.id && before.id !== cropDone) uncover();
  if (!q && cropMine && Date.now() - cropMine > 5000 && !jobs.some(isOpen)) cropMine = 0;
  if (!q || before?.id === q.id) return;
  if (cropMine && !$("sheet").open || open) setTimeout(() => cropAsked?.id === q.id && !$("sheet").open && cropSheet(), 160);
  else toast(`${q.name}: ${texts.asks}`);
}

const LEAST = 24;
const between = (v, least, most) => Math.min(Math.max(v, least), Math.max(least, most));

/** Moves a frame, but not over the edge of its picture. */
const slide = (f, dx, dy, [w, h]) => ({ ...f, x: between(f.x + dx, 0, w - f.w), y: between(f.y + dy, 0, h - f.h) });

/** Pulls a corner, -1 or 1 on each axis. The other one stays; `ratio` is a shape to keep. */
function pull(f, gx, gy, dx, dy, ratio, [w, h]) {
  const roomX = gx < 0 ? f.x + f.w : w - f.x, roomY = gy < 0 ? f.y + f.h : h - f.y;
  let nw = f.w + gx * dx, nh = f.h + gy * dy;
  if (ratio) {
    const most = Math.min(roomX, roomY * ratio);
    nw = between(f.w + (gx * dx + gy * dy * ratio) / 2, Math.min(LEAST, most), most);
    nh = nw / ratio;
  } else {
    nw = between(nw, Math.min(LEAST, roomX), roomX);
    nh = between(nh, Math.min(LEAST, roomY), roomY);
  }
  return { x: gx < 0 ? f.x + f.w - nw : f.x, y: gy < 0 ? f.y + f.h - nh : f.y, w: nw, h: nh };
}

/** Makes a frame larger or smaller around its middle. */
function zoom(f, by, [w, h]) {
  const most = Math.min(w / f.w, h / f.h), k = between(by, Math.min(LEAST / Math.min(f.w, f.h), most), most);
  return slide({ x: f.x + f.w * (1 - k) / 2, y: f.y + f.h * (1 - k) / 2, w: f.w * k, h: f.h * k }, 0, 0, [w, h]);
}

const frameOf = ([x, y, w, h]) => ({ x, y, w, h });
/** Whole pixels, inside the picture. */
function partOf(f, [w, h]) {
  const x = between(Math.round(f.x), 0, w - 1), y = between(Math.round(f.y), 0, h - 1);
  return [x, y, between(Math.round(f.w), 1, w - x), between(Math.round(f.h), 1, h - y)];
}

async function cropSheet() {
  if (!cropAsked) return;
  let q;
  try { q = await ask(`/api/crop?id=${cropAsked.id}`); } catch (e) { return complain(e); }
  if (cropAsked?.id !== q.id) return;
  const src = n => `/crop/picture?id=${q.id}&n=${n}&v=${q.sources[n][2]}`;
  const tiles = q.tiles.map(t => t && { n: t.n, f: frameOf(t.part) });
  /** Pictures that are cut, or left out with `null`. */
  const cuts = new Map();
  let at = tiles[0] ? 0 : tiles[1] ? 1 : 2, shown = 0;

  const tabs = el("div", { className: "tabs", role: "tablist" });
  const photo = el("img", { alt: "", draggable: false }), frame = el("div", { className: "frame", tabIndex: 0, "aria-label": q.name });
  for (const [gx, gy] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) frame.append(el("i", { className: `grip ${gx < 0 ? "l" : "r"}${gy < 0 ? "t" : "b"}`, "data-x": gx, "data-y": gy }));
  const light = el("i"), board = el("div", { className: "board" }, photo, el("div", { className: "around" }, light), frame), room = el("div", { className: "room" }, board);
  const film = el("div", { className: `film${q.cover ? " cover" : ""}` });
  const hint = el("p", { className: "dim hint" });
  const drop = el("button", { onclick: () => { cuts.get(shown) === null ? cuts.delete(shown) : cuts.set(shown, null); show(); } });
  const more = el("input", { type: "checkbox" });

  const size = n => q.sources[n];
  const current = () => at < 2 ? tiles[at].n : shown;
  const whole = n => ({ x: 0, y: 0, w: size(n)[0], h: size(n)[1] });
  const now = () => at < 2 ? tiles[at].f : cuts.get(shown) || whole(shown);
  function set(f) {
    if (at < 2) tiles[at].f = f;
    else {
      const [w, h] = size(shown);
      if (w - f.w < 1 && h - f.h < 1) cuts.delete(shown); else cuts.set(shown, f);
    }
    place();
  }

  /** Points of the screen for a pixel of the picture. */
  let scale = 1;
  function place() {
    const f = now(), gone = at === 2 && cuts.get(shown) === null;
    for (const e of [frame, light]) Object.assign(e.style, { left: `${f.x * scale}px`, top: `${f.y * scale}px`, width: `${f.w * scale}px`, height: `${f.h * scale}px` });
    board.classList.toggle("gone", gone);
  }
  function fit() {
    const [w, h] = size(current());
    if (!room.clientWidth) return;
    // Room for the corners at the edge.
    scale = Math.min((room.clientWidth - 28) / w, (room.clientHeight - 28) / h);
    Object.assign(board.style, { width: `${w * scale}px`, height: `${h * scale}px` });
    place();
  }

  function show() {
    const names = [[0, texts.crop_tall], [1, texts.crop_wide]].filter(([i]) => tiles[i]);
    if (q.previews) names.push([2, `${texts.gb_pictures} (${q.sources.length})`]);
    tabs.replaceChildren(...names.map(([i, name]) => el("button", { role: "tab", "aria-selected": String(i === at), onclick: () => { at = i; show(); } }, name)));
    const n = current();
    if (photo.getAttribute("src") !== src(n)) photo.src = src(n);
    [...film.children].forEach((b, i) => {
      if (i === n) b.setAttribute("aria-current", "true"); else b.removeAttribute("aria-current");
      b.classList.toggle("out", at === 2 && cuts.get(i) === null);
      b.classList.toggle("cut", at === 2 && !!cuts.get(i));
    });
    hint.textContent = at < 2 ? texts.crop_hint : texts.crop_hint_free;
    drop.hidden = at < 2;
    drop.textContent = cuts.get(shown) === null ? texts.crop_keep : texts.crop_remove;
    fit();
  }

  /** The part FlairX would take for this tile. */
  async function propose(n) {
    const tile = at;
    try {
      const f = frameOf(await ask(`/api/crop?id=${q.id}&n=${n}&tile=${tile}`));
      tiles[tile] = { n, f };
      show();
    } catch (e) { complain(e); }
  }
  if (q.sources.length > 1) film.append(...q.sources.map((_, n) => el("button", { "aria-label": `${n + 1} / ${q.sources.length}`, onclick: () => { if (at < 2) propose(n); else { shown = n; show(); } } },
    el("img", { src: src(n), alt: "", loading: "lazy", decoding: "async" }))));

  // One finger moves the frame or a corner, two make it larger or smaller.
  const fingers = new Map();
  let start = null;
  const begin = () => (start = { f: now(), grip: start?.grip, points: new Map([...fingers].map(([id, p]) => [id, { ...p }])) });
  board.addEventListener("pointerdown", e => {
    if (e.button || board.classList.contains("gone") || fingers.size === 2) return;
    e.preventDefault();
    frame.focus({ preventScroll: true });
    board.setPointerCapture(e.pointerId);
    fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    start = { grip: fingers.size === 1 && e.target.dataset.x ? [Number(e.target.dataset.x), Number(e.target.dataset.y)] : null };
    begin();
  });
  board.addEventListener("pointermove", e => {
    if (!fingers.has(e.pointerId) || !start) return;
    fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const [a, b] = [...fingers.keys()], full = size(current()), was = start.points, is = fingers;
    const moved = id => [(is.get(id).x - was.get(id).x) / scale, (is.get(id).y - was.get(id).y) / scale];
    if (b !== undefined) {
      const far = m => Math.hypot(m.get(a).x - m.get(b).x, m.get(a).y - m.get(b).y) || 1;
      const [ax, ay] = moved(a), [bx, by] = moved(b);
      return set(slide(zoom(start.f, far(is) / far(was), full), (ax + bx) / 2, (ay + by) / 2, full));
    }
    const [dx, dy] = moved(a);
    const shape = at < 2 ? q.shapes[at] : e.shiftKey ? start.f.w / start.f.h : 0;
    set(start.grip ? pull(start.f, ...start.grip, dx, dy, shape, full) : slide(start.f, dx, dy, full));
  });
  const up = e => {
    if (!fingers.delete(e.pointerId)) return;
    // The finger that is left goes on from here.
    start = null;
    if (fingers.size) begin();
  };
  board.addEventListener("pointerup", up);
  board.addEventListener("pointercancel", up);
  room.addEventListener("wheel", e => {
    e.preventDefault();
    if (!board.classList.contains("gone")) set(zoom(now(), Math.exp(e.deltaY * 0.0015), size(current())));
  }, { passive: false });
  frame.addEventListener("keydown", e => {
    const full = size(current()), step = Math.max(1, full[0] / (e.shiftKey ? 200 : 40));
    const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (by) set(slide(now(), ...by, full));
    else if (e.key === "+" || e.key === "=") set(zoom(now(), 1.06, full));
    else if (e.key === "-") set(zoom(now(), 1 / 1.06, full));
    else return;
    e.preventDefault();
    e.stopPropagation();
  });

  const send = async (act, button) => {
    button.disabled = true;
    const body = { id: q.id, act };
    if (act === "use" || act === "go_on") {
      body.tiles = tiles.map(t => t && { n: t.n, part: partOf(t.f, size(t.n)) });
      body.previews = Object.fromEntries([...cuts].map(([n, f]) => [n, f && partOf(f, size(n))]));
    }
    try { await ask("/api/crop", body); } catch (e) {
      button.disabled = false;
      return complain(e);
    }
    cropDone = q.id;
    if (act === "stop") cropMine = 0;
    if ($("sheet").open && $("sheet").classList.contains("crop")) uncover();
  };
  const reset = () => at < 2 ? propose(tiles[at].n) : (cuts.delete(shown), show());

  sheet("crop",
    el("header", {}, el("div", {}, el("h2", {}, q.name), q.of > 1 ? el("small", { className: "dim" }, `${q.nth} / ${q.of}`) : ""),
      key("back", texts.crop_reset, reset), key("close", texts.close, uncover)),
    tabs, hint, room, film.children.length ? film : "", drop,
    q.more ? el("label", { className: "tick" }, more, el("span", {}, texts.crop_go_on)) : "",
    el("div", { className: "buttons" },
      el("button", { title: texts.crop_stop_about, onclick: e => send("stop", e.currentTarget) }, texts.stop),
      el("button", { title: texts.crop_skip_about, onclick: e => send("skip", e.currentTarget) }, texts.skip),
      el("button", { className: "main", onclick: e => send(q.more && more.checked ? "go_on" : "use", e.currentTarget) }, texts.done)));
  show();
  new ResizeObserver(fit).observe(room);
}

// ---- A mod ----

/** Begins a job that asks for the tiles. */
async function pictureJob(m, what) {
  cropMine = Date.now();
  uncover();
  await act("/api/pictures", { id: m.id, act: what }, texts.gb_queued);
}

function picturesSheet(m) {
  sheet("", el("h2", {}, m.name), el("p", { className: "dim" }, texts.pictures_there),
    el("div", { className: "buttons" },
      el("button", { onclick: () => pictureJob(m, "replace") }, texts.gb_replace),
      el("button", { className: "main", onclick: () => pictureJob(m, "add") }, texts.gb_add)),
    el("button", { onclick: uncover }, texts.cancel));
}

function editSheet(m, note) {
  const name = el("input", { value: m.name, maxLength: 80, autocomplete: "off" });
  const group = el("select", {}, state.categories.map(c => el("option", { value: c.name, selected: c.name === m.category }, c.name)));
  if (!state.categories.some(c => c.name === m.category)) group.prepend(el("option", { value: m.category, selected: true }, m.category));
  const text = el("textarea", { rows: 4, maxLength: 4000 }, note || "");
  const all = [...new Set([...m.tags, ...state.mods.flatMap(x => x.tags)])], on = new Set(m.tags);
  const chips = el("div", { className: "chips" }), word = el("input", { maxLength: 60, autocomplete: "off", placeholder: texts.new_tag, "aria-label": texts.new_tag });
  const draw = () => chips.replaceChildren(...all.map(t => el("button", { type: "button", className: "chip", "aria-pressed": String(on.has(t)), onclick: () => { if (!on.delete(t)) on.add(t); draw(); } }, `#${t}`)));
  const add = () => {
    const t = word.value.trim().replace(/^#+/, "").trim(), known = all.find(x => x.toLowerCase() === t.toLowerCase());
    word.value = "";
    if (!t) return false;
    if (!known) all.unshift(t);
    on.add(known || t);
    draw();
    return true;
  };
  word.addEventListener("keydown", e => { if (e.key === "Enter") { e.preventDefault(); add(); } });
  draw();
  const field = (label, ...inside) => el("div", { className: "field" }, el("h3", {}, label.replace(/:$/, "")), ...inside);
  const yes = el("button", { className: "main" }, texts.save);
  const save = async e => {
    e.preventDefault();
    add();
    yes.disabled = true;
    try {
      await ask("/api/edit", { id: m.id, name: name.value, category: group.value, note: text.value, tags: [...on] });
      uncover();
      toast(texts.done);
    } catch (err) {
      yes.disabled = false;
      complain(err);
    }
  };
  sheet("form",
    el("header", {}, el("div", {}, el("h2", {}, texts.edit)), key("close", texts.close, uncover)),
    el("form", { onsubmit: save }, field(texts.gb_name, name), field(texts.gb_category, group),
      field(texts.tags, chips, el("div", { className: "line" }, word, key("check", texts.new_tag, add, { type: "button" }))),
      field(texts.note, text),
      el("div", { className: "buttons foot" }, el("button", { type: "button", onclick: uncover }, texts.cancel), yes)));
}

// ---- Presets ----

async function savePreset(name, over) {
  if (!name.trim()) return;
  try {
    await ask("/api/preset/save", { name, over });
    toast(texts.done);
    return true;
  } catch (e) {
    if (e.status === 409) question(texts.save_preset, format(texts.preset_over, e.body.name), texts.overwrite, () => savePreset(name, true));
    else complain(e);
  }
}

// ---- Settings ----

let optionsAt = -1, optionsLang = "";

/** Those FlairX offers here. They are asked for again whenever something changed. */
async function drawOptions(to) {
  $("count").textContent = "";
  if (!to.classList.contains("options")) {
    to.className = "options";
    to.replaceChildren();
    optionsAt = -1;
  }
  if (optionsAt === state.revision && optionsLang === state.code) return;
  [optionsAt, optionsLang] = [state.revision, state.code];
  let groups;
  try { groups = await ask("/api/settings"); } catch (e) { optionsAt = -1; return complain(e); }
  if (place.kind !== "settings" || !state) return;
  const focus = to.contains(document.activeElement) && document.activeElement.dataset.id;
  to.replaceChildren(...groups.map(g => el("section", {}, el("h3", {}, g.title), el("div", { className: "pane" }, g.options.map(option)))));
  if (focus) [...to.querySelectorAll("[data-id]")].find(e => e.dataset.id === focus)?.focus({ preventScroll: true });
}

function option(o) {
  const set = async (value, back) => {
    try { await ask("/api/setting", { id: o.id, value }); } catch (e) { back?.(); complain(e); }
  };
  const text = el("span", {}, el("b", {}, o.title), o.about ? el("small", { className: "dim" }, o.about) : "");
  if (o.kind === "switch") {
    const knob = el("span", { className: `switch${o.value ? " on" : ""}` });
    const row = el("button", { className: "option", role: "switch", "aria-checked": String(o.value), "data-id": o.id, onclick: () => {
      const show = () => { knob.classList.toggle("on", o.value); row.setAttribute("aria-checked", String(o.value)); };
      o.value = !o.value;
      show();
      set(o.value, () => { o.value = !o.value; show(); });
    } }, text, knob);
    return row;
  }
  if (o.kind === "job") {
    return el("div", { className: "option" }, text, el("button", { "data-id": o.id, onclick: () => act("/api/setting", { id: o.id }, texts.gb_queued) }, o.go));
  }
  const values = o.kind === "choice" ? o.values : Array.from({ length: o.most - o.least + 1 }, (_, i) => [o.least + i, String(o.least + i)]);
  const pick = el("select", { "data-id": o.id, "aria-label": o.title, onchange: e => set(o.kind === "number" ? Number(e.target.value) : e.target.value) },
    values.map(([v, name]) => el("option", { value: v, selected: v === o.value }, name)));
  return el("label", { className: "option" }, text, pick);
}
