"use strict";
/* Tags — local images and videos indexer. Dependency-free UI served from the Rust binary. */

const $ = (id) => document.getElementById(id);
const token = location.hash.length > 20 ? location.hash.slice(1) : sessionStorage.getItem("tagsToken") || "";
if (token) {
  sessionStorage.setItem("tagsToken", token);
  history.replaceState(null, "", location.pathname);
}

const PAGE = 120;
const WALL_VIEWS = ["library", "images", "videos", "duplicates", "missing"];
const TITLES = { library: "Library", images: "Photos", videos: "Videos", duplicates: "Duplicates", missing: "File history" };
const state = {
  view: "library",
  items: [],
  offset: 0,
  done: false,
  loading: false,
  seq: 0,
  special: {}, // {person, event, tag} plus a human label
  selected: new Set(),
  stats: null,
  lastAssets: -1,
  lastDone: -1,
  config: null,
  roots: [],
  viewerIndex: -1,
  people: null,
  q: "",
};

/* ---------- helpers ---------- */
function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined && text !== null) e.textContent = text;
  return e;
}
function svg(paths, viewBox = "0 0 24 24") {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", viewBox);
  s.setAttribute("aria-hidden", "true");
  s.innerHTML = paths; // static markup authored here, never user data
  return s;
}
const ICON = {
  folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  play: '<path d="M7 4.5v15l12-7.5z"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
};
let toastTimer;
function toast(message) {
  const t = $("toast");
  t.textContent = String(message);
  t.hidden = false;
  $("selectionBar").style.visibility = "hidden";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    t.hidden = true;
    $("selectionBar").style.visibility = "";
  }, 3800);
}
async function api(path, data) {
  const opts = { headers: { "X-Indexer-Token": token } };
  if (data !== undefined) {
    opts.method = "POST";
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(data);
  }
  const r = await fetch("/api/" + path, opts);
  let v;
  try {
    v = await r.json();
  } catch {
    throw Error(r.status === 403 ? "This session has expired. Reopen Tags from its menu or launcher." : "Tags isn't responding.");
  }
  if (!r.ok) throw Error(v.error || "Something went wrong.");
  return v;
}
const guard = (fn) => (...a) => Promise.resolve(fn(...a)).catch((e) => toast(e.message));
function previewUrl(hash, extra = {}) {
  return "/api/preview?" + new URLSearchParams({ hash, token, ...extra });
}
function image(hash, extra, alt = "") {
  const i = el("img");
  i.decoding = "async";
  i.loading = "lazy";
  i.alt = alt;
  i.onload = () => i.classList.add("ready");
  i.onerror = () => i.classList.add("ready");
  i.src = previewUrl(hash, extra);
  return i;
}
function size(n) {
  if (n >= 1e9) return (n / 1e9).toFixed(2) + " GB";
  if (n >= 1e6) return (n / 1e6).toFixed(1) + " MB";
  return Math.max(1, Math.round(n / 1e3)) + " KB";
}
// Capture times are stored as camera wall-clock time, so they are formatted in UTC to
// show exactly what the camera recorded.
const fmtDay = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
const fmtShortDay = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });
const fmtMonth = new Intl.DateTimeFormat(undefined, { month: "long", year: "numeric", timeZone: "UTC" });
const fmtTime = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit", timeZone: "UTC" });
const day = (t) => (t ? fmtDay.format(t * 1000) : "Date unknown");
function duration(s) {
  s = Math.round(s || 0);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}
function filename(p) {
  return (p || "").split(/[\\/]/).pop() || "File not found";
}
function plural(n, one, many = one + "s") {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}
function titleCase(s) {
  return s ? s.charAt(0).toUpperCase() + s.slice(1) : s;
}
function tagChip(name, kind = "", onClick, count) {
  const t = el(onClick ? "button" : "span", "tag " + kind, name);
  if (onClick) {
    t.type = "button";
    t.onclick = guard(onClick);
  }
  if (count !== undefined) t.append(el("span", "n", count));
  return t;
}

/* ---------- status & engine ---------- */
async function status() {
  let v;
  try {
    v = await api("status");
  } catch {
    $("phase").textContent = "Not connected";
    $("phaseDetail").textContent = "Restart Tags to reconnect";
    return;
  }
  const s = v.stats;
  state.stats = v;
  const set = (id, n) => ($(id).textContent = n ? n.toLocaleString() : "");
  set("countAll", s.assets);
  set("countImages", s.images);
  set("countVideos", s.videos);
  set("countPeople", s.people);
  set("countEvents", s.events);
  set("countDupes", s.duplicates);
  set("countErrors", s.errors + s.ai_errors);
  const w = v.worker || {};
  const phase = String(w.phase || "");
  const total = s.assets || 0;
  const analysed = s.ai_done + s.ai_errors;
  let title = "Up to date",
    detail = `${plural(total, "item")} indexed`,
    progress = 1,
    busy = false;
  if (w.paused) {
    title = "Paused";
    detail = "Indexing is on hold";
    progress = total ? analysed / total : 0;
  } else if (phase === "indexing") {
    title = "Reading files";
    detail = filename(w.path);
    busy = true;
    progress = 0.15;
  } else if (phase === "AI tagging" || (v.ai_assets && s.ai_pending > 0 && phase !== "idle")) {
    title = "Tagging";
    detail = `${analysed.toLocaleString()} of ${total.toLocaleString()} analysed`;
    busy = true;
    progress = total ? analysed / total : 0;
  } else if (phase === "waiting for resources") {
    title = "Waiting";
    detail = "Your computer is busy";
    progress = total ? analysed / total : 0;
  } else if (phase.startsWith("worker stopped")) {
    title = "Stopped";
    detail = phase.replace("worker stopped: ", "");
    progress = 0;
  } else if (!v.ai_assets) {
    detail = "AI models not installed";
  }
  $("phase").textContent = title;
  $("phaseDetail").textContent = detail;
  $("engine").classList.toggle("busy", busy);
  $("ringFill").style.strokeDashoffset = String(94.25 * (1 - Math.max(0, Math.min(1, progress))));
  $("pause").innerHTML = w.paused ? '<svg viewBox="0 0 24 24"><path d="M8 5.5v13l10-6.5z"/></svg>' : '<svg viewBox="0 0 24 24"><path d="M9 6v12M15 6v12"/></svg>';
  $("pause").title = w.paused ? "Resume indexing" : "Pause indexing";
  $("pause").setAttribute("aria-label", $("pause").title);

  const changedAssets = state.lastAssets !== -1 && state.lastAssets !== s.assets;
  const changedTags = state.lastDone !== -1 && state.lastDone !== s.ai_done;
  state.lastAssets = s.assets;
  state.lastDone = s.ai_done;
  if (WALL_VIEWS.includes(state.view) && !$("viewer").open) {
    if (changedAssets && window.scrollY < 400) await refresh();
    else if (changedTags) loadTagStrip();
    updateSubtitle();
  }
}

