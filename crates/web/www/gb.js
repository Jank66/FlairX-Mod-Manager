"use strict";

/* GameBanana: lists, the page of a mod, and what to install of it. Which list
   is open is behind #/gb/: nothing (all mods), skins, followed, c and the
   number of a character, u and that of an author, s and what is searched. */

const GB_ORDERS = ["updated", "newest", "oldest", "likes", "views", "downloads", "comments"];
const GB_DAYS = [30, 90, 180];
const GB_KEYS = { updated: "changed", newest: "changed", oldest: "changed", likes: "likes", views: "views", downloads: "downloads", comments: "posts" };

const gb = { game: null, order: "updated", days: "", lists: new Map(), names: new Map(), characters: null, shown: null, tiles: new Map() };

const gbPicture = path => path ? `/gb/picture?of=${encodeURIComponent(path)}` : null;
const lang = () => document.documentElement.lang || "en";
const few = n => new Intl.NumberFormat(lang(), { notation: "compact", maximumFractionDigits: 1 }).format(n);
const day = t => t ? new Date(t * 1000).toLocaleDateString(lang(), { day: "numeric", month: "short", year: "numeric" }) : "";
const gbHas = id => state.mods.some(m => m.gb === id);
const gbOf = name => ({ kind: "gb", name });
const isGb = () => place.kind === "gb";

/** Shows that something is on its way from far. */
let waits = 0;
async function busy(promise) {
  document.documentElement.classList.toggle("busy", ++waits > 0);
  try { return await promise; } finally { document.documentElement.classList.toggle("busy", --waits > 0); }
}

/** Other games have other mods. */
function gbGame() {
  if (gb.game === state.game) return;
  Object.assign(gb, { game: state.game, characters: null, shown: null });
  gb.lists.clear();
  gb.tiles.clear();
}

// ---- Lists ----

function gbQuery(name) {
  const rest = name.slice(1);
  if (name === "followed") return { followed: 1 };
  if (name === "skins" || /^c\d+$/.test(name)) {
    const q = name === "skins" ? { skins: 1 } : { category: rest };
    return { ...q, order: gb.order, ...(gb.days && { days: gb.days }) };
  }
  if (/^u\d+$/.test(name)) return { author: rest };
  return name.startsWith("s") && rest ? { search: rest } : {};
}

function gbList() {
  const query = gbQuery(place.name || ""), key = JSON.stringify(query);
  if (!gb.lists.has(key)) gb.lists.set(key, { key, query, entries: [], authors: [], next: 1, more: true, hidden: 0, error: "", loading: false, scroll: 0 });
  return gb.lists.get(key);
}

async function gbLoad(l) {
  if (l.loading || !l.more) return;
  l.loading = true;
  l.error = "";
  if (gb.shown === l) gbEnd(l);
  try {
    const r = await ask(`/api/gb/list?${new URLSearchParams({ ...l.query, page: l.next })}`);
    const have = new Set(l.entries.map(e => e.id));
    l.entries.push(...r.entries.filter(e => !have.has(e.id)));
    if (l.query.days && l.query.order !== "oldest") l.entries.sort((a, b) => b[GB_KEYS[l.query.order]] - a[GB_KEYS[l.query.order]]);
    if (r.authors?.length) l.authors = r.authors;
    for (const e of r.entries) if (e.maker) gb.names.set(`u${e.maker}`, e.author);
    for (const a of r.authors || []) gb.names.set(`u${a.id}`, a.name);
    l.hidden += r.hidden || 0;
    Object.assign(l, { more: r.more, next: r.next, reached: r.reached, error: r.error || "" });
  } catch (e) {
    if (e.status === 401) return;
    l.error = e.message || texts.offline;
  } finally {
    l.loading = false;
  }
  if (gb.shown === l && isGb()) drawContent();
}

async function gbCharacters() {
  if (gb.characters) return;
  gb.characters = [];
  const game = state.game;
  const list = await ask("/api/gb/characters").catch(() => null);
  if (game !== state?.game) return;
  // The next look tries again.
  if (!list) return void (gb.characters = null);
  gb.characters = list;
  for (const c of list) gb.names.set(`c${c.id}`, c.name);
  if (isGb()) drawContent();
}

