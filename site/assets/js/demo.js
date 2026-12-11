/* The in-browser demo of Tags: library, instant search, viewer and people, over the tags, colours,
   faces and text that Tags itself found in 76 free photos (demo/library.json). */
(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const words = (s) => TagsSearch.words(s);
  const store = {
    get: (k, d) => { try { return JSON.parse(localStorage.getItem(k)) ?? d; } catch { return d; } },
    set: (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
  };
  const isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
  if (!isMac) { $("#shortcut").textContent = "Ctrl K"; $$(".try kbd").forEach((k) => (k.textContent = "Ctrl K")); }

  const COLORS = {
    red: "#e5484d", orange: "#f5a524", yellow: "#f2e14c", green: "#46a758", teal: "#12a594", blue: "#3e63dd",
    purple: "#8e4ec6", pink: "#e93d82", brown: "#8d5a3b", beige: "#d8c3a0", white: "#f4f4f4", gray: "#8b8b8b", black: "#151515",
  };
  const ICON = {
    tag: '<svg viewBox="0 0 24 24"><path d="M3.5 12.2V5a1.5 1.5 0 0 1 1.5-1.5h7.2l8.3 8.3a1.5 1.5 0 0 1 0 2.1l-6.9 6.9a1.5 1.5 0 0 1-2.1 0z"/><circle cx="8.2" cy="8.2" r="1.5"/></svg>',
    clock: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/></svg>',
    text: '<svg viewBox="0 0 24 24"><path d="M5 6.5h14M12 6.5v12"/></svg>',
  };

  let lib, data;
  const state = { view: "library", tags: [], color: null, person: null, query: "", list: [], hits: new Map() };

  fetch("demo/library.json").then((r) => r.json()).then((d) => {
    data = d;
    lib = new TagsSearch.Library(d, store.get("tags-demo-names", {}));
    $("#cAll").textContent = lib.items.length;
    $("#cPeople").textContent = lib.people.length;
    $("#cText").textContent = lib.items.filter((it) => it.text).length;
    $("#cAnimals").textContent = lib.items.filter(isAnimal).length;
    fromHash();
    if (!store.get("tags-demo-seen", false)) { $("#openSearch").classList.add("pulse"); store.set("tags-demo-seen", true); }
  });

  const isAnimal = (it) => it.tags.scene.some((t) => t[0] === "animal photo");
  const allTags = (it) => [...it.tags.ai, ...it.tags.detail, ...it.tags.scene].map((t) => t[0]);
  const personName = (id) => lib.names[id] || "";

  /* ---------- Views ---------- */
  function setView(v) {
    state.view = v;
    $$(".dnav button").forEach((b) => b.classList.toggle("active", b.dataset.view === v));
    $("#vLibrary").hidden = v === "people";
    $("#vPeople").hidden = v !== "people";
    if (v === "people") renderPeople(); else render();
    scrollTo({ top: 0 });
  }
  $$("[data-view]").forEach((b) => b.addEventListener("click", (e) => {
    e.preventDefault();
    state.tags = []; state.color = null; state.person = null; state.query = "";
    setView(b.dataset.view);
  }));

  function currentList() {
    let list = lib.items;
    state.hits = new Map();
    if (state.query) {
      const hits = lib.search(state.query);
      hits.forEach((h) => state.hits.set(h.it.id, h));
      list = hits.map((h) => h.it);
    }
    if (state.view === "text") list = list.filter((it) => it.text);
    if (state.view === "animals") list = list.filter(isAnimal);
    if (state.person != null) list = list.filter((it) => it.faces.some((f) => f.person === state.person));
    for (const t of state.tags) list = list.filter((it) => allTags(it).includes(t));
    if (state.color) list = list.filter((it) => it.colors.includes(state.color));
    return list;
  }

  function render() {
    const list = (state.list = currentList());
    const title = state.query ? `“${state.query}”`
      : state.person != null ? (personName(state.person) || "Someone")
      : state.tags.length ? state.tags[state.tags.length - 1]
      : { library: "Library", text: "Text in pictures", animals: "Animals" }[state.view];
    $("#title").textContent = title;
    const faces = list.filter((it) => it.faces.length).length, texts = list.filter((it) => it.text).length;
    $("#meta").textContent = `${list.length} ${list.length === 1 ? "photo" : "photos"}` + (list.length ? ` · ${faces} with faces · ${texts} with text` : "");

    // Colours present in this list.
    const cc = new Map();
    for (const it of list) for (const c of it.colors) cc.set(c, (cc.get(c) || 0) + 1);
    $("#colorStrip").innerHTML = [...cc].filter(([c]) => COLORS[c] || c === "black and white").sort((a, b) => b[1] - a[1])
      .map(([c, n]) => `<button class="color-dot ${state.color === c ? "on" : ""}" data-c="${esc(c)}" style="--c:${COLORS[c] || "#777"}" title="${esc(c)} · ${n}" aria-label="${esc(c)}, ${n} photos"></button>`).join("");

    // Popular tags in this list.
    const tc = new Map();
    for (const it of list) for (const t of allTags(it)) if (!state.tags.includes(t)) tc.set(t, (tc.get(t) || 0) + 1);
    const top = [...tc].filter(([, n]) => n < list.length || list.length < 3).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, 24);
    $("#tagStrip").innerHTML = top.map(([t, n]) => `<button class="tag" data-tag="${esc(t)}">${esc(t)} <span class="n">${n}</span></button>`).join("");

    // What is filtering the list.
    const act = [];
    if (state.query) act.push(`<span class="tag on">search: ${esc(state.query)}<button class="x" data-clear="query" aria-label="Remove">×</button></span>`);
    if (state.person != null) act.push(`<span class="tag on">${esc(personName(state.person) || "this person")}<button class="x" data-clear="person" aria-label="Remove">×</button></span>`);
    for (const t of state.tags) act.push(`<span class="tag on">${esc(t)}<button class="x" data-clear="tag" data-t="${esc(t)}" aria-label="Remove">×</button></span>`);
    if (state.color) act.push(`<span class="tag on"><i style="width:10px;height:10px;border-radius:50%;background:${COLORS[state.color] || "#777"}"></i>${esc(state.color)}<button class="x" data-clear="color" aria-label="Remove">×</button></span>`);
    $("#active").innerHTML = act.length ? act.join("") + (act.length > 1 ? `<button class="clear" data-clear="all">Clear all</button>` : "") : "";

    layout();
  }

  $("#colorStrip").addEventListener("click", (e) => {
    const b = e.target.closest("[data-c]"); if (!b) return;
    state.color = state.color === b.dataset.c ? null : b.dataset.c; render();
  });
  $("#tagStrip").addEventListener("click", (e) => {
    const b = e.target.closest("[data-tag]"); if (!b) return;
    state.tags.push(b.dataset.tag); render(); scrollTo({ top: 0, behavior: "smooth" });
  });
  $("#active").addEventListener("click", (e) => {
    const b = e.target.closest("[data-clear]"); if (!b) return;
    const k = b.dataset.clear;
    if (k === "query") state.query = "";
    if (k === "person") state.person = null;
    if (k === "tag") state.tags = state.tags.filter((t) => t !== b.dataset.t);
    if (k === "color") state.color = null;
    if (k === "all") { state.query = ""; state.person = null; state.tags = []; state.color = null; }
    if (!state.query) history.replaceState(null, "", location.pathname);
    render();
  });

  /* Justified rows, like the app's photo wall. */
  function layout() {
    const wall = $("#wall"), list = state.list;
    const W = wall.clientWidth, gap = 6, target = W < 600 ? 140 : W < 1100 ? 200 : 230;
    $("#empty").hidden = !!list.length;
    if (!list.length) {
      wall.innerHTML = "";
      $("#empty").innerHTML = `<b>Nothing matches.</b>Every word has to match a tag, a name or text in the photo. Try fewer words.`;
      return;
    }
    const rows = [];
    let row = [], sum = 0;
    for (const it of list) {
      row.push(it); sum += it.w / it.h;
      if (sum * target + gap * (row.length - 1) >= W) { rows.push([row, (W - gap * (row.length - 1)) / sum]); row = []; sum = 0; }
    }
    if (row.length) rows.push([row, Math.min(target, (W - gap * (row.length - 1)) / sum)]);
    let i = 0;
    wall.innerHTML = rows.map(([r, h]) => `<div class="row">${r.map((it) => tileHtml(it, h, i++)).join("")}</div>`).join("");
    $$("img", wall).forEach((img) => { if (img.complete) img.classList.add("ready"); else img.onload = () => img.classList.add("ready"); });
  }
  function tileHtml(it, h, i) {
    const w = (it.w / it.h) * h;
    const top = [...it.tags.ai, ...it.tags.detail].slice(0, 3).map((t) => `<span class="tag">${esc(t[0])}</span>`).join("");
    const why = state.query ? reason(it) : null;
    const whyHtml = why ? `<div class="why"><span class="tag ${why.kind === "text" ? "text" : why.kind === "name" ? "detail" : ""}">${esc(why.label)}</span></div>` : "";
    const ocr = state.view === "text" && it.text ? `<div class="ocr">Read: <b>${esc(it.text.split("\n").slice(0, 4).join(" · "))}</b></div>` : "";
    return `<button class="tile" data-i="${i}" style="width:${w}px;height:${h}px;animation-delay:${Math.min(i, 24) * 22}ms" aria-label="${esc(it.file)}: ${esc(allTags(it).slice(0, 4).join(", "))}">
      <img src="demo/thumbs/${it.id}.jpg" alt="" loading="${i < 12 ? "eager" : "lazy"}" decoding="async" />
      ${whyHtml}${ocr}${ocr ? "" : `<div class="shade">${top}</div>`}</button>`;
  }
  /* The tag, name or line of text that made a photo match the search. */
  function reason(it) {
    const ws = words(state.query);
    const score = (s) => ws.filter((w) => words(s).some((x) => x.startsWith(w))).length;
    for (const f of it.faces) { const n = personName(f.person); if (n && score(n)) return { kind: "name", label: n }; }
    const best = [...allTags(it), ...it.colors].map((t) => [t, score(t)]).filter((x) => x[1]).sort((a, b) => b[1] - a[1])[0];
    if (best) return { kind: "tag", label: best[0] };
    const line = it.text.split("\n").find((l) => score(l));
    return line ? { kind: "text", label: `“${line}”` } : null;
  }
  $("#wall").addEventListener("click", (e) => {
    const t = e.target.closest(".tile"); if (t) openViewer(+t.dataset.i);
  });
  let rz;
  addEventListener("resize", () => { clearTimeout(rz); rz = setTimeout(() => { if (state.view !== "people") layout(); }, 120); });
  addEventListener("scroll", () => $("#topbar").classList.toggle("scrolled", scrollY > 4), { passive: true });

  /* ---------- People ---------- */
  function renderPeople() {
    $("#peopleMeta").textContent = `${lib.people.length} people · faces found and grouped by Tags`;
    $("#peopleGrid").innerHTML = lib.people.map((p) => {
      const photos = new Set(p.faces.map((f) => f.photo)).size;
      return `<div class="person"><button class="face" data-person="${p.id}" aria-label="Show photos"><img src="demo/faces/${p.faces[0].face}" alt="" /></button>
        <input data-name="${p.id}" value="${esc(personName(p.id))}" placeholder="Add a name" aria-label="Name" maxlength="40" />
        <small>${photos} ${photos === 1 ? "photo" : "photos"}</small></div>`;
    }).join("");
  }
  $("#peopleGrid").addEventListener("click", (e) => {
    const b = e.target.closest("[data-person]"); if (!b) return;
    state.person = +b.dataset.person; state.tags = []; state.color = null; state.query = "";
    state.view = "library"; $$(".dnav button").forEach((x) => x.classList.toggle("active", x.dataset.view === "library"));
    $("#vLibrary").hidden = false; $("#vPeople").hidden = true; render();
  });
  const saveName = (inp) => {
    const id = +inp.dataset.name, v = inp.value.trim();
    if (v === personName(id)) return;
    lib.setName(id, v); store.set("tags-demo-names", lib.names);
    if (v) toast(`Named. Now search for “${v}”: press ${isMac ? "⌘K" : "Ctrl K"}`);
  };
  $("#peopleGrid").addEventListener("keydown", (e) => { if (e.key === "Enter" && e.target.matches("[data-name]")) { saveName(e.target); e.target.blur(); } });
  $("#peopleGrid").addEventListener("focusout", (e) => { if (e.target.matches("[data-name]")) saveName(e.target); });

  /* ---------- Viewer ---------- */
  const viewer = $("#viewer");
  let vi = 0;
  function openViewer(i, list) {
    if (list) state.list = list;
    vi = (i + state.list.length) % state.list.length;
    const it = state.list[vi];
    const img = $("#vImg");
    img.style.animation = "none"; img.offsetWidth; img.style.animation = "";
    img.src = `demo/thumbs/${it.id}.jpg`;
    const full = new Image();
    full.onload = () => { if (state.list[vi] === it) { img.src = full.src; placeFaces(it); } };
    full.src = `demo/photos/${it.id}.jpg`;
    img.onload = () => placeFaces(it);
    $("#panel").innerHTML = panelHtml(it);
    $("#panel").scrollTop = 0;
    if (!viewer.open) { viewer.showModal(); $("#stage").focus(); }
    history.replaceState(null, "", `#photo=${it.id}${state.query ? `&q=${encodeURIComponent(state.query)}` : ""}`);
  }
  function placeFaces(it) {
    const img = $("#vImg"), box = $("#vFaces"), stage = $("#stage");
    const r = img.getBoundingClientRect(), s = stage.getBoundingClientRect();
    box.style.inset = "0";
    box.innerHTML = it.faces.map((f) => {
      const [x, y, w, h] = f.box, n = personName(f.person);
      return `<div class="v-face" style="left:${r.left - s.left + x * r.width}px;top:${r.top - s.top + y * r.height}px;width:${w * r.width}px;height:${h * r.height}px">${n ? `<span>${esc(n)}</span>` : ""}</div>`;
    }).join("");
  }
  function highlight(text) {
    const ws = words(state.query);
    if (!ws.length) return esc(text);
    return text.split(/(\s+)/).map((w) => ws.some((q) => words(w).some((x) => x.startsWith(q))) ? `<mark>${esc(w)}</mark>` : esc(w)).join("");
  }
  function panelHtml(it) {
    const chip = (t, cls) => `<button class="tag ${cls}" data-filter="${esc(t[0])}">${esc(t[0])}${t[1] < 1 ? ` <span class="conf">${Math.round(t[1] * 100)}%</span>` : ""}</button>`;
    const groups = [
      ["What's in it", it.tags.ai, ""],
      ["People details", it.tags.detail, "detail"],
      ["Scene", it.tags.scene, "scene"],
    ].filter((g) => g[1].length);
    const faces = it.faces.map((f) => {
      const p = lib.people.find((x) => x.id === f.person);
      const face = p?.faces.find((x) => x.photo === it.id)?.face || p?.faces[0].face;
      return `<button data-person="${f.person}"><img src="demo/faces/${face}" alt="" />${esc(personName(f.person) || "Add a name")}</button>`;
    }).join("");
    return `<h2>${esc(it.file)}</h2>
      <div class="by">Photo by <a href="${esc(it.source)}" target="_blank" rel="noopener">${esc(it.author)}</a> on Unsplash</div>
      <section><h3>Tags</h3>${groups.map(([label, list, cls]) => `<div class="group-label">${label}</div><div class="chips">${list.map((t) => chip(t, cls)).join("")}</div>`).join("")}</section>
      ${it.text ? `<section><h3>Text in the picture <button data-copy-text>Copy text</button></h3><pre class="lines">${highlight(it.text)}</pre><small>Read on the Mac by PP-OCRv6. Search finds it; it isn't added as tags.</small></section>` : ""}
      ${faces ? `<section><h3>People</h3><div class="faces-row">${faces}</div></section>` : ""}
      <section><h3>Colours <span>click to copy</span></h3><div class="swatches">${it.palette.map((c) => `<button style="background:${c}" data-hex="${c}" title="${c}" aria-label="Copy ${c}"></button>`).join("")}</div>
        <div class="chips" style="margin-top:10px">${it.tags.color.map((t) => `<button class="tag dim" data-color="${esc(t[0])}">${esc(t[0])} <span class="conf">${Math.round(t[1] * 100)}%</span></button>`).join("")}</div></section>
      <section><h3>Looks similar</h3><div class="similar">${it.similar.map((id) => `<button data-open="${id}" aria-label="Open"><img src="demo/thumbs/${id}.jpg" alt="" loading="lazy" /></button>`).join("")}</div></section>
      <section><h3>Details</h3><dl class="facts"><dt>Size</dt><dd>${it.w} × ${it.h}</dd><dt>Source</dt><dd><a href="${esc(it.source)}" target="_blank" rel="noopener" style="color:inherit">Unsplash</a> (via picsum.photos)</dd></dl></section>`;
  }
  $("#panel").addEventListener("click", async (e) => {
    const t = e.target.closest("[data-filter]");
    if (t) { viewer.close(); state.tags = [t.dataset.filter]; state.query = ""; state.color = null; state.person = null; setViewKeep("library"); return; }
    const c = e.target.closest("[data-color]");
    if (c) { viewer.close(); state.color = c.dataset.color; state.tags = []; state.query = ""; state.person = null; setViewKeep("library"); return; }
    const h = e.target.closest("[data-hex]");
    if (h) { copy(h.dataset.hex, `Copied ${h.dataset.hex}`); return; }
    if (e.target.closest("[data-copy-text]")) { copy(state.list[vi].text, "Text copied"); return; }
    const o = e.target.closest("[data-open]");
    if (o) { const id = o.dataset.open; const i = state.list.findIndex((x) => x.id === id); if (i >= 0) openViewer(i); else { state.list = lib.items; openViewer(lib.items.findIndex((x) => x.id === id)); } return; }
    const p = e.target.closest("[data-person]");
    if (p) { viewer.close(); setView("people"); setTimeout(() => { const inp = $(`[data-name="${p.dataset.person}"]`); inp?.focus(); inp?.closest(".person")?.scrollIntoView({ block: "center", behavior: "smooth" }); }, 50); }
  });
  function setViewKeep(v) {
    state.view = v; $$(".dnav button").forEach((b) => b.classList.toggle("active", b.dataset.view === v));
    $("#vLibrary").hidden = false; $("#vPeople").hidden = true; render(); scrollTo({ top: 0 });
  }
  $("#vPrev").onclick = () => openViewer(vi - 1);
  $("#vNext").onclick = () => openViewer(vi + 1);
  $("#vClose").onclick = () => viewer.close();
  viewer.addEventListener("close", () => history.replaceState(null, "", state.query ? `#q=${encodeURIComponent(state.query)}` : location.pathname));
  viewer.addEventListener("keydown", (e) => {
    if (e.key === "ArrowLeft") { e.preventDefault(); openViewer(vi - 1); }
    if (e.key === "ArrowRight") { e.preventDefault(); openViewer(vi + 1); }
  });
  addEventListener("resize", () => { if (viewer.open) placeFaces(state.list[vi]); });

  async function copy(text, msg) {
    try { await navigator.clipboard.writeText(text); toast(msg); } catch { toast("Copy isn't allowed here"); }
  }
  let tt;
  function toast(msg) {
    const t = $("#toast"); t.textContent = msg; t.classList.add("show");
    clearTimeout(tt); tt = setTimeout(() => t.classList.remove("show"), 2600);
  }

  /* ---------- Instant search ---------- */
  const palette = $("#palette"), pq = $("#pq"), pBody = $("#pBody");
  const RECENT_MAX = 4;
  const recent = () => store.get("tags-demo-recent", []);
  const saveRecent = (l) => store.set("tags-demo-recent", l.slice(0, RECENT_MAX));
  const remember = (q) => { q = q.trim(); if (q) saveRecent([q, ...recent().filter((x) => x.toLowerCase() !== q.toLowerCase())]); };
  const forget = (q) => { saveRecent(q === undefined ? [] : recent().filter((x) => x !== q)); suggest(); pq.focus(); };
  let sel = 0;

  function openPalette(q = "") {
    $("#openSearch").classList.remove("pulse");
    if (viewer.open) viewer.close();
    pq.value = q; sel = 0;
    if (!palette.open) palette.showModal();
    suggest(); pq.focus(); pq.select();
  }
  $("#openSearch").addEventListener("click", () => openPalette());
  $$(".try[data-q]").forEach((b) => b.addEventListener("click", () => openPalette(b.dataset.q)));
  addEventListener("keydown", (e) => {
    const k = e.key.toLowerCase();
    const typing = e.target.matches("input, textarea") && e.target !== pq;
    if ((e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && (k === "k" || k === "t" || k === "f")) { e.preventDefault(); openPalette(); }
    else if (k === "/" && !typing && !palette.open) { e.preventDefault(); openPalette(); }
  });

  function suggest() {
    const q = pq.value.trim();
    sel = 0;
    if (!q) {
      const r = recent();
      const pop = lib.tagCounts.slice(0, 14);
      pBody.innerHTML = (r.length ? `<div class="palette-group"><h4>Recent <button data-forget-all>Clear</button></h4>${r.map((x) => `<div class="p-recent" data-recent="${esc(x)}"><button class="p-row" data-act="query" data-q="${esc(x)}"><span class="ic">${ICON.clock}</span><span><b>${esc(x)}</b></span></button><button class="p-forget" data-forget="${esc(x)}" aria-label="Forget ${esc(x)}">×</button></div>`).join("")}</div>` : "")
        + `<div class="palette-group"><h4>Popular tags</h4><div class="p-chips">${pop.map(([t, n]) => `<button class="tag dim" data-act="tag" data-q="${esc(t)}">${esc(t)} <span class="n">${n}</span></button>`).join("")}</div></div>`
        + `<div class="palette-group"><h4>Try the text Tags read</h4><div class="p-chips">${["kodak", "flat white", "prazeres", "timex", "willowmoon", "massey"].map((t) => `<button class="tag text" data-act="query" data-q="${t}">${t}</button>`).join("")}</div></div>`;
      paint(); return;
    }
    const s = lib.suggest(q);
    const ws = words(q);
    const mark = (str) => esc(str).replace(new RegExp(`\\b(${ws.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "gi"), "<mark>$1</mark>");
    let html = "";
    if (s.people.length) html += `<div class="palette-group"><h4>People</h4>${s.people.map((p) => `<button class="p-row" data-act="person" data-id="${p.id}"><img class="round" src="demo/faces/${p.faces[0].face}" alt="" /><span><b>${mark(personName(p.id))}</b><small>${p.faces.length} ${p.faces.length === 1 ? "photo" : "photos"}</small></span></button>`).join("")}</div>`;
    if (s.tags.length) html += `<div class="palette-group"><h4>Tags</h4><div class="p-chips">${s.tags.map(([t, n]) => `<button class="tag dim" data-act="tag" data-q="${esc(t)}">${esc(t)} <span class="n">${n}</span></button>`).join("")}</div></div>`;
    if (s.text.length) html += `<div class="palette-group"><h4>Text in pictures</h4>${s.text.map((h) => { const line = h.it.text.split("\n").find((l) => ws.some((w) => words(l).some((x) => x.startsWith(w)))) || h.it.text.split("\n")[0]; return `<button class="p-row" data-act="photo" data-id="${h.it.id}"><img src="demo/thumbs/${h.it.id}.jpg" alt="" /><span><b>${mark(line)}</b><small>${esc(h.it.file)} · read by Tags</small></span></button>`; }).join("")}</div>`;
    if (s.photos.length) html += `<div class="palette-group"><h4>Photos · ${s.total}${s.total > 8 ? ` <button data-act="all">Show all ⇧↵</button>` : ""}</h4>${s.photos.map((h) => `<button class="p-row" data-act="photo" data-id="${h.it.id}"><img src="demo/thumbs/${h.it.id}.jpg" alt="" /><span><b>${esc(h.it.file)}</b><small>${mark([...h.it.tags.ai, ...h.it.tags.detail, ...h.it.tags.scene].map((t) => t[0]).slice(0, 5).join(" · "))}</small></span></button>`).join("")}</div>`;
    pBody.innerHTML = html || `<div class="palette-empty">Nothing for <b>${esc(q)}</b>. Every word has to match a tag, a name or text in a photo.</div>`;
    paint();
  }
  const selectable = () => $$("[data-act]", pBody);
  function paint() {
    const els = selectable();
    els.forEach((el, i) => el.classList.toggle("sel", i === sel));
    $$(".p-recent", pBody).forEach((r) => r.classList.toggle("sel", r.contains(els[sel])));
    els[sel]?.scrollIntoView({ block: "nearest" });
  }
  pq.addEventListener("input", suggest);
  pq.addEventListener("keydown", (e) => {
    const els = selectable();
    if (e.key === "ArrowDown") { e.preventDefault(); sel = Math.min(els.length - 1, sel + 1); paint(); }
    else if (e.key === "ArrowUp") { e.preventDefault(); sel = Math.max(0, sel - 1); paint(); }
    else if (e.key === "Enter") {
      e.preventDefault();
      if (e.shiftKey && pq.value.trim()) return showAll(pq.value.trim());
      if (els[sel]) act(els[sel]); else if (pq.value.trim()) showAll(pq.value.trim());
    } else if (e.key === "Backspace" && e.shiftKey) {
      const r = els[sel]?.closest(".p-recent");
      if (r) { e.preventDefault(); forget(r.dataset.recent); }
    } else if (e.key === "Escape") { e.preventDefault(); palette.close(); }
  });
  pBody.addEventListener("click", (e) => {
    const f = e.target.closest("[data-forget]"); if (f) return forget(f.dataset.forget);
    if (e.target.closest("[data-forget-all]")) return forget();
    const a = e.target.closest("[data-act]"); if (a) act(a);
  });
  palette.addEventListener("click", (e) => { if (e.target === palette) palette.close(); });

  function act(el) {
    const kind = el.dataset.act, typed = pq.value.trim();
    if (kind === "all") return showAll(typed);
    if (kind === "query") { pq.value = el.dataset.q; suggest(); pq.focus(); return; }
    remember(typed || el.dataset.q || "");
    palette.close();
    if (kind === "tag") { state.query = ""; state.tags = [el.dataset.q]; state.person = null; state.color = null; setViewKeep("library"); }
    if (kind === "person") { state.query = ""; state.tags = []; state.color = null; state.person = +el.dataset.id; setViewKeep("library"); }
    if (kind === "photo") {
      state.query = typed; state.tags = []; state.color = null; state.person = null; setViewKeep("library");
      const i = state.list.findIndex((x) => x.id === el.dataset.id);
      openViewer(i >= 0 ? i : 0, i >= 0 ? undefined : lib.items.filter((x) => x.id === el.dataset.id));
    }
  }
  function showAll(q) {
    remember(q); palette.close();
    state.query = q; state.tags = []; state.color = null; state.person = null;
    history.replaceState(null, "", `#q=${encodeURIComponent(q)}`);
    setViewKeep(state.view === "people" ? "library" : state.view);
  }

  /* Deep links: #q=kodak shows results, #photo=274 opens a photo, #search=kodak opens the palette. */
  function fromHash() {
    const p = new URLSearchParams(location.hash.slice(1));
    if (p.get("view")) state.view = p.get("view");
    if (p.get("q")) state.query = p.get("q");
    if (state.view === "people") setView("people"); else setViewKeep(state.view);
    if (p.get("photo")) { const i = state.list.findIndex((x) => x.id === p.get("photo")); if (i >= 0) openViewer(i); else openViewer(0, lib.items.filter((x) => x.id === p.get("photo"))); }
    if (p.has("search")) openPalette(p.get("search") || "");
  }
})();