/* ---------- library wall ---------- */
function filterBody() {
  const f = {};
  for (const input of $("filters").elements) {
    if (!input.name) continue;
    f[input.name] = input.type === "number" ? Number(input.value) || 0 : input.value;
  }
  const { label, ...special } = state.special;
  return {
    ...f,
    ...special,
    q: state.q,
    sort: $("sort").value,
    offset: state.offset,
    limit: PAGE,
    kind: state.view === "images" ? "image" : state.view === "videos" ? "video" : f.kind,
    duplicates: state.view === "duplicates",
    missing: state.view === "missing",
  };
}
async function refresh() {
  state.offset = 0;
  state.done = false;
  state.items = [];
  await loadMore(true);
}
async function loadMore(reset = false) {
  if (state.loading && !reset) return;
  if (state.done && !reset) return;
  const id = ++state.seq;
  state.loading = true;
  try {
    const rows = await api("search", filterBody());
    if (id !== state.seq) return;
    state.items = reset ? rows : state.items.concat(rows);
    state.offset += rows.length;
    state.done = rows.length < PAGE;
    renderWall(reset);
  } finally {
    if (id === state.seq) state.loading = false;
  }
}
const fmtShortMonth = new Intl.DateTimeFormat(undefined, { month: "short", year: "numeric", timeZone: "UTC" });
function groups(items) {
  const byDate = ["newest", "oldest"].includes($("sort").value);
  if (!byDate) return [{ label: "", items }];
  const months = [];
  for (const it of items) {
    const label = it.capture_ts ? fmtMonth.format(it.capture_ts * 1000) : "Date unknown";
    const short = it.capture_ts ? fmtShortMonth.format(it.capture_ts * 1000) : "Date unknown";
    if (!months.length || months[months.length - 1].label !== label) months.push({ label, short, items: [] });
    months[months.length - 1].items.push(it);
  }
  // Fold runs of thin months into one section so a sparse year still fills rows.
  const out = [];
  for (const m of months) {
    const last = out[out.length - 1];
    if (last && (last.items.length < 6 || m.items.length < 3) && m.label !== "Date unknown" && last.label !== "Date unknown") {
      last.items.push(...m.items);
      last.end = m.short;
      last.merged = true;
    } else out.push({ ...m, items: [...m.items], end: m.short });
  }
  for (const g of out) if (g.merged) g.label = `${g.short} to ${g.end}`;
  return out;
}
function justify(items, width) {
  const gap = 6;
  const target = Math.max(170, Math.min(270, width / 5));
  const rows = [];
  let row = [],
    sum = 0;
  for (const it of items) {
    const ratio = it.width > 0 && it.height > 0 ? Math.max(0.5, Math.min(2.6, it.width / it.height)) : 1.4;
    row.push({ it, ratio });
    sum += ratio;
    const natural = sum * target + gap * (row.length - 1);
    if (natural >= width) {
      const h = (width - gap * (row.length - 1)) / sum;
      rows.push({ h, row });
      row = [];
      sum = 0;
    }
  }
  if (row.length) rows.push({ h: target, row, last: true });
  return rows;
}
function renderWall(animate) {
  const wall = $("wall");
  const width = wall.clientWidth || 900;
  wall.replaceChildren();
  let index = 0;
  for (const g of groups(state.items)) {
    const section = el("section", "month");
    if (g.label) {
      const h = el("h2", "", g.label);
      h.append(el("small", "", plural(g.items.length, "item")));
      section.append(h);
    }
    const rows = el("div", "rows");
    for (const { h, row } of justify(g.items, width)) {
      const line = el("div", "row");
      for (const { it, ratio } of row) line.append(tile(it, Math.floor(h * ratio), Math.round(h), index++));
      rows.append(line);
    }
    section.append(rows);
    wall.append(section);
  }
  if (animate) {
    wall.classList.remove("enter");
    void wall.offsetWidth;
    wall.classList.add("enter");
  }
  renderEmpty();
  updateSubtitle();
}
function tile(it, w, h, index) {
  const t = el("div", "tile");
  t.style.width = w + "px";
  t.style.height = h + "px";
  t.tabIndex = 0;
  t.setAttribute("role", "button");
  t.setAttribute("aria-label", filename(it.path));
  t.dataset.hash = it.hash;
  t.classList.toggle("selected", state.selected.has(it.hash));
  t.append(image(it.hash, {}, filename(it.path)));
  const open = () => openViewer(index);
  t.onclick = open;
  t.onkeydown = (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      open();
    }
  };
  const pick = el("button", "pick");
  pick.type = "button";
  pick.setAttribute("aria-label", "Select");
  pick.append(svg(ICON.check));
  pick.onclick = (e) => {
    e.stopPropagation();
    toggleSelect(it.hash, t);
  };
  t.append(pick);
  if (it.kind === "video") {
    const b = el("span", "badge");
    b.append(svg(ICON.play), document.createTextNode(duration(it.duration)));
    t.append(b);
  } else if (it.copies > 1) {
    t.append(el("span", "badge copies", `${it.copies} copies`));
  }
  const shade = el("div", "shade");
  shade.append(el("div", "name", filename(it.path)));
  if (it.tags) shade.append(el("div", "tags", it.tags));
  t.append(shade);
  return t;
}
function toggleSelect(hash, tileEl) {
  state.selected.has(hash) ? state.selected.delete(hash) : state.selected.add(hash);
  tileEl?.classList.toggle("selected", state.selected.has(hash));
  updateSelection();
}
function updateSelection() {
  const n = state.selected.size;
  $("selectionBar").hidden = n === 0;
  $("selectedCount").textContent = `${plural(n, "item")} selected`;
  $("wall").classList.toggle("selecting", n > 0);
}
function updateSubtitle() {
  const s = state.stats?.stats;
  if (!s) return;
  const v = state.view;
  const more = state.done ? "" : "+";
  $("title").textContent = state.q ? `“${state.q}”` : state.special.label ? titleCase(state.special.label) : TITLES[v] || "Library";
  let meta = "";
  if (state.q || state.special.label) meta = plural(state.items.length, "item") + more;
  else if (v === "library") meta = `${s.assets.toLocaleString()} items, ${size(s.bytes)}`;
  else if (v === "images") meta = plural(s.images, "photo");
  else if (v === "videos") meta = plural(s.videos, "video");
  else if (v === "duplicates") meta = plural(s.duplicates, "item");
  else if (v === "missing") meta = plural(state.items.length, "item") + more;
  $("meta").textContent = meta;
}
function renderEmpty() {
  const empty = $("empty");
  empty.replaceChildren();
  empty.hidden = state.items.length > 0;
  if (empty.hidden) return;
  const noScope = state.config && !state.config.roots.length && !state.config.whole_computer;
  const action = (label, fn, cls = "primary") => {
    const b = el("button", cls, label);
    b.onclick = guard(fn);
    empty.append(b);
  };
  if (noScope) {
    empty.append(el("h2", "", "Choose a folder to begin"));
    action("Choose folder", () => browse((path) => saveRoots([...(state.config.roots || []), path], true)));
  } else if (filtersActive()) {
    empty.append(el("h2", "", "No matches"));
    action("Clear search", clearAll, "");
  } else if (state.view === "duplicates") {
    empty.append(el("h2", "", "No duplicates"));
  } else if (state.view === "missing") {
    empty.append(el("h2", "", "Nothing moved or deleted"));
  } else {
    empty.append(el("h2", "", "Indexing…"));
  }
}
function filtersActive() {
  if (state.q || Object.keys(state.special).length) return true;
  return [...$("filters").elements].some((e) => e.name && e.value && e.value !== "0");
}
function renderActiveFilters() {
  const box = $("activeFilters");
  box.replaceChildren();
  if (!state.special.label && !state.q) return;
  if (state.q) box.append(tagChip(state.q, "on"));
  if (state.special.label) box.append(tagChip(state.special.label, "on"));
  const c = el("button", "link", "Clear");
  c.type = "button";
  c.onclick = guard(clearAll);
  box.append(c);
}
async function clearAll() {
  $("filters").reset();
  state.q = "";
  state.special = {};
  renderActiveFilters();
  loadTagStrip();
  await refresh();
}
async function loadTagStrip() {
  if (!WALL_VIEWS.slice(0, 3).includes(state.view)) {
    $("tagStrip").replaceChildren();
    return;
  }
  const tags = await api("tags").catch(() => []);
  const strip = $("tagStrip");
  strip.replaceChildren();
  for (const t of tags.slice(0, 22)) {
    const on = state.special.tag === t.name;
    strip.append(
      tagChip(t.name, (t.user ? "user " : "") + (on ? "on" : ""), async () => {
        state.special = on ? {} : { tag: t.name, label: t.name };
        renderActiveFilters();
        loadTagStrip();
        await refresh();
      }, t.count),
    );
  }
}