function gbTitle() {
  const name = place.name || "";
  if (name === "skins") return texts.gb_skins;
  if (name === "followed") return texts.gb_followed;
  if (name.startsWith("s") && name !== "skins") return name.slice(1) || "GameBanana";
  return gb.names.get(name) || "GameBanana";
}

/** What is typed is an address, a number, or words to look for. */
function gbSearch(text) {
  const id = text.match(/gamebanana\.com\/mods\/(\d+)/i)?.[1] || text.match(/^\d{4,}$/)?.[0];
  $("search").blur();
  if (id) openGb(Number(id));
  else go(gbOf(text ? `s${text}` : ""));
}

function gbBar() {
  const name = place.name || "", sorts = name === "skins" || /^c\d/.test(name);
  const chip = (to, text) => link(gbOf(to), text, { className: "chip" });
  const pick = (label, value, options, onchange) => {
    const s = el("select", { "aria-label": label, title: label, onchange: e => onchange(e.target.value) }, options.map(([v, t]) => el("option", { value: v }, t)));
    s.value = value;
    return s;
  };
  const again = () => { sorts ? draw(true) : go(gbOf("skins")); };
  const author = /^u\d/.test(name) && Number(name.slice(1)), first = gb.shown?.entries.find(e => e.maker === author);
  return el("div", { className: "gb-bar" },
    el("div", { className: "chips" }, chip("", texts.gb_all), chip("skins", texts.gb_skins), chip("followed", texts.gb_followed),
      author ? bell(author, first?.id) : "",
      key("reload", texts.gb_retry, () => { gb.lists.delete(gb.shown.key); drawContent(true); })),
    el("div", { className: "picks" },
      pick(texts.gb_character, sorts ? name : "", [["", texts.gb_character], ["skins", texts.gb_everyone], ...(gb.characters || []).map(c => [`c${c.id}`, c.name])], v => go(gbOf(v))),
      pick(texts.sort, sorts ? gb.order : "", [...(sorts ? [] : [["", texts.sort]]), ...GB_ORDERS.map(o => [o, texts[`gb_${o}`]])], v => { gb.order = v || "updated"; again(); }),
      pick(texts.gb_days, gb.days, [["", texts.gb_any_time], ...GB_DAYS.map(d => [String(d), texts[`gb_${d}`]])], v => { gb.days = v; again(); })));
}

const follows = id => state.followed.some(a => a.id === id);

/** Follows an author. FlairX takes his name from the mod `of`. */
function bell(id, of) {
  const on = follows(id);
  return key("bell", on ? texts.gb_unfollow : texts.gb_follow, async e => {
    e.currentTarget.disabled = true;
    await busy(act("/api/gb/follow", { id, of, on: !on }));
  }, { className: `icon${on ? " stars" : ""}`, "aria-pressed": on, disabled: !on && !of });
}

function gbTile(e) {
  if (!gb.tiles.has(e.id)) {
    const src = gbPicture(wide.matches ? e.picture : e.wide), badges = el("span", { className: "badges" });
    const get = el("button", { className: "get", onclick: () => gbForm(e.id) }, icon("update"));
    const t = el("article", { className: `tile found${e.cover ? " cover" : ""}` },
      el("button", { className: "picture", "aria-label": e.name, onclick: () => openGb(e.id) }, src ? el("img", { src, alt: "", loading: "lazy", decoding: "async" }) : icon("layers")),
      badges,
      el("div", { className: "strip" }, el("span", {}, el("b", {}, e.name), el("small", {}, e.author),
        el("small", { className: "stats" }, icon("heart"), few(e.likes), e.downloads ? icon("update") : icon("eye"), few(e.downloads || e.views))), get));
    gb.tiles.set(e.id, Object.assign(t, { badges, get }));
  }
  const t = gb.tiles.get(e.id), has = gbHas(e.id);
  t.get.title = has ? texts.gb_renew : texts.gb_get;
  t.get.setAttribute("aria-label", `${t.get.title}: ${e.name}`);
  t.badges.replaceChildren(...[has && el("span", { className: "has", title: texts.gb_installed }, icon("check"))].filter(Boolean));
  return t;
}

const person = a => link(gbOf(`u${a.id}`), [a.avatar ? el("img", { src: gbPicture(a.avatar), alt: "", loading: "lazy" }) : icon("user"), el("span", {}, a.name), a.mods ? el("small", {}, String(a.mods)) : ""], { className: "chip person" });

/** What is below the last mod. Coming near it loads on. */
const gbFoot = Object.assign(document.createElement("div"), { className: "end gb-end" });
const near = new IntersectionObserver(seen => {
  const l = gb.shown;
  if (seen.some(s => s.isIntersecting) && isGb() && l && !l.error && !l.reached) gbLoad(l);
}, { rootMargin: "900px" });

function gbEnd(l) {
  const again = text => el("button", { onclick: () => gbLoad(l) }, text);
  gbFoot.replaceChildren(...[
    l.loading ? el("span", { className: "spinner", role: "status" }) : "",
    !l.loading && l.error ? el("p", { className: "bad" }, l.error) : "",
    !l.loading && l.more && l.reached ? el("p", {}, format(texts.gb_reached, day(l.reached))) : "",
    !l.loading && l.more ? again(l.error ? texts.gb_retry : texts.gb_more) : "",
    !l.more && l.hidden ? el("p", {}, format(texts.gb_hidden, l.hidden)) : "",
  ].filter(Boolean));
}

function drawGb(to, fresh) {
  if (!state.game) {
    to.className = "tiles";
    return void to.replaceChildren(empty("grid", texts.no_game));
  }
  gbGame();
  const l = (gb.shown = gbList());
  gbCharacters();
  to.className = "tiles gb";
  $("count").textContent = "";
  const people = place.name === "followed" ? state.followed : l.authors;
  const nothing = !l.more && !l.entries.length && !people.length;
  arrange(to, [
    gbBar(),
    people.length ? el("div", { className: "chips people" }, people.slice(0, 40).map(person)) : null,
    ...l.entries.map(gbTile),
    nothing ? empty("search", place.name === "followed" ? texts.gb_followed_none : texts.gb_none) : null,
    gbFoot,
  ].filter(Boolean), fresh);
  gbEnd(l);
  // Looked at again, as it may be in sight still.
  near.disconnect();
  near.observe(gbFoot);
  if (fresh) requestAnimationFrame(() => gb.shown === l && scrollTo(0, l.scroll));
}
addEventListener("scroll", () => { if (state && isGb() && gb.shown && !layer) gb.shown.scroll = scrollY; }, { passive: true });

// ---- The page of a mod ----

const gbAsk = async id => {
  try { return await busy(ask(`/api/gb/mod?id=${id}`)); } catch (e) { complain(e); return null; }
};

async function openGb(id) {
  const e = await gbAsk(id);
  if (e && state) showGb(e);
}