/* ---------- navigation ---------- */
async function show(view, keepSpecial = false) {
  state.view = view;
  if (!keepSpecial) {
    state.special = {};
    state.q = "";
  }
  document.querySelectorAll(".nav button[data-view]").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
  for (const id of ["library", "people", "events", "settings", "errors"]) $(id).hidden = true;
  window.scrollTo({ top: 0 });
  if (WALL_VIEWS.includes(view)) {
    $("library").hidden = false;
    $("title").textContent = TITLES[view];
    renderActiveFilters();
    loadTagStrip();
    await refresh();
  } else if (view === "people") {
    $("people").hidden = false;
    await renderPeople();
  } else if (view === "events") {
    $("events").hidden = false;
    await renderEvents();
  } else if (view === "settings") {
    $("settings").hidden = false;
    renderThemes();
    await renderSettings();
  } else if (view === "errors") {
    $("errors").hidden = false;
    await renderDiagnostics();
  }
}
async function filterBy(special) {
  state.q = "";
  state.special = special;
  await show("library", true);
}

/* ---------- people ---------- */
function inlineName(current, placeholder, save) {
  const b = el("button", "inline-name" + (current ? "" : " unnamed"), current || placeholder);
  b.type = "button";
  b.title = "Rename";
  b.onclick = () => {
    const input = el("input", "inline-input");
    input.value = current || "";
    input.placeholder = placeholder;
    b.replaceWith(input);
    input.focus();
    let done = false;
    const finish = guard(async (commit) => {
      if (done) return;
      done = true;
      if (commit && input.value.trim() !== (current || "")) await save(input.value.trim());
      else input.replaceWith(b);
    });
    input.onkeydown = (e) => {
      if (e.key === "Enter") finish(true);
      if (e.key === "Escape") finish(false);
    };
    input.onblur = () => finish(true);
  };
  return b;
}
async function renderPeople() {
  const list = await api("people");
  state.people = list;
  const often = list.filter((p) => p.count > 1 || p.name);
  const once = list.filter((p) => !(p.count > 1 || p.name));
  $("peopleMeta").textContent = list.length ? plural(list.length, "person", "people") : "";
  const card = (p) => {
    const c = el("div", "person");
    const face = el("button", "face");
    face.type = "button";
    face.setAttribute("aria-label", `Show photos of ${p.name || "this person"}`);
    face.append(image(p.hash, { face: p.face }, ""));
    face.onclick = guard(() => filterBy({ person: p.id, label: p.name || "this person" }));
    const name = el("div", "pname" + (p.name ? "" : " unnamed"));
    name.append(inlineName(p.name, "Add a name", async (v) => {
      await api("person", { id: p.id, name: v });
      await renderPeople();
    }));
    c.append(face, name, el("div", "psub", plural(p.count, "photo")));
    return c;
  };
  $("peopleGrid").replaceChildren(...often.map(card));
  $("peopleOnce").replaceChildren(...once.map(card));
  $("onceTitle").hidden = !once.length || !often.length;
}

/* ---------- events ---------- */
function eventWhen(start, end) {
  if (!start) return "";
  const a = start * 1000,
    b = (end || start) * 1000;
  const sameDay = fmtShortDay.format(a) === fmtShortDay.format(b);
  return sameDay ? `${fmtDay.format(a)}, ${fmtTime.format(a)} to ${fmtTime.format(b)}` : `${fmtShortDay.format(a)} to ${fmtShortDay.format(b)}`;
}
async function renderEvents() {
  const list = await api("events");
  $("eventsMeta").textContent = list.length ? plural(list.length, "event") : "";
  $("eventGrid").replaceChildren(
    ...list.map((e) => {
      const tags = e.tags ? e.tags.split("|") : [];
      const title = e.name || titleCase(tags[0]) || "A moment";
      const card = el("article", "event");
      const cover = el("button", "cover");
      cover.type = "button";
      cover.setAttribute("aria-label", `Open ${title}`);
      cover.append(image(e.hash, {}, ""));
      const stack = el("span", "badge stack", plural(e.count, "item"));
      cover.append(stack);
      cover.onclick = guard(() => filterBy({ event: e.id, label: title }));
      const h = el("h3");
      h.append(inlineName(title, "Name this event", async (v) => {
        await api("event", { id: e.id, name: v });
        await renderEvents();
      }));
      const chips = el("div", "chips");
      for (const t of tags) chips.append(tagChip(t, "meta"));
      const text = el("div");
      text.append(h, el("div", "when", eventWhen(e.start, e.end)));
      card.append(cover, text, chips);
      return card;
    }),
  );
}