function showGb(e) {
  if (e.maker) gb.names.set(`u${e.maker}`, e.author);
  if (e.group) gb.names.set(`c${e.group.id}`, e.group.name);
  const has = e.copies.length > 0, info = el("div", { className: "info" });
  const fact = (name, n) => n ? el("span", {}, icon(name), few(n)) : "";
  const talk = el("details", { ontoggle: t => t.target.open && !t.target.dataset.on && comments(t.target, e.id) }, el("summary", {}, `${texts.gb_talk} (${e.posts})`));
  info.append(
    el("header", {}, el("div", {}, el("h2", {}, e.name), e.maker ? link(gbOf(`u${e.maker}`), e.author, { className: "dim" }) : el("span", { className: "dim" }, e.author)),
      e.maker ? gbBell(e) : "", key("close", texts.close, uncover)),
    el("div", { className: "facts" }, fact("heart", e.likes), fact("update", e.downloads), fact("eye", e.views),
      e.version && el("span", {}, `v${e.version.replace(/^v/i, "")}`), el("span", {}, day(e.changed)), e.group && link(gbOf(`c${e.group.id}`), e.group.name, { className: "" })),
    has ? el("section", {}, el("h3", {}, texts.gb_installed), e.copies.map(c => el("p", {}, `${c.category} / ${c.name}`))) : "",
    el("section", {}, el("h3", {}, texts.gb_about), el("p", { className: "note" }, e.text || texts.gb_no_about)),
    e.posts ? talk : "",
    el("div", { className: "act" },
      el("button", { className: "main", disabled: !e.files.length, title: e.files.length ? "" : texts.gb_no_files, onclick: () => gbForm(e) }, icon("update"), has ? texts.gb_renew : texts.gb_get),
      el("a", { className: "icon", href: e.url, target: "_blank", rel: "noopener noreferrer", title: texts.open_page, "aria-label": texts.open_page }, icon("out"))));
  const g = gallery(e.pictures.length, n => gbPicture(e.pictures[n].full), n => gbPicture(e.pictures[n].small), e.cover, e.name);
  sheet("mod", g.e, info);
  opened = { to: g.to };
  g.ready();
}

function gbBell(e) {
  const b = bell(e.maker, e.id);
  // The page stays open, so the bell shows itself how it is now.
  b.addEventListener("click", async () => {
    while (b.disabled && b.isConnected) {
      await new Promise(go => setTimeout(go, 200));
      if (follows(e.maker) !== (b.getAttribute("aria-pressed") === "true")) return b.replaceWith(gbBell(e));
    }
  });
  return b;
}

async function comments(to, id) {
  to.dataset.on = "1";
  const one = c => {
    const answers = el("div", { className: "answers" });
    const more = c.replies ? el("button", { className: "plain", onclick: async t => {
      t.target.disabled = true;
      const list = await busy(ask(`/api/gb/replies?id=${c.id}`)).catch(complain);
      if (!list) return void (t.target.disabled = false);
      t.target.remove();
      answers.append(...list.map(one));
    } }, format(texts.gb_replies, c.replies)) : "";
    return el("article", { className: "talk" }, c.avatar ? el("img", { src: gbPicture(c.avatar), alt: "", loading: "lazy" }) : icon("user"),
      el("div", {}, el("b", {}, c.name), " ", el("small", { className: "dim" }, day(c.added)), el("p", { className: "note" }, c.text), more, answers));
  };
  const load = async page => {
    const r = await busy(ask(`/api/gb/comments?id=${id}&page=${page}`)).catch(complain);
    if (!r) return void delete to.dataset.on;
    to.append(...r.list.map(one));
    if (r.more) to.append(el("button", { onclick: e => { e.target.remove(); load(page + 1); } }, texts.gb_more));
    else if (page === 1 && !r.list.length) to.append(el("p", { className: "dim" }, texts.gb_no_talk));
  };
  await load(1);
}

// ---- What to install ----