/* ---------- viewer ---------- */
async function openViewer(index) {
  const it = state.items[index];
  if (!it) return;
  state.viewerIndex = index;
  const v = $("viewer");
  if (!v.open) v.showModal();
  $("prevItem").hidden = index <= 0;
  $("nextItem").hidden = index >= state.items.length - 1 && state.done;
  const stage = $("stageMedia");
  stage.replaceChildren();
  if (it.kind === "video") {
    const video = el("video");
    video.controls = true;
    video.playsInline = true;
    video.preload = "metadata";
    video.poster = previewUrl(it.hash, { size: "large" });
    video.src = "/api/file?" + new URLSearchParams({ hash: it.hash, token });
    stage.append(video);
  } else {
    // Show the cached grid thumbnail at once, then swap in the sharp version.
    const img = el("img");
    img.alt = filename(it.path);
    img.src = previewUrl(it.hash);
    const large = new Image();
    large.onload = () => {
      if (state.viewerIndex === index) img.src = large.src;
    };
    large.src = previewUrl(it.hash, { size: "large" });
    stage.append(img);
  }
  await renderPanel(it.hash);
  if (index >= state.items.length - 3 && !state.done) loadMore();
}
function step(delta) {
  const next = state.viewerIndex + delta;
  if (next >= 0 && next < state.items.length) openViewer(next).catch((e) => toast(e.message));
}
function section(title) {
  const s = el("section");
  if (title) s.append(el("h3", "", title));
  return s;
}
function facts(rows) {
  const dl = el("dl", "facts");
  for (const [k, v] of rows) {
    if (v === undefined || v === null || v === "") continue;
    dl.append(el("dt", "", k));
    const dd = el("dd");
    v instanceof Node ? dd.append(v) : (dd.textContent = String(v));
    dl.append(dd);
  }
  return dl;
}
async function renderPanel(hash) {
  const panel = $("panel");
  const a = await api("detail?hash=" + encodeURIComponent(hash));
  if (state.items[state.viewerIndex]?.hash !== hash) return;
  panel.replaceChildren();
  const present = a.paths.filter((p) => p.present);
  const head = el("div");
  head.append(el("h2", "", filename(present[0]?.path || a.paths[0]?.path)));
  head.append(el("div", "taken", a.capture_ts ? `${day(a.capture_ts)}, ${fmtTime.format(a.capture_ts * 1000)}` : "Date unknown"));
  if (a.caption) head.append(el("p", "caption", a.caption));
  panel.append(head);

  // Tags
  const tagSec = section("Tags");
  const chips = el("div", "chips");
  const order = { user: 0, ai: 1, "event-inferred": 2, metadata: 3 };
  // File facts (size band, orientation, date) live under Details; chips show meaning.
  const tags = [...a.tags].filter((t) => t.name !== "no detected faces" && t.source !== "metadata").sort((x, y) => order[x.source] - order[y.source] || y.confidence - x.confidence);
  for (const t of tags) {
    const kind = t.source === "user" ? "user" : t.source === "metadata" ? "meta" : t.source === "event-inferred" ? "event" : "";
    const chip = tagChip(t.name, kind, () => {
      $("viewer").close();
      return filterBy({ tag: t.name, label: t.name });
    });
    chip.title = t.source === "ai" ? `Suggested by on-device AI` : t.source === "user" ? "Added by you" : t.source === "metadata" ? "From the file" : "From the event";
    if (t.source === "user") {
      const x = el("span", "x", "×");
      x.setAttribute("role", "button");
      x.setAttribute("aria-label", `Remove ${t.name}`);
      x.onclick = guard(async (e) => {
        e.stopPropagation();
        await api("tag", { hash, name: t.name, remove: true });
        await renderPanel(hash);
      });
      chip.append(x);
    }
    chips.append(chip);
  }
  const add = el("form", "add-tag");
  const input = el("input");
  input.placeholder = "Add your own tag";
  input.setAttribute("aria-label", "Add your own tag");
  add.append(input);
  add.onsubmit = guard(async (e) => {
    e.preventDefault();
    if (!input.value.trim()) return;
    await api("tag", { hash, name: input.value.trim() });
    await renderPanel(hash);
    loadTagStrip();
  });
  tagSec.append(chips, add);
  panel.append(tagSec);

  // People
  if (a.faces.length) {
    const ps = section("People");
    const faces = el("div", "faces");
    const people = state.people || (state.people = await api("people").catch(() => []));
    for (const f of a.faces) {
      const chip = el("div", "face-chip");
      chip.append(image(hash, { face: f.id }, f.name || "Unnamed person"));
      chip.append(inlineName(f.name, "Add a name", async (v) => {
        await api("person", { id: f.person_id, name: v });
        state.people = null;
        await renderPanel(hash);
      }));
      const fix = el("select");
      fix.setAttribute("aria-label", "Correct this person");
      fix.append(new Option("Change", ""));
      for (const p of people.filter((p) => p.id !== f.person_id && p.name)) fix.append(new Option(p.name, p.id));
      fix.append(new Option("Someone new", "0"));
      fix.onchange = guard(async () => {
        if (fix.value === "") return;
        await api("face-reassign", { face_id: f.id, person_id: Number(fix.value), name: "" });
        state.people = null;
        await renderPanel(hash);
      });
      chip.append(fix);
      faces.append(chip);
    }
    ps.append(faces);
    panel.append(ps);
  }

  // Details
  const det = section("Details");
  const swatches = el("div", "swatches");
  for (const c of (a.colors || "").split(",").filter(Boolean)) {
    const s = el("span");
    s.style.background = /^#[0-9a-f]{6}$/i.test(c) ? c : "transparent";
    swatches.append(s);
  }
  det.append(
    facts([
      ["Type", a.kind === "video" ? `Video, ${duration(a.duration)}` : "Photo"],
      ["Dimensions", a.width ? `${a.width.toLocaleString()} × ${a.height.toLocaleString()}` : ""],
      ["File size", size(a.size)],
      ["Camera", a.device.trim()],
      ["Codec", a.codec],
      ["Date from", a.date_source.replace(" (fallback)", "").replace("exif (local wall time)", "camera metadata").replace("filesystem modified", "file modified time").replace("container", "video metadata")],
      ["Location", a.lat != null ? `${a.lat.toFixed(4)}, ${a.lon.toFixed(4)}` : ""],
      ["Colours", swatches.childElementCount ? swatches : ""],
    ]),
  );
  panel.append(det);

  // Similar
  const sim = section("Looks similar");
  const grid = el("div", "similar");
  sim.append(grid);
  panel.append(sim);
  api("similar?hash=" + hash)
    .then((list) => {
      const others = list.filter((s) => s.hash !== hash).slice(0, 9);
      if (!others.length) return sim.remove();
      for (const s of others) {
        const b = el("button");
        b.type = "button";
        b.title = s.hamming !== null && s.hamming <= 6 ? "Near-identical" : "Visually similar";
        b.append(image(s.hash, {}, ""));
        b.onclick = guard(async () => {
          const i = state.items.findIndex((x) => x.hash === s.hash);
          if (i >= 0) return openViewer(i);
          state.items.push({ hash: s.hash, kind: "image", path: "" });
          return openViewer(state.items.length - 1);
        });
        grid.append(b);
      }
    })
    .catch(() => sim.remove());

  // Files
  const files = section(a.paths.length > 1 ? `Stored in ${a.paths.length} places` : "Stored at");
  const paths = el("div", "paths");
  for (const p of a.paths) {
    const row = el("div");
    row.append(el("span", "dot" + (p.present ? "" : " gone")), el("span", "", p.path + (p.present ? "" : " (no longer there)")));
    paths.append(row);
  }
  files.append(paths);
  panel.append(files);

  // Actions + technical
  const act = section("");
  const actions = el("div", "actions");
  const mk = (label, fn, cls = "quiet") => {
    const b = el("button", cls, label);
    b.type = "button";
    b.onclick = guard(fn);
    return b;
  };
  actions.append(
    mk(state.selected.has(hash) ? "Selected" : "Select", async () => {
      toggleSelect(hash, document.querySelector(`.tile[data-hash="${hash}"]`));
      await renderPanel(hash);
    }),
    mk("Check file integrity", async () => {
      const r = await api("verify", { hash });
      toast(r.match ? "Intact. The file matches its fingerprint exactly." : "This file has changed since it was indexed.");
    }),
    mk("Analyse again", async () => {
      await api("retry-ai", { hash });
      toast("Queued for analysis");
    }),
  );
  act.append(actions);
  const tech = el("details");
  tech.append(el("summary", "", "Technical details"));
  tech.append(
    facts([
      ["Content hash", a.hash],
      ["Visual hash", a.phash],
      ["Fingerprint", a.fingerprint],
      ["Analysis", a.ai_state + (a.ai_error ? `: ${a.ai_error}` : "")],
      ["Notes", a.warning],
      ...a.history.slice(0, 6).map((h) => [new Date(h.observed * 1000).toLocaleDateString(), `${h.action}: ${h.path}`]),
    ]),
  );
  act.append(tech);
  panel.append(act);
}

/* ---------- settings ---------- */
function renderRoots() {
  const list = $("rootList");
  list.replaceChildren();
  if (!state.roots.length) list.append(el("p", "note", "No folders yet. Add the folders where you keep photos and videos."));
  state.roots.forEach((r, i) => {
    const row = el("div", "root");
    row.append(svg(ICON.folder), el("span", "", r));
    const rm = el("button", "quiet", "Remove");
    rm.type = "button";
    rm.onclick = () => {
      state.roots.splice(i, 1);
      renderRoots();
    };
    row.append(rm);
    list.append(row);
  });
}
async function renderSettings() {
  const cfg = await api("config");
  state.config = cfg;
  state.roots = [...cfg.roots];
  for (const f of $("settingsForm").elements) {
    if (!f.name) continue;
    if (f.type === "checkbox") f.checked = !!cfg[f.name];
    else f.value = cfg[f.name] ?? "";
  }
  renderRoots();
  $("saveNote").textContent = "";
}
async function saveRoots(roots, scan) {
  await api("config", { roots });
  state.config = await api("config");
  if (scan) await api("scan", {});
  toast(scan ? "Folder added. Indexing has started." : "Saved");
  if (WALL_VIEWS.includes(state.view)) await refresh();
}

/* ---------- diagnostics ---------- */
async function renderDiagnostics() {
  const [v, errors] = await Promise.all([api("status"), api("errors")]);
  const s = v.stats;
  const info = $("engineInfo");
  info.replaceChildren();
  const add = (k, val, ok) => {
    const d = el("div");
    d.append(el("dt", "", k), el("dd", ok === undefined ? "" : ok ? "ok" : "bad", val));
    info.append(d);
  };
  add("On-device AI models", v.ai_assets ? "Installed" : "Missing", v.ai_assets);
  add("Video tools", v.video_tools ? "Installed" : "Missing", v.video_tools);
  add("Files on disk", s.files.toLocaleString());
  add("Unique items", s.assets.toLocaleString());
  add("Analysed", `${s.ai_done.toLocaleString()} of ${s.assets.toLocaleString()}`);
  add("Analysis errors", s.ai_errors.toLocaleString(), s.ai_errors === 0);
  const list = $("errorList");
  list.replaceChildren();
  if (!errors.length) list.append(el("p", "note", "None"));
  for (const e of errors) {
    const row = el("div", "err");
    row.append(el("b", "", e.path), el("span", "", e.message));
    list.append(row);
  }
}

/* ---------- folder browser ---------- */
let browseAt = null,
  browseDone = null;
async function browse(onChoose, path) {
  if (onChoose) browseDone = onChoose;
  const v = await api("dirs?path=" + encodeURIComponent(path || ""));
  browseAt = v;
  $("browsePath").textContent = v.path;
  $("dirs").replaceChildren(
    ...v.dirs
      .filter((d) => !filename(d).startsWith("."))
      .map((d) => {
        const b = el("button");
        b.type = "button";
        b.append(svg(ICON.folder), document.createTextNode(filename(d)));
        b.onclick = guard(() => browse(null, d));
        return b;
      }),
  );
  if (!$("dirs").childElementCount) $("dirs").append(el("p", "note", "No folders inside."));
  $("parent").disabled = !v.parent;
  if (!$("browseDialog").open) $("browseDialog").showModal();
}

/* ---------- organize ---------- */
let plan = null;
function planRows(rows, done) {
  const box = $("plan");
  box.replaceChildren();
  for (const r of rows) {
    const d = el("div");
    d.append(el("span", "", filename(r.source)), el("span", done ? (r.ok ? "ok" : "bad") : "", done ? (r.ok ? "done" : "failed") : "to"), el("span", "", done && !r.ok ? r.error : r.destination));
    box.append(d);
  }
}