/** `from`: the page of the mod, or its number. `copy`: which one to update. */
async function gbForm(from, copy) {
  const e = typeof from === "number" ? await gbAsk(from) : from;
  if (!e || !state) return;
  const has = e.copies.length > 0;
  const field = (text, input) => el("label", { className: "field" }, el("h3", {}, text.replace(/:$/, "")), input);
  const tick = (text, about, has = {}) => {
    const input = el("input", { type: "checkbox", onchange: check, ...has });
    return { input, row: el("label", { className: "tick" }, input, el("span", {}, text, about ? el("small", {}, about) : "")) };
  };
  const files = e.files.map(f => ({ f, ...tick(f.name, [weight(f.size), f.downloads && few(f.downloads), day(f.added), f.about].filter(Boolean).join("  ·  "), { checked: e.files.length === 1 }) }));
  const name = el("input", { value: e.folder, maxLength: 120, oninput: check, autocomplete: "off" });
  const group = el("input", { value: e.category, maxLength: 80, oninput: check, autocomplete: "off" });
  group.setAttribute("list", "groups");
  const fresh = el("p", { className: "dim" });
  const which = el("select", {}, e.copies.map(c => el("option", { value: c.id, selected: c.id === copy }, `${c.category} / ${c.name}`)));
  const add = tick(`${texts.gb_get_pictures} (${e.pictures.length})`, "", { checked: true });
  const pictures = el("select", { onchange: check }, [["none", texts.gb_keep], ["add", texts.gb_add], ["replace", texts.gb_replace]].map(([v, t]) => el("option", { value: v }, t)));
  const clean = tick(texts.gb_clean, texts.gb_clean_about), zip = tick(texts.gb_zip, texts.gb_zip_about);
  const yes = el("button", { className: "main", onclick: send });
  const look = () => !e.pictures.length ? "none" : has ? pictures.value : add.input.checked ? "add" : "none";
  const picked = () => files.filter(f => f.input.checked).map(f => f.f);

  function check() {
    const list = picked(), size = list.reduce((sum, f) => sum + f.size, 0);
    const only = has && !list.length && look() !== "none", known = plain(group.value.trim());
    fresh.textContent = known && !state.categories.some(c => plain(c.name) === known) ? format(texts.gb_new_category, group.value.trim()) : "";
    fresh.hidden = !fresh.textContent;
    yes.disabled = !(list.length || only) || !has && !(name.value.trim() && known);
    yes.replaceChildren(icon("update"), only ? texts.gb_pictures_only : has ? texts.gb_renew : texts.gb_get, size ? ` · ${weight(size)}` : "");
  }

  async function send() {
    yes.disabled = true;
    const body = { id: e.id, files: picked().map(f => f.id), pictures: look() };
    Object.assign(body, has ? { copy: which.value, clean: clean.input.checked, backup: zip.input.checked } : { name: name.value, category: group.value });
    try {
      await busy(ask("/api/gb/install", body));
      cropMine = Date.now();
      uncover();
      toast(`${texts.gb_queued}: ${e.name}`);
    } catch (err) {
      yes.disabled = false;
      complain(err);
    }
  }

  sheet("form",
    el("header", {}, el("div", {}, el("h2", {}, e.name), el("p", { className: "dim" }, [e.author, e.version && `v${e.version.replace(/^v/i, "")}`].filter(Boolean).join("  ·  "))), key("close", texts.close, uncover)),
    ...(has ? [field(texts.gb_installed, which)] : [field(texts.gb_name, name), field(texts.gb_category, group), el("datalist", { id: "groups" }, state.categories.map(c => el("option", { value: c.name }))), fresh]),
    el("div", { className: "field" }, el("h3", {}, texts.gb_files), files.map(f => f.row)),
    !e.pictures.length ? "" : has ? field(`${texts.gb_pictures} (${e.pictures.length})`, pictures) : add.row,
    ...(has ? [clean.row, zip.row] : []),
    el("div", { className: "buttons foot" }, el("button", { onclick: () => typeof from === "number" ? uncover() : showGb(e) }, texts.cancel), yes));
  check();
}

// ---- Passwords of archives ----

/** A job waits for one. The computer asks, too; the first answer counts. */
let wanted = null;
function password(q) {
  const before = wanted;
  wanted = q || null;
  if (!q) return void ($("sheet").classList.contains("secret") && $("sheet").open && uncover());
  if (before?.id !== q.id && !$("sheet").open) passwordSheet();
}

function passwordSheet() {
  const q = wanted;
  if (!q) return;
  const input = el("input", { type: "text", autocomplete: "off", autocapitalize: "off", spellcheck: false, "aria-label": texts.password });
  const answer = word => { uncover(); act("/api/password", { id: q.id, password: word }); };
  sheet("secret", el("h2", {}, texts.password), el("p", { className: "dim" }, format(texts.password_ask, q.file)), q.again ? el("p", { className: "bad" }, texts.password_wrong) : "",
    el("form", { className: "field", onsubmit: e => { e.preventDefault(); if (input.value) answer(input.value); } }, input,
      el("div", { className: "buttons" }, el("button", { type: "button", onclick: () => answer(null) }, texts.cancel), el("button", { className: "main" }, texts.continue))));
  input.focus();
}