/* ---------- instant search ---------- */
const pal = { items: [], sel: 0, ctrl: null, q: "" };
function recent() {
  try {
    return JSON.parse(localStorage.getItem("tagsRecent") || "[]");
  } catch {
    return [];
  }
}
function remember(q) {
  if (!q) return;
  try {
    localStorage.setItem("tagsRecent", JSON.stringify([q, ...recent().filter((x) => x !== q)].slice(0, 6)));
  } catch {}
}
function openPalette() {
  const d = $("palette");
  if (!d.open) d.showModal();
  $("pq").value = state.q || "";
  $("pq").select();
  suggest();
}
async function suggest() {
  const q = $("pq").value.trim();
  pal.q = q;
  pal.ctrl?.abort();
  pal.ctrl = new AbortController();
  let data;
  try {
    if (!q) {
      data = { people: [], tags: (await api("tags")).slice(0, 16), events: [], items: [], recent: recent() };
    } else {
      const r = await fetch("/api/suggest?q=" + encodeURIComponent(q), { headers: { "X-Indexer-Token": token }, signal: pal.ctrl.signal });
      data = await r.json();
    }
  } catch {
    return;
  }
  if (pal.q === q) renderPalette(data, q);
}
function renderPalette(d, q) {
  const body = $("pbody");
  body.replaceChildren();
  pal.items = [];
  const add = (node, run) => {
    node.addEventListener("mousemove", () => select(pal.items.findIndex((x) => x.node === node)));
    node.onclick = () => run();
    pal.items.push({ node, run });
    return node;
  };
  const group = (title) => {
    const g = el("div", "palette-group");
    g.append(el("h4", "", title));
    body.append(g);
    return g;
  };
  const go = (fn) => () => {
    remember(q);
    $("palette").close();
    fn().catch((e) => toast(e.message));
  };
  if (d.recent?.length) {
    const g = group("Recent");
    for (const r of d.recent) {
      const b = el("button", "p-row");
      b.append(el("span", "", r));
      g.append(add(b, () => { $("pq").value = r; suggest(); }));
    }
  }
  if (d.people.length) {
    const g = group("People");
    const row = el("div", "p-people");
    for (const p of d.people) {
      const b = el("button", "p-person");
      b.append(image(p.hash, { face: p.face }, ""), el("span", "", p.name));
      row.append(add(b, go(() => filterBy({ person: p.id, label: p.name }))));
    }
    g.append(row);
  }
  if (d.tags.length) {
    const g = group(q ? "Tags" : "Popular tags");
    const row = el("div", "p-tags");
    for (const t of d.tags) {
      const b = tagChip(t.name, t.user ? "user" : "", null, t.count);
      row.append(add(b, go(() => filterBy({ tag: t.name, label: t.name }))));
    }
    g.append(row);
  }
  if (d.events.length) {
    const g = group("Events");
    for (const e of d.events) {
      const tags = e.tags ? e.tags.split("|") : [];
      const title = e.name || titleCase(tags[0]) || "A moment";
      const b = el("button", "p-row");
      const text = el("span");
      text.append(el("b", "", title), el("small", "", `${eventWhen(e.start, e.end) || ""}${e.start ? ", " : ""}${plural(e.count, "item")}`));
      b.append(image(e.hash, {}, ""), text);
      g.append(add(b, go(() => filterBy({ event: e.id, label: title }))));
    }
  }
  if (d.items.length) {
    const g = group("Photos and videos");
    const grid = el("div", "p-grid");
    for (const it of d.items.slice(0, 12)) {
      const b = el("button");
      b.title = filename(it.path);
      b.append(image(it.hash, {}, ""));
      grid.append(add(b, go(() => searchAll(q, it.hash))));
    }
    g.append(grid);
  }
  if (q) {
    const b = el("button", "p-row");
    b.append(el("span", "", `All results for “${q}”`));
    body.append(add(b, go(() => searchAll(q))));
  }
  if (!pal.items.length) body.append(el("div", "palette-empty", q ? "No matches" : "Start typing"));
  select(0);
}
function select(i) {
  if (i < 0 || !pal.items.length) return;
  pal.items[pal.sel]?.node.classList.remove("sel");
  pal.sel = Math.min(i, pal.items.length - 1);
  const n = pal.items[pal.sel].node;
  n.classList.add("sel");
  n.scrollIntoView({ block: "nearest" });
}
async function searchAll(q, openHash) {
  state.q = q;
  state.special = {};
  await show("library", true);
  if (openHash) {
    const i = state.items.findIndex((x) => x.hash === openHash);
    if (i >= 0) await openViewer(i);
  }
}
$("openSearch").onclick = openPalette;
$("pq").addEventListener("input", suggest);
$("pq").addEventListener("keydown", (e) => {
  if (e.key === "ArrowDown") { e.preventDefault(); select(pal.sel + 1); }
  else if (e.key === "ArrowUp") { e.preventDefault(); select(Math.max(0, pal.sel - 1)); }
  else if (e.key === "Enter") {
    e.preventDefault();
    const q = $("pq").value.trim();
    if (e.shiftKey && q) { remember(q); $("palette").close(); searchAll(q).catch((err) => toast(err.message)); }
    else pal.items[pal.sel]?.run();
  }
});
$("palette").addEventListener("click", (e) => {
  if (e.target === $("palette")) $("palette").close();
});
$("shortcut").textContent = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌃T" : "Ctrl K";

/* ---------- appearance ---------- */
const THEMES = [
  ["graphite", "Graphite", ["#111111", "#1f1f1f", "#e8d2a0"]],
  ["ink", "Ink", ["#0b1017", "#17202d", "#e8d2a0"]],
  ["forest", "Forest", ["#0c1310", "#18231e", "#e8d2a0"]],
  ["paper", "Paper", ["#f5f4f0", "#e4e2dc", "#c29a5b"]],
];
function renderThemes() {
  const current = document.documentElement.dataset.theme || "graphite";
  $("themes").replaceChildren(
    ...THEMES.map(([id, name, [bg, raised, accent]]) => {
      const b = el("button", "theme" + (id === current ? " on" : ""));
      b.type = "button";
      const sw = el("span", "swatch");
      sw.style.background = bg;
      for (const c of [raised, accent]) {
        const i = el("i");
        i.style.background = c;
        sw.append(i);
      }
      b.append(sw, document.createTextNode(name));
      b.onclick = () => {
        document.documentElement.dataset.theme = id;
        try {
          localStorage.setItem("tagsTheme", id);
        } catch {}
        renderThemes();
      };
      return b;
    }),
  );
}
window.addEventListener("scroll", () => $("topbar").classList.toggle("scrolled", window.scrollY > 4), { passive: true });

/* ---------- wiring ---------- */
document.querySelectorAll("[data-view]").forEach((b) =>
  b.addEventListener("click", (e) => {
    e.preventDefault();
    show(b.dataset.view).catch((err) => toast(err.message));
  }),
);
document.querySelectorAll("[data-close]").forEach((b) => (b.onclick = () => $(b.dataset.close).close()));
$("sort").onchange = guard(refresh);
$("filters").onchange = guard(refresh);
$("filtersBtn").onclick = () => {
  const f = $("filters");
  f.hidden = !f.hidden;
  $("filtersBtn").setAttribute("aria-expanded", String(!f.hidden));
};
$("clear").onclick = guard(clearAll);
$("scan").onclick = guard(async () => {
  await api("scan", {});
  toast("Scanning your folders");
});
$("pause").onclick = guard(async () => {
  await api("pause", { paused: !state.stats?.worker?.paused });
  await status();
});
$("settingsForm").onsubmit = guard(async (e) => {
  e.preventDefault();
  const body = {};
  for (const f of e.currentTarget.elements) {
    if (!f.name) continue;
    body[f.name] = f.type === "checkbox" ? f.checked : f.type === "number" ? Number(f.value) || 0 : f.value;
  }
  body.roots = state.roots;
  if (body.allow_remote && !state.config.allow_remote && !confirm("A remote service will receive reduced copies of your photos. Allow this?")) return;
  await api("config", body);
  state.config = await api("config");
  $("saveNote").textContent = "Saved. Changes apply right away.";
  toast("Settings saved");
});
$("browse").onclick = guard(() =>
  browse((path) => {
    if (!state.roots.includes(path)) state.roots.push(path);
    renderRoots();
    $("saveNote").textContent = "Save settings to start indexing this folder.";
  }),
);
$("parent").onclick = guard(() => browse(null, browseAt.parent));
$("choose").onclick = guard(async () => {
  $("browseDialog").close();
  if (browseDone) await browseDone(browseAt.path);
});
$("startInstall").onclick = guard(async () => {
  await api("autostart", { action: "install" });
  toast("Tags will open when you log in");
});
$("startRemove").onclick = guard(async () => {
  await api("autostart", { action: "remove" });
  toast("Tags won't open at login");
});
$("retry").onclick = guard(async () => {
  await api("retry-ai", {});
  toast("Failed items queued again");
});
$("stop").onclick = guard(async () => {
  if (!confirm("Quit Tags? Indexing stops until you open it again.")) return;
  await api("stop", {});
  toast("Tags has quit. You can close this tab.");
});
$("clearSelection").onclick = () => {
  state.selected.clear();
  document.querySelectorAll(".tile.selected").forEach((t) => t.classList.remove("selected"));
  updateSelection();
};
$("organize").onclick = () => {
  plan = null;
  $("plan").replaceChildren();
  $("execute").disabled = true;
  $("orgCount").textContent = plural(state.selected.size, "item");
  $("organizeDialog").showModal();
};
$("pickDest").onclick = guard(() =>
  browse((path) => {
    $("organizeForm").elements.destination.value = path;
    plan = null;
    $("execute").disabled = true;
  }),
);
$("organizeForm").onchange = () => {
  plan = null;
  $("execute").disabled = true;
};
$("organizeForm").onsubmit = guard(async (e) => {
  e.preventDefault();
  const f = e.currentTarget.elements;
  const req = {
    hashes: [...state.selected],
    destination: f.destination.value.trim(),
    mode: f.mode.value,
    operation: f.operation.value,
    device_marker: f.device_marker.checked,
    execute: false,
  };
  const r = await api("organize", req);
  plan = req;
  planRows(r.preview, false);
  $("execute").disabled = false;
});
$("execute").onclick = guard(async () => {
  if (!plan) return;
  const verb = plan.operation === "move" ? "Move" : "Copy";
  if (!confirm(`${verb} ${plural(plan.hashes.length, "file")} to ${plan.destination}?`)) return;
  $("execute").disabled = true;
  const r = await api("organize", { ...plan, execute: true });
  planRows(r.results, true);
  const failed = r.results.filter((x) => !x.ok).length;
  toast(failed ? `${failed} couldn't be ${plan.operation === "move" ? "moved" : "copied"}. See the list.` : `${verb === "Move" ? "Moved" : "Copied"} ${plural(r.results.length, "file")}`);
  state.selected.clear();
  updateSelection();
  await refresh();
});
$("closeViewer").onclick = () => $("viewer").close();
$("prevItem").onclick = () => step(-1);
$("nextItem").onclick = () => step(1);
$("viewer").addEventListener("close", () => {
  state.viewerIndex = -1;
  $("stageMedia").replaceChildren();
});
$("stage").addEventListener("click", (e) => {
  if (e.target === $("stage") || e.target === $("stageMedia")) $("viewer").close();
});
document.addEventListener("keydown", (e) => {
  const typingField = ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement?.tagName);
  if ($("viewer").open && !typingField) {
    if (e.key === "ArrowLeft") step(-1);
    if (e.key === "ArrowRight") step(1);
    return;
  }
  // Instant search: Control-T (Mac), Command/Control-K anywhere, or "/" when not typing.
  const k = e.key.toLowerCase();
  const combo = (e.ctrlKey && !e.metaKey && k === "t") || ((e.metaKey || e.ctrlKey) && k === "k");
  if (combo || (e.key === "/" && !typingField && !document.querySelector("dialog[open]"))) {
    e.preventDefault();
    openPalette();
  }
});
new IntersectionObserver((entries) => {
  if (entries.some((x) => x.isIntersecting) && WALL_VIEWS.includes(state.view) && !state.done) loadMore().catch((e) => toast(e.message));
}, { rootMargin: "900px" }).observe($("sentinel"));
let resizeTimer,
  lastWidth = 0;
new ResizeObserver(() => {
  const w = $("wall").clientWidth;
  if (!w || Math.abs(w - lastWidth) < 8) return;
  lastWidth = w;
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => WALL_VIEWS.includes(state.view) && renderWall(false), 120);
}).observe($("wall"));

(async () => {
  try {
    state.config = await api("config");
  } catch (e) {
    toast(e.message);
  }
  await status();
  await show("library");
  setInterval(status, 3000);
})();
