"use strict";
/* Tags — local images and videos indexer. Dependency-free UI rendered in the native
   window; requests go to Rust over the private tags:// scheme, never the network. */

const $ = (id) => document.getElementById(id);

/* ---------- native bridge ---------- */
const nativeWaits = new Map();
let nativeSeq = 0;
const hasNative = !!(window.ipc && window.ipc.postMessage);
function native(cmd, extra = {}) {
  if (!hasNative) return Promise.resolve(undefined);
  const id = ++nativeSeq;
  return new Promise((resolve) => {
    nativeWaits.set(id, resolve);
    window.ipc.postMessage(JSON.stringify({ id, cmd, ...extra }));
  });
}
window.__native = (id, value) => {
  const f = nativeWaits.get(id);
  nativeWaits.delete(id);
  if (f) f(value);
};
function post(cmd) {
  if (hasNative) window.ipc.postMessage(JSON.stringify({ cmd }));
}
/* ---------- platform ---------- */
const MAC = /Mac|iPhone|iPad/.test(navigator.platform);
const WIN = /Win/.test(navigator.platform);
/** Shortcuts and words for this system: ⌘ and "this Mac" on a Mac; Ctrl and "this computer"
    on Windows and Linux, where Windows calls the Trash the Recycle Bin. */
function L(s) {
  if (MAC || s == null) return s;
  s = String(s)
    .replace(/⌘-click/g, "Ctrl+click")
    .replace(/⌘-scroll/g, "Ctrl+scroll")
    .replace(/⇧⌘/g, "Ctrl+Shift+")
    .replace(/⌘⌫/g, "Delete")
    .replace(/⌘/g, "Ctrl+")
    .replace(/⇧/g, "Shift+")
    .replace(/this Mac/g, "this computer")
    .replace(/your Mac/g, "your computer");
  return WIN ? s.replace(/\bthe Trash\b/g, "the Recycle Bin").replace(/\bto Trash\b/g, "to Recycle Bin") : s;
}
// The page's own words before any library content arrives.
if (!MAC) {
  for (const e of document.querySelectorAll("[title]")) e.title = L(e.title);
  for (const e of document.querySelectorAll("[aria-label]")) e.setAttribute("aria-label", L(e.getAttribute("aria-label")));
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let n; (n = w.nextNode()); ) if (/[⌘⇧]|this Mac|your Mac|Trash/.test(n.nodeValue)) n.nodeValue = L(n.nodeValue);
}
// Drag the window from the title areas; double-click zooms, as in any Mac app. Windows and
// Linux keep their own title bar.
document.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || !MAC) return;
  const zone = e.target.closest("[data-drag]");
  if (!zone || e.target.closest("button, input, select, a, kbd, label, [data-nodrag]")) return;
  if (e.detail === 2) post("zoom");
  else post("drag");
});
if (hasNative) document.documentElement.classList.add("native");
if (/Mac/.test(navigator.platform)) document.documentElement.classList.add("mac");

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
/* ---------- Escape ---------- */
// The app's web view does not always turn Escape into a dialog "cancel", so the page does it:
// Escape cancels the topmost open dialog, which keeps each dialog's own cancel rules (the
// viewer zooms out first, the editor asks about unsaved edits).
const dialogStack = [];
{
  const show = HTMLDialogElement.prototype.showModal;
  HTMLDialogElement.prototype.showModal = function () {
    show.call(this);
    const i = dialogStack.indexOf(this);
    if (i >= 0) dialogStack.splice(i, 1);
    dialogStack.push(this);
  };
}
document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || e.defaultPrevented || e.isComposing) return;
  for (let i = dialogStack.length - 1; i >= 0; i--) if (!dialogStack[i].open) dialogStack.splice(i, 1);
  const d = dialogStack[dialogStack.length - 1];
  if (!d) return;
  e.preventDefault();
  if (d.dispatchEvent(new Event("cancel", { cancelable: true }))) d.close();
});

/* ---------- context menu ---------- */
/** A right-click menu at the pointer. Items: { label, run, key, icon (svg paths), danger,
    disabled } or "-" for a divider. Closes on a click elsewhere, Escape or scrolling. */
let menuOpen = null;
function contextMenu(e, items) {
  e.preventDefault();
  e.stopPropagation();
  closeMenu();
  const m = el("div", "ctx-menu");
  m.setAttribute("role", "menu");
  let sep = false;
  for (const it of items) {
    if (it === "-") {
      sep = m.childElementCount > 0;
      continue;
    }
    if (!it || it.hidden) continue;
    if (sep) m.append(el("div", "ctx-sep"));
    sep = false;
    const b = el("button", "ctx-item" + (it.danger ? " danger" : ""));
    b.type = "button";
    b.setAttribute("role", "menuitem");
    b.disabled = !!it.disabled;
    b.append(it.icon ? svg(it.icon) : el("i"), el("span", "", L(it.label)), el("kbd", "", L(it.key || "")));
    b.onclick = (ev) => {
      ev.stopPropagation();
      closeMenu();
      guard(it.run)();
    };
    m.append(b);
  }
  // Inside an open dialog the menu has to live in it, or the dialog would cover it.
  (e.target.closest?.("dialog[open]") || document.body).append(m);
  const r = m.getBoundingClientRect();
  m.style.left = Math.max(6, Math.min(e.clientX, innerWidth - r.width - 6)) + "px";
  m.style.top = Math.max(6, Math.min(e.clientY, innerHeight - r.height - 6)) + "px";
  m.classList.add("in");
  const close = (ev) => {
    if (ev.type === "keydown") {
      const btns = [...m.querySelectorAll(".ctx-item:not(:disabled)")];
      const i = btns.indexOf(document.activeElement);
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        ev.preventDefault();
        btns[(i + (ev.key === "ArrowDown" ? 1 : -1) + btns.length) % btns.length]?.focus();
        return;
      }
      if (ev.key !== "Escape") return;
      ev.preventDefault();
      ev.stopPropagation();
    } else if (m.contains(ev.target)) return;
    closeMenu();
  };
  menuOpen = { m, close };
  for (const t of ["pointerdown", "wheel", "keydown"]) addEventListener(t, close, true);
  addEventListener("blur", close);
  addEventListener("resize", close);
}
function closeMenu() {
  if (!menuOpen) return;
  const { m, close } = menuOpen;
  menuOpen = null;
  for (const t of ["pointerdown", "wheel", "keydown"]) removeEventListener(t, close, true);
  removeEventListener("blur", close);
  removeEventListener("resize", close);
  m.remove();
}
/** Copy a picture to the clipboard: an item's file (hash) or picture bytes (PNG). */
async function copyPicture({ hash, png }) {
  const r = await fetch("/api/edit/copy?" + new URLSearchParams(hash ? { hash } : {}), { method: "POST", body: png || new ArrayBuffer(0) });
  const v = await r.json().catch(() => ({}));
  if (!r.ok) throw Error(v.error || "Couldn't copy the picture.");
  toast(`Picture copied, ${v.width.toLocaleString()} × ${v.height.toLocaleString()}`);
}
const MI = {
  copy: '<rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  save: '<path d="M12 4v11m0 0-4-4m4 4 4-4"/><path d="M5 16v2a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-2"/>',
  saveas: '<path d="M14 4H7a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9z"/><path d="M14 4v5h5M9 14h6"/>',
  undo: '<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>',
  redo: '<path d="m15 14 5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/>',
  compare: '<path d="M12 3v18"/><rect x="3.5" y="5" width="17" height="14" rx="2.5"/>',
  zin: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.4-4.4M11 8v6M8 11h6"/>',
  zout: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.4-4.4M8 11h6"/>',
  fit: '<path d="M4 9V5h4M20 9V5h-4M4 15v4h4M20 15v4h-4"/>',
  rotl: '<path d="M4 4v5h5"/><path d="M4.6 9A8 8 0 1 1 6 16.5"/>',
  rotr: '<path d="M20 4v5h-5"/><path d="M19.4 9A8 8 0 1 0 18 16.5"/>',
  flip: '<path d="M12 3v18M8 7 3 12l5 5zM16 7l5 5-5 5z"/>',
  auto: '<path d="m12 3 1.8 4.7L18.5 9l-4.7 1.8L12 15.5l-1.8-4.7L5.5 9l4.7-1.3z"/><path d="M18 15l.8 2.2L21 18l-2.2.8L18 21l-.8-2.2L15 18l2.2-.8z"/>',
  enhance: '<path d="M4 20 20 4M14 4h6v6"/><path d="M5 8V5h3M16 19h3v-3"/>',
  cutout: '<circle cx="12" cy="8" r="3.5"/><path d="M5 20c.8-3.6 3.6-6 7-6s6.2 2.4 7 6"/><path d="M3 3h3M18 3h3M3 21h3M18 21h3" stroke-dasharray="1 2"/>',
  reset: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9"/><path d="M4.5 4.5V9H9"/>',
  finder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.2h7a2 2 0 0 1 2 2v7.8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  path: '<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>',
  edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
  trash: '<path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/>',
};
let toastTimer;
/** A short message at the bottom; `action` adds a button such as Undo. */
function toast(message, action) {
  message = L(message);
  const t = $("toast");
  // Modal dialogs sit in the top layer above the page: show the toast inside the open one.
  const top = [...document.querySelectorAll("dialog[open]")].pop() || document.body;
  if (t.parentElement !== top) top.append(t);
  t.replaceChildren(el("span", "", String(message)));
  if (action) {
    const b = el("button", "toast-action", action.label);
    b.type = "button";
    b.onclick = guard(async () => {
      t.hidden = true;
      $("selectionBar").style.visibility = "";
      await action.run();
    });
    t.append(b);
  }
  t.hidden = false;
  $("selectionBar").style.visibility = "hidden";
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    t.hidden = true;
    $("selectionBar").style.visibility = "";
  }, action ? 7000 : 3800);
}
/** Toast for an edit that can be taken back. */
const undoable = (message) => toast(message, { label: "Undo", run: undo });
let lastUndo = 0;
/** ⌘Z: text undo while typing, otherwise take back the latest library edit. */
async function undo() {
  const f = document.activeElement;
  if (f && (f.tagName === "TEXTAREA" || (f.tagName === "INPUT" && f.type !== "checkbox"))) {
    document.execCommand("undo");
    return;
  }
  if (Date.now() - lastUndo < 350) return; // the menu and the key handler can both fire
  lastUndo = Date.now();
  const r = await api("undo", {});
  if (!r.label) return toast("Nothing to undo");
  toast(r.next ? `Undid ${r.label}. ⌘Z undoes more.` : `Undid ${r.label}`);
  await afterEdit();
}
/** Re-read whatever is on screen after tags or people changed. */
async function afterEdit() {
  state.people = null;
  tiles.clear();
  const jobs = [loadTagStrip().catch(() => {})];
  if (state.view === "people") jobs.push(renderPeople());
  else if (WALL_VIEWS.includes(state.view)) jobs.push(refreshLive());
  if ($("viewer").open) {
    const h = state.items[state.viewerIndex]?.hash;
    if (h) jobs.push(renderPanel(h));
  }
  if ($("tagEditor").open) jobs.push(renderTagEditor());
  await Promise.all(jobs);
}
/* In-app confirmation sheet (system confirm() is not available in the app window). */
function ask(title, body, yes = "OK", danger = false) {
  return new Promise((resolve) => {
    const d = $("ask");
    $("askTitle").textContent = L(title);
    $("askBody").textContent = L(body || "");
    $("askYes").textContent = L(yes);
    $("askYes").className = danger ? "danger-fill" : "primary";
    const done = (v) => {
      d.close();
      resolve(v);
    };
    $("askYes").onclick = () => done(true);
    $("askNo").onclick = () => done(false);
    d.oncancel = (e) => {
      e.preventDefault();
      done(false);
    };
    d.showModal();
    $("askYes").focus();
  });
}
/* Folder choice: the system panel in the app; the built-in browser otherwise. */
async function pickFolder(title = "Choose a folder") {
  if (hasNative) return (await native("pick-folder", { title })) || null;
  return new Promise((resolve) => browse(resolve));
}
async function addFolder() {
  const path = await pickFolder("Add a folder to your library");
  if (!path) return;
  const cfg = state.config || (await api("config"));
  if (cfg.roots.includes(path)) return toast("That folder is already in your library");
  await saveRoots([...cfg.roots, path], true);
  if (state.view === "settings") await renderSettings();
  openQueue();
}
async function api(path, data) {
  const opts = { headers: {} };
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
    throw Error("Tags isn't responding.");
  }
  if (!r.ok) throw Error(v.error || "Something went wrong.");
  return v;
}
const guard = (fn) => (...a) => Promise.resolve(fn(...a)).catch((e) => toast(e.message));
function previewUrl(hash, extra = {}) {
  return "/api/preview?" + new URLSearchParams({ hash, ...extra });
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

/** A row of colour swatches above the tags: click one to show pictures with that colour. */
async function loadColorStrip() {
  const colours = await api("colors").catch(() => []);
  const strip = $("colorStrip");
  strip.replaceChildren();
  const order = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink", "brown", "beige", "white", "gray", "black", "black and white", "colorful"];
  colours.sort((a, b) => order.indexOf(a.name) - order.indexOf(b.name));
  for (const c of colours) {
    const on = state.special.tag === c.name;
    const b = el("button", "color-dot" + (on ? " on" : ""));
    b.type = "button";
    b.title = `${titleCase(c.name)}: ${plural(c.count, "item")}`;
    b.setAttribute("aria-label", b.title);
    b.dataset.c = c.name;
    if (!["black and white", "colorful"].includes(c.name)) b.style.setProperty("--c", c.name);
    b.onclick = guard(async () => {
      state.special = on ? {} : { tag: c.name, label: c.name };
      renderActiveFilters();
      loadTagStrip();
      await refresh();
    });
    strip.append(b);
  }
}

/* ---------- external drives ---------- */
const DRIVE_SVG = '<rect x="7" y="9" width="10" height="12" rx="2"/><path d="M9 9V3.5h6V9M10.5 6h.01M13.5 6h.01"/>';
function showDriveOffer(o) {
  const box = $("driveOffer");
  if (!o) {
    box.hidden = true;
    box.dataset.id = "";
    return;
  }
  if (box.dataset.id === o.id && !box.hidden) return;
  box.dataset.id = o.id;
  box.dataset.name = o.name;
  $("driveOfferTitle").textContent = `“${o.name}” is plugged in`;
  const n = o.found || 0;
  const on = o.total ? ` on this ${size(o.total)} drive` : "";
  $("driveOfferNote").textContent = n
    ? `${o.complete ? "" : "At least "}${n.toLocaleString()} ${n === 1 ? "photo or video" : "photos and videos"}${on}. Add ${n === 1 ? "it" : "them"} to your library? They stay searchable after you unplug it.`
    : `No photos or videos found${o.complete ? "" : " yet"}${on}. Index it anyway?`;
  box.hidden = false;
}
const decideDrive = (decision) =>
  guard(async () => {
    const box = $("driveOffer");
    const id = box.dataset.id;
    box.hidden = true;
    await api("drives/decide", { id, decision });
    if (decision === "yes") toast(`Adding “${box.dataset.name}” to your library`);
    else if (decision === "no") toast(`Tags won't ask about “${box.dataset.name}” again. Change it in Settings › Library.`);
    box.dataset.id = "";
    if (!$("settings").hidden) renderDrives();
    status();
  });
$("driveYes").onclick = decideDrive("yes");
$("driveLater").onclick = decideDrive("later");
$("driveNo").onclick = decideDrive("no");

async function renderDrives() {
  const list = await api("drives").catch(() => []);
  $("driveRow").hidden = !list.length;
  $("driveList").replaceChildren(
    ...list.map((d) => {
      const row = el("div", "drive-item" + (d.connected ? "" : " offline"));
      const ico = el("span", "drive-ico");
      ico.append(svg(DRIVE_SVG));
      const what =
        d.decision === "yes" ? (d.items ? `${plural(d.items, "item")} in your library` : "Indexed") : d.decision === "no" ? "Not indexed" : "Not asked yet";
      const when = d.connected ? "plugged in" : `last seen ${fmtDay.format(new Date(d.last_seen * 1000))}`;
      const rt = el("span", "rt");
      rt.append(el("b", "", d.name), el("small", "", `${what} · ${when}${d.total ? ` · ${size(d.total)}` : ""}`));
      const acts = el("span", "acts");
      const btn = (label, fn, cls = "") => {
        const b = el("button", cls, label);
        b.type = "button";
        b.onclick = guard(async () => {
          await fn();
          await renderDrives();
          status();
        });
        acts.append(b);
      };
      if (d.decision === "yes") btn("Stop indexing", () => api("drives/decide", { id: d.id, decision: "no" }));
      else btn("Index", () => api("drives/decide", { id: d.id, decision: "yes" }), "primary");
      if (d.items)
        btn("Remove from library", async () => {
          const r = await api("drives/remove", { id: d.id });
          toast(`${plural(r.removed, "file")} from “${d.name}” taken out of your library. The drive is untouched.`);
        });
      row.append(ico, rt, acts);
      return row;
    }),
  );
}

/* ---------- status & engine ---------- */
// Stages after tagging: title, the thing counted (one, many), and a line when there's no count.
const EXTRA_PHASES = {
  "reading text": ["Reading text", "picture", "pictures", "Reading the words in pictures"],
  "describing photos": ["Describing photos", "photo", "photos", "Writing descriptions"],
  "listening to videos": ["Listening to videos", "video", "videos", "Writing down what's said"],
  "learning your tags": ["Learning your tags", "", "", "From the photos you tagged"],
  "checking for hidden content": ["Checking for hidden content", "item", "items", "Reads each file once, newest first"],
};
// The "N left" line glides to each new count instead of jumping once a poll.
const engineCount = { key: "", shown: null, target: null, from: 0, start: 0, fmt: null, raf: 0 };
function tweenCount(key, n, fmt) {
  const e = engineCount;
  e.fmt = fmt;
  // A new stage starts from its own count.
  if (e.key !== key || e.shown === null || e.target === null || Math.abs(n - e.shown) > 5000) {
    cancelAnimationFrame(e.raf);
    e.key = key;
    e.shown = e.target = n;
    $("phaseDetail").textContent = fmt(n);
    return;
  }
  if (n === e.target) return;
  e.from = e.shown;
  e.target = n;
  e.start = performance.now();
  cancelAnimationFrame(e.raf);
  const step = (t) => {
    if (e.target === null) return;
    const k = Math.min(1, (t - e.start) / 900);
    const v = Math.round(e.from + (e.target - e.from) * (1 - (1 - k) ** 3));
    if (v !== e.shown) {
      e.shown = v;
      $("phaseDetail").textContent = e.fmt(v);
    }
    if (k < 1) e.raf = requestAnimationFrame(step);
  };
  e.raf = requestAnimationFrame(step);
}
function setRing(p) {
  const off = (94.25 * (1 - Math.max(0, Math.min(1, p)))).toFixed(2);
  if ($("ringFill").style.strokeDashoffset !== off) $("ringFill").style.strokeDashoffset = off;
}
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
  state.meaningOn = !!v.meaning;
  document.body.classList.toggle("meaning-on", state.meaningOn);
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
  const queued = s.queued || 0;
  const analysed = s.ai_done + s.ai_errors;
  // One ring for the whole job: reading a file is a quarter of its work, tagging the rest,
  // so the ring only moves forward as files are read and then tagged.
  const known = total + queued;
  const overall = !known ? 1 : v.ai_assets ? (0.25 * total + 0.75 * analysed) / known : total / known;
  const left = typeof v.left === "number" ? v.left : null;
  let title = "Up to date",
    detail = total ? `${plural(total, "item")} indexed` : "No folders yet",
    count = null,
    progress = 1,
    busy = false,
    stage = "";
  const extra = EXTRA_PHASES[phase];
  if (w.paused) {
    title = "Paused";
    detail = queued ? `${queued.toLocaleString()} files waiting` : "Indexing is on hold";
    progress = overall;
  } else if (phase === "discovering") {
    title = "Finding files";
    detail = w.path ? filename(w.path) : "Looking through your folders";
    busy = true;
    stage = "discover";
    progress = overall;
  } else if (phase === "indexing" || (queued > 0 && phase !== "waiting for resources")) {
    title = "Reading files";
    count = [queued, "file", "files"];
    busy = true;
    stage = "index";
    progress = overall;
  } else if (phase === "AI tagging" || (v.ai_assets && s.ai_pending > 0 && phase !== "idle" && phase !== "waiting for resources")) {
    title = "Tagging";
    count = [s.ai_pending, "item", "items"];
    busy = true;
    stage = "ai";
    progress = overall;
  } else if (extra) {
    title = extra[0];
    detail = extra[3];
    busy = true;
    stage = "more";
    if (left !== null && extra[1]) {
      count = [left, extra[1], extra[2]];
      const of = phase === "listening to videos" ? s.videos : s.images;
      progress = of ? 1 - Math.min(left, of) / of : 1;
    }
  } else if (phase === "waiting for resources") {
    title = "Waiting";
    detail = "Your computer is busy";
    progress = state.ringAt ?? overall; // the ring stays where the work stopped
    stage = state.stage || ""; // the step bars stay where the work stopped
  } else if (phase === "restarting") {
    title = "Restarting";
    detail = "After a problem, see Diagnostics";
    progress = overall;
  } else if (phase.startsWith("worker stopped")) {
    title = "Stopped";
    detail = phase.replace("worker stopped: ", "");
    progress = 0;
  } else if (!v.ai_assets && total) {
    detail = `${plural(total, "item")}, AI models not installed`;
  }
  // Brief gaps between stages don't flash "Up to date": it waits for a second quiet poll.
  if (!busy && title === "Up to date" && state.busy && !state.quietOnce) {
    state.quietOnce = true;
    return;
  }
  state.quietOnce = false;
  const order = ["discover", "index", "ai", "more"];
  document.querySelectorAll("#engineSteps i").forEach((i) => {
    const k = order.indexOf(i.dataset.step);
    const cls = !stage ? (busy ? "" : "done") : k < order.indexOf(stage) ? "done" : k === order.indexOf(stage) ? "now" : "";
    if (i.className !== cls) i.className = cls;
  });
  state.busy = busy;
  if (busy) state.stage = stage;
  else if (title === "Up to date") state.stage = "";
  const away = busy && w.away && !w.paused ? ", faster while you're away" : "";
  if (v.data_dir && $("dataDir")) $("dataDir").textContent = v.data_dir;
  if (v.version && $("appVersion")) $("appVersion").textContent = v.version;
  if (v.update) showUpdate(v.update);
  showDriveOffer(v.drive_offer);
  if ($("phase").textContent !== title) $("phase").textContent = title;
  if (count) tweenCount(title, count[0], (n) => `${n.toLocaleString()} ${n === 1 ? count[1] : count[2]} left${away}`);
  else {
    engineCount.target = null;
    $("phaseDetail").textContent = detail + away;
  }
  $("engine").classList.toggle("busy", busy);
  $("engine").classList.toggle("waiting", title === "Waiting");
  $("engine").classList.toggle("spin", stage === "discover" || (stage === "more" && left === null));
  setRing(progress);
  state.ringAt = progress;
  if (state.pausedShown !== !!w.paused) {
    state.pausedShown = !!w.paused;
    $("pause").innerHTML = w.paused ? '<svg viewBox="0 0 24 24"><path d="M8 5.5v13l10-6.5z"/></svg>' : '<svg viewBox="0 0 24 24"><path d="M9 6v12M15 6v12"/></svg>';
    $("pause").title = w.paused ? "Resume indexing" : "Pause indexing";
    $("pause").setAttribute("aria-label", $("pause").title);
  }

  const changedAssets = state.lastAssets !== -1 && state.lastAssets !== s.assets;
  const changedTags = state.lastDone !== -1 && state.lastDone !== s.ai_done;
  state.lastAssets = s.assets;
  state.lastDone = s.ai_done;
  if (changedAssets) state.liveDirty = true;
  if (WALL_VIEWS.includes(state.view) && !$("viewer").open) {
    // New items slot into the wall in place: tiles are reused, so nothing flickers. While
    // files pour in, the wall catches up every few seconds, and never under a scrolling hand.
    const now = Date.now();
    const due = now - (state.liveAt || 0) > 4000 && now - (state.scrollAt || 0) > 1200;
    if (((state.liveDirty && due) || (state.items.length === 0 && total > 0)) && !state.selected.size) {
      state.liveDirty = false;
      state.liveAt = now;
      await refreshLive();
    } else if (changedTags && now - (state.stripAt || 0) > 5000) {
      state.stripAt = now;
      loadTagStrip();
    }
    updateSubtitle();
  } else if (changedAssets && state.view === "people") {
    state.people = null;
  }
}
async function refreshLive() {
  if (state.loading || filtersActive()) return;
  const want = Math.min(Math.max(PAGE, state.items.length), 600);
  const id = ++state.seq;
  state.loading = true;
  try {
    const rows = await api("search", { ...filterBody(), offset: 0, limit: want });
    if (id !== state.seq) return;
    state.items = rows;
    state.offset = rows.length;
    state.done = rows.length < want;
    renderWall(false);
  } finally {
    if (id === state.seq) state.loading = false;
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
    let rows;
    if (state.q && state.meaning) {
      const b = filterBody();
      const r = await api("meaning", { q: state.q, kind: b.kind, offset: b.offset, limit: PAGE });
      rows = r.items;
      state.meaningTotal = r.total;
      state.meaningNear = r.near;
    } else {
      rows = await api("search", filterBody());
      // Nothing has every word: offer what the words mean instead, when that's turned on.
      if (reset && !rows.length && state.q && state.meaningOn && state.meaning === undefined && !state.special.label && !/\bhidden:/i.test(state.q)) {
        state.meaning = true;
        renderActiveFilters();
        state.loading = false;
        return loadMore(true);
      }
    }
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
  const byDate = ["newest", "oldest"].includes($("sort").value) && !(state.q && state.meaning);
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
const tiles = new Map(); // hash -> element, so re-renders keep loaded images in place
function tile(it, w, h, index) {
  const key = it.focus ? `${it.hash}@${state.special.person}` : it.hash;
  const open = (e) => {
    // ⌘-click or ⇧-click selects, like Finder; a plain click opens.
    if (e && (e.metaKey || e.ctrlKey || e.shiftKey)) return toggleSelect(it.hash, tiles.get(key));
    if (state.selected.size && e) return toggleSelect(it.hash, tiles.get(key));
    openViewer(index);
  };
  const cached = tiles.get(key);
  if (cached) {
    cached.style.width = w + "px";
    cached.style.height = h + "px";
    cached.onclick = open;
    cached.oncontextmenu = (e) => tileMenu(e, it, index, cached);
    cached.classList.toggle("selected", state.selected.has(it.hash));
    return cached;
  }
  const t = el("div", "tile");
  if (tiles.size > 4000) tiles.clear();
  tiles.set(key, t);
  t.style.width = w + "px";
  t.style.height = h + "px";
  t.tabIndex = 0;
  t.setAttribute("role", "button");
  t.setAttribute("aria-label", filename(it.path));
  t.dataset.hash = it.hash;
  t.classList.toggle("selected", state.selected.has(it.hash));
  t.append(image(it.hash, {}, it.caption || filename(it.path)));
  // In a person's photos, ring them and dim everyone else when the picture has several faces.
  if (it.focus && it.faces > 1 && it.kind !== "video") t.append(spotlight(it.focus, w, h));
  t.onclick = open;
  t.oncontextmenu = (e) => tileMenu(e, it, index, t);
  t.onkeydown = (e) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      t.onclick();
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
/** Right-click on a grid picture: actions for it, or for the selection it belongs to. */
function tileMenu(e, it, index, t) {
  const mac = /Mac/.test(navigator.platform);
  const n = state.selected.size;
  if (n > 1 && state.selected.has(it.hash)) {
    return contextMenu(e, [
      { label: `Edit tags of ${plural(n, "item")}…`, icon: MI.edit, run: () => $("editTags").click() },
      { label: `Organize ${plural(n, "item")}…`, icon: MI.finder, run: () => $("organize").click() },
      { label: "Make a video from these…", icon: MI.edit, run: () => $("makeVideo").click() },
      "-",
      { label: "Clear selection", icon: MI.reset, key: "Esc", run: () => $("clearSelection").click() },
      "-",
      { label: `Move ${plural(n, "item")} to Trash…`, icon: MI.trash, key: "⌘⌫", danger: true, run: () => $("trashSelected").click() },
    ]);
  }
  const pic = it.kind !== "video";
  contextMenu(e, [
    { label: "Open", icon: MI.fit, key: "↩", run: () => openViewer(index) },
    { label: "Edit a copy…", icon: MI.edit, hidden: !it.path, run: () => (pic ? openEditor({ hash: it.hash, path: it.path, width: it.width, height: it.height }) : openVideoEditor([it])) },
    { label: "Copy picture", icon: MI.copy, hidden: !pic || !it.path, run: () => copyPicture({ hash: it.hash }) },
    "-",
    { label: state.selected.has(it.hash) ? "Deselect" : "Select", icon: MI.compare, key: "⌘-click", run: () => toggleSelect(it.hash, t) },
    { label: mac ? "Show in Finder" : "Show in folder", icon: MI.finder, hidden: !it.path, run: () => api("reveal", { path: it.path }) },
    { label: "Copy file path", icon: MI.path, hidden: !it.path, run: async () => (await copyText(it.path), toast("Path copied")) },
    "-",
    {
      label: "Move to Trash…", icon: MI.trash, danger: true, hidden: !it.path, run: async () => {
        if (await trashItems({ hashes: [it.hash] })) await afterTrash([it.hash], false);
      },
    },
  ]);
}
// The web view's own menu (Download Image, Open in New Window…) has no place in the app;
// it stays only where it helps: text fields and selected text.
document.addEventListener("contextmenu", (e) => {
  if (e.defaultPrevented || e.target.closest?.("input, textarea, [contenteditable]") || String(getSelection())) return;
  e.preventDefault();
});
/* ---------- tag editing ---------- */
let vocabulary = null;
async function loadVocabulary() {
  if (vocabulary) return vocabulary;
  vocabulary = await api("tags/vocabulary").catch(() => []);
  $("tagVocabulary").replaceChildren(...vocabulary.map((v) => Object.assign(document.createElement("option"), { value: v })));
  return vocabulary;
}
const editing = { hashes: [] };
/** Tag editor for one or many pictures: remove a tag from all, add one to all. */
async function openTagEditor(hashes) {
  editing.hashes = [...hashes];
  loadVocabulary();
  await renderTagEditor();
  if (!$("tagEditor").open) $("tagEditor").showModal();
  $("tagEditorInput").value = "";
  $("tagEditorInput").focus();
}
async function renderTagEditor() {
  const n = editing.hashes.length;
  if (!n) return;
  const r = await api("tags/common?hashes=" + editing.hashes.join(","));
  $("tagEditorTitle").textContent = n === 1 ? "Edit tags" : `Edit tags on ${n} items`;
  $("tagEditorNote").textContent = n === 1 ? "Remove a wrong tag or add your own. Removed tags stay removed, even after analysing again." : "Changes apply to every selected item. Removed tags stay removed, even after analysing again.";
  const list = $("tagEditorList");
  list.replaceChildren();
  const kinds = { ai: "Found by AI", user: "Yours", learned: "Learned from yours", color: "Colour", format: "File type", "event-inferred": "From the event" };
  for (const t of r.tags) {
    const row = el("div", "tag-edit");
    const name = el("span", "tag-edit-name", t.name);
    const meta = el("span", "tag-edit-meta", [kinds[t.source] || "", n > 1 ? `${t.count} of ${n}` : ""].filter(Boolean).join(" · "));
    const btns = el("span", "tag-edit-btns");
    if (n > 1 && t.count < n) {
      const all = el("button", "quiet", "Add to all");
      all.type = "button";
      all.onclick = guard(() => editTags({ add: [t.name] }));
      btns.append(all);
    }
    const rm = el("button", "quiet danger-text", n > 1 ? "Remove from all" : "Remove");
    rm.type = "button";
    rm.onclick = guard(() => editTags({ remove: [t.name] }));
    btns.append(rm);
    row.append(name, meta, btns);
    list.append(row);
  }
  if (!r.tags.length) list.append(el("p", "note", "No tags yet."));
  // Quick picks: common tags people use, not already on everything.
  const have = new Set(r.tags.filter((t) => t.count === n).map((t) => t.name));
  const picks = (state.tagCounts || []).map((t) => t.name).filter((x) => !have.has(x)).slice(0, 10);
  $("tagEditorSuggest").replaceChildren(...picks.map((x) => tagChip("+ " + x, "suggest", () => editTags({ add: [x] }))));
}
async function editTags({ add = [], remove = [] }, hashes = editing.hashes) {
  const r = await api("tags/edit", { hashes, add, remove });
  const what = add.length ? `Added “${add[0]}”` : `Removed “${remove[0]}”`;
  undoable(hashes.length > 1 ? `${what} on ${plural(r.items, "item")}` : what);
  await afterEdit();
}
$("tagEditorAdd").onsubmit = guard(async (e) => {
  e.preventDefault();
  const names = $("tagEditorInput").value.split(",").map((x) => x.trim()).filter(Boolean);
  if (!names.length) return;
  $("tagEditorInput").value = "";
  await editTags({ add: names });
});
$("editTags").onclick = guard(() => openTagEditor(state.selected));
$("makeVideo").onclick = guard(() => {
  // In the order they're shown (newest first by default): oldest first reads as a story.
  const picked = state.items.filter((x) => state.selected.has(x.hash) && x.path && (x.kind === "video" || x.kind === "image"));
  if (!picked.length) return toast("Select videos or photos first.");
  if (picked.length > 60) return toast("Pick at most 60 clips for one video.");
  picked.sort((a, b) => (a.capture_ts || 0) - (b.capture_ts || 0));
  return openVideoEditor(picked);
});
$("selectAll").onclick = () => {
  for (const it of state.items) state.selected.add(it.hash);
  document.querySelectorAll(".tile").forEach((t) => t.classList.toggle("selected", state.selected.has(t.dataset.hash)));
  updateSelection();
};

/** A ring around one face with the rest of the picture slightly shaded. bbox: [x, y, w, h] in 0..1. */
function spotlight(b, w, h) {
  const cx = (b[0] + b[2] / 2) * w;
  const cy = (b[1] + b[3] / 2) * h;
  const r = Math.max(b[2] * w, b[3] * h) * 0.78 + 4;
  const ring = el("span", "spot");
  ring.style.left = ((cx - r) / w) * 100 + "%";
  ring.style.top = ((cy - r) / h) * 100 + "%";
  ring.style.width = ((2 * r) / w) * 100 + "%";
  ring.style.height = ((2 * r) / h) * 100 + "%";
  const wrap = el("span", "spot-wrap");
  wrap.append(ring);
  return wrap;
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
  $("title").textContent = state.album ? state.album.name : state.q ? `“${state.q}”` : state.special.label ? titleCase(state.special.label) : TITLES[v] || "Library";
  let meta = "";
  if (state.q && state.meaning) meta = state.meaningNear ? "No close matches. These are the nearest." : `${plural(state.meaningTotal || 0, "match", "matches")}, best first`;
  else if (state.q || state.special.label) meta = plural(state.items.length, "item") + more;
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
    empty.classList.add("welcome");
    empty.append(el("div", "eyebrow", "Welcome to Tags"));
    empty.append(el("h2", "", "Your photos, quietly organised."));
    empty.append(el("p", "", L("Choose a folder and Tags finds every photo and video in it, then reads, tags and groups them on this Mac. Nothing is uploaded and nothing is moved.")));
    action("Choose a folder", addFolder);
    const pts = el("ul", "points");
    for (const [b, t] of [["Private", "Runs entirely on this computer"], ["Fast", "Files appear as they are found"], ["Smart", "Tags, faces and events, on-device"]]) {
      const li = el("li");
      li.append(el("b", "", b), el("span", "", t));
      pts.append(li);
    }
    empty.append(pts);
    return;
  }
  empty.classList.remove("welcome");
  if (filtersActive()) {
    empty.append(el("h2", "", "No matches"));
    action("Clear search", clearAll, "");
  } else if (state.view === "duplicates") {
    empty.append(el("h2", "", "No duplicates"));
  } else if (state.view === "missing") {
    empty.append(el("h2", "", "Nothing moved or deleted"));
  } else {
    empty.append(el("h2", "", "Finding your photos…"));
    empty.append(el("p", "", "They appear here as they are read."));
    action("Show progress", openQueue, "");
  }
}
function filtersActive() {
  if (state.q || Object.keys(state.special).length) return true;
  return [...$("filters").elements].some((e) => e.name && e.value && e.value !== "0");
}
/** Filters set in the Filters panel (anything but the defaults). */
function formFilters() {
  const out = {};
  for (const input of $("filters").elements) {
    if (input.name && input.value && input.value !== input.defaultValue && !(input.type === "number" && Number(input.value) === 0)) out[input.name] = input.value;
  }
  return out;
}
function renderActiveFilters() {
  const box = $("activeFilters");
  box.replaceChildren();
  const form = formFilters();
  if (!state.special.label && !state.q && !Object.keys(form).length && !state.album) return;

  if (state.q) box.append(tagChip(state.q, "on"));
  if (state.special.label) box.append(tagChip(state.special.label, "on"));
  if (state.q && state.meaningOn && !state.special.label) {
    const modes = el("span", "seg mode-seg");
    seg(modes, [["words", "Every word"], ["meaning", "By meaning"]], state.meaning ? "meaning" : "words", (m) => {
      state.meaning = m === "meaning";
      renderActiveFilters();
      refresh().catch((e) => toast(e.message));
    });
    modes.title = "Every word: items whose tags, text or details contain all the words. By meaning: photos that look like what you describe, best first.";
    box.append(modes);
  }
  if (state.album) box.append(albumActions());
  else if (WALL_VIEWS.slice(0, 3).includes(state.view)) box.append(saveAlbumButton());
  const c = el("button", "link", "Clear");
  c.type = "button";
  c.onclick = guard(clearAll);
  box.append(c);
}
async function clearAll() {
  $("filters").reset();
  state.q = "";
  state.meaning = undefined;
  state.special = {};
  if (state.album) {
    state.album = null;
    $("title").textContent = TITLES[state.view];
    renderAlbums();
  }
  renderActiveFilters();
  loadTagStrip();
  await refresh();
}
/** File-type tags (from the extension), shown after the descriptive tags. */
const FORMATS = new Set(["jpeg", "png", "gif", "heic", "webp", "avif", "tiff", "bmp", "svg", "raw", "mp4", "mov", "mkv", "webm", "avi", "3gp"]);
/** Scene tags (src/scene.rs). The strip shows the first group; the rest stay searchable. */
const SCENE_STRIP = ["outdoors", "indoors", "people photo", "place photo", "object photo", "animal photo", "graphic"];
const SCENE_ALL = new Set([...SCENE_STRIP, "vertical", "horizontal", "square", "panoramic", "1 person", "2 people", "3+ people", "morning", "afternoon", "evening", "night time"]);
async function loadTagStrip() {
  if (!WALL_VIEWS.slice(0, 3).includes(state.view)) {
    $("tagStrip").replaceChildren();
    $("colorStrip").replaceChildren();
    return;
  }
  const [, tags] = await Promise.all([loadColorStrip(), api("tags").catch(() => [])]);
  state.tagCounts = tags.filter((t) => !FORMATS.has(t.name) && !SCENE_ALL.has(t.name));
  const strip = $("tagStrip");
  strip.replaceChildren();
  // Scene first: indoors/outdoors and what kind of photo it is.
  const scene = SCENE_STRIP.map((n) => tags.find((t) => t.name === n)).filter(Boolean);
  if (scene.length) {
    const g = el("span", "scene-group");
    for (const t of scene) {
      const on = state.special.tag === t.name;
      g.append(tagChip(t.name, "scene" + (on ? " on" : ""), async () => {
        state.special = on ? {} : { tag: t.name, label: t.name };
        renderActiveFilters();
        loadTagStrip();
        await refresh();
      }, t.count));
    }
    strip.append(g);
  }
  // File types sit at the end of the colour row, so the tag strip keeps its two rows for meaning.
  const types = tags.filter((t) => FORMATS.has(t.name));
  if (types.length) {
    const row = $("colorStrip");
    row.querySelector(".format-group")?.remove();
    const group = el("span", "format-group");
    for (const t of types) {
      const on = state.special.tag === t.name;
      group.append(tagChip(t.name, "format" + (on ? " on" : ""), async () => {
        state.special = on ? {} : { tag: t.name, label: t.name };
        renderActiveFilters();
        loadTagStrip();
        await refresh();
      }, t.count));
    }
    row.append(group);
  }
  for (const t of state.tagCounts.slice(0, 22)) {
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
    state.meaning = undefined;
    state.album = null;
  }
  document.querySelectorAll(".nav button[data-view]").forEach((b) => b.classList.toggle("active", b.dataset.view === view));
  for (const id of ["library", "people", "events", "settings", "errors"]) $(id).hidden = true;
  if (view !== "people" && merging.on) {
    merging.on = false;
    merging.ids = [];
    $("mergeBar").hidden = true;
  }
  window.scrollTo({ top: 0 });
  if (WALL_VIEWS.includes(view)) {
    $("library").hidden = false;
    $("title").textContent = state.album?.name || TITLES[view];
    renderActiveFilters();
    loadTagStrip();
    loadMemories();
    renderAlbums();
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
    renderPrefs();
    await renderSettings();
  } else if (view === "errors") {
    $("errors").hidden = false;
    await renderDiagnostics();
  }
}
async function filterBy(special) {
  state.q = "";
  state.album = null;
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
const merging = { on: false, ids: [] };
async function renderPeople() {
  const [list, ideas] = await Promise.all([api("people"), api("people/suggestions").catch(() => [])]);
  state.people = list;
  const often = list.filter((p) => p.count > 1 || p.name);
  const once = list.filter((p) => !(p.count > 1 || p.name));
  $("peopleMeta").textContent = list.length ? plural(list.length, "person", "people") : "";
  $("mergeMode").hidden = list.length < 2;
  $("mergeMode").textContent = merging.on ? "Done" : "Merge…";
  $("people").classList.toggle("merging", merging.on);
  const card = (p) => {
    const c = el("div", "person" + (merging.ids.includes(p.id) ? " picked" : ""));
    const face = el("button", "face");
    face.type = "button";
    face.setAttribute("aria-label", merging.on ? `Select ${p.name || "this person"}` : `Show photos of ${p.name || "this person"}`);
    face.append(image(p.hash, { face: p.face }, ""));
    face.onclick = guard(() => {
      if (!merging.on) return filterBy({ person: p.id, label: p.name || "this person" });
      const i = merging.ids.indexOf(p.id);
      i >= 0 ? merging.ids.splice(i, 1) : merging.ids.push(p.id);
      c.classList.toggle("picked", i < 0);
      mergeBar();
    });
    const name = el("div", "pname" + (p.name ? "" : " unnamed"));
    name.append(inlineName(p.name, "Add a name", async (v) => {
      await api("person", { id: p.id, name: v });
      await renderPeople();
    }));
    const same = el("button", "same-as", "Same as…");
    same.type = "button";
    same.title = "This is the same person as someone else";
    same.onclick = guard(() => sameAs(p, renderPeople));
    const acts = el("div", "person-acts");
    acts.append(same);
    if (p.merged > 0) {
      const un = el("button", "same-as", "Unmerge…");
      un.type = "button";
      un.title = "Take out people that were combined into this one";
      un.onclick = guard(() => unmergeSheet(p));
      acts.append(un);
    }
    c.append(face, name, el("div", "psub", plural(p.count, "photo")), acts);
    // Drag a face onto another to say they are the same person.
    if (!merging.on) {
      face.draggable = true;
      face.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/x-person", String(p.id));
        e.dataTransfer.effectAllowed = "move";
        c.classList.add("dragging");
        $("people").classList.add("drag-active");
      });
      face.addEventListener("dragend", () => {
        c.classList.remove("dragging");
        $("people").classList.remove("drag-active");
        document.querySelectorAll(".person.drop").forEach((x) => x.classList.remove("drop"));
      });
      c.addEventListener("dragover", (e) => {
        if (![...e.dataTransfer.types].includes("text/x-person") || c.classList.contains("dragging")) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        c.classList.add("drop");
      });
      c.addEventListener("dragleave", (e) => {
        if (!c.contains(e.relatedTarget)) c.classList.remove("drop");
      });
      c.addEventListener("drop", guard(async (e) => {
        e.preventDefault();
        c.classList.remove("drop");
        const id = Number(e.dataTransfer.getData("text/x-person"));
        const other = state.people.find((x) => x.id === id);
        if (!other || other.id === p.id) return;
        // The person dropped on keeps their name unless only the dragged one has one.
        const [into, from] = p.name || !other.name ? [p, other] : [other, p];
        await mergeInto(into, [from]);
      }));
    }
    return c;
  };
  // "Might be the same person": near misses the automatic grouping left apart.
  const box = $("mergeIdeas");
  box.replaceChildren();
  box.hidden = !ideas.length || merging.on;
  if (ideas.length) {
    box.append(el("h2", "section-title", "Might be the same person"));
    const row = el("div", "ideas");
    for (const s of ideas.slice(0, 6)) {
      const idea = el("div", "idea");
      const pair = el("div", "pair");
      for (const p of [s.a, s.b]) {
        const f = el("span", "face");
        f.append(image(p.hash, { face: p.face }, ""));
        f.title = `${p.name || "Unnamed"} · ${plural(p.count, "photo")}`;
        pair.append(f);
      }
      const yes = el("button", "primary", "Same person");
      yes.type = "button";
      yes.onclick = guard(async () => {
        const [into, from] = keeper(s.a, s.b);
        await mergeInto(into, [from]);
      });
      const no = el("button", "quiet", "Not the same");
      no.type = "button";
      no.onclick = guard(async () => {
        await api("people/not-same", { a: s.a.id, b: s.b.id });
        undoable("Kept apart");
        await renderPeople();
      });
      const acts = el("div", "idea-actions");
      acts.append(yes, no);
      idea.append(pair, acts);
      row.append(idea);
    }
    box.append(row);
  }
  $("peopleGrid").replaceChildren(...often.map(card));
  $("peopleOnce").replaceChildren(...once.map(card));
  $("onceTitle").hidden = !once.length || !often.length;
  mergeBar();
}
/** Which of two people survives a merge: the named one, else the one with more photos. */
function keeper(a, b) {
  const score = (p) => (p.name ? 1e9 : 0) + p.count;
  return score(a) >= score(b) ? [a, b] : [b, a];
}
function mergeBar() {
  const bar = $("mergeBar");
  bar.hidden = !merging.on;
  const n = merging.ids.length;
  $("mergeCount").textContent = n ? `${plural(n, "person", "people")} selected` : "Select the faces that are one person";
  $("mergeGo").disabled = n < 2;
}
$("mergeMode").onclick = guard(async () => {
  merging.on = !merging.on;
  merging.ids = [];
  await renderPeople();
});
$("mergeCancel").onclick = guard(async () => {
  merging.on = false;
  merging.ids = [];
  await renderPeople();
});
$("mergeGo").onclick = guard(async () => {
  const chosen = merging.ids.map((id) => state.people.find((p) => p.id === id)).filter(Boolean);
  if (chosen.length < 2) return;
  const into = chosen.reduce((a, b) => keeper(a, b)[0]);
  merging.on = false;
  merging.ids = [];
  await mergeInto(into, chosen.filter((p) => p !== into));
});
/** Combine people into `into`, with Undo on the toast. */
async function mergeInto(into, from, after) {
  const r = await api("people/merge", { into: into.id, from: from.map((p) => p.id) });
  state.people = null;
  const who = into.name || from.find((p) => p.name)?.name;
  undoable(who ? `Merged into ${who}` : `Merged ${plural(from.length + 1, "person", "people")} into one`);
  if (after) await after();
  else if (state.view === "people") await renderPeople();
  return r;
}
/** People that were merged into `person`, each with an Unmerge button. */
async function unmergeSheet(person) {
  const d = $("unmergeSheet");
  $("unmergeFace").replaceChildren(image(person.hash, { face: person.face }, ""));
  $("unmergeTitle").textContent = person.name ? `Unmerge from ${person.name}` : "Unmerge";
  const list = $("unmergeList");
  const fill = async () => {
    const rows = await api("people/merges?id=" + person.id);
    list.replaceChildren();
    if (!rows.length) list.append(el("p", "note", "Nothing left to take out."));
    for (const m of rows) {
      const row = el("div", "same-row");
      const f = el("span", "face");
      f.append(image(m.hash, { face: m.face }, ""));
      const t = el("span", "same-text");
      t.append(el("b", "", m.name || "Unnamed"), el("span", "", `${plural(m.faces, "face")} · merged ${new Date(m.created * 1000).toLocaleDateString()}`));
      const b = el("button", "quiet", "Unmerge");
      b.type = "button";
      b.onclick = guard(async () => {
        await api("people/unmerge", { merge: m.merge });
        toast(`${m.name || "That person"} is separate again`);
        state.people = null;
        await fill();
        if (state.view === "people") await renderPeople();
      });
      row.append(f, t, b);
      list.append(row);
    }
  };
  list.replaceChildren(el("p", "note", "Loading…"));
  if (!d.open) d.showModal();
  await fill();
}
/** "Same as…": pick who this person really is; the most alike people are listed first. */
async function sameAs(person, after) {
  const d = $("sameAs");
  const list = $("sameAsList");
  $("sameAsFace").replaceChildren(image(person.hash, { face: person.face }, ""));
  $("sameAsTitle").textContent = person.name ? `${person.name} is the same as…` : "This person is the same as…";
  list.replaceChildren(el("p", "note", "Comparing faces…"));
  if (!d.open) d.showModal();
  const others = await api("people/similar?id=" + person.id);
  list.replaceChildren();
  if (!others.length) list.append(el("p", "note", "Nobody else yet."));
  for (const o of others) {
    const b = el("button", "same-row");
    b.type = "button";
    const f = el("span", "face");
    f.append(image(o.hash, { face: o.face }, ""));
    const t = el("span", "same-text");
    t.append(el("b", "", o.name || "Unnamed"), el("span", "", plural(o.count, "photo")));
    b.append(f, t);
    if (o.similarity >= 0.36) b.append(el("span", "likely", "Likely match"));
    else if (o.similarity >= 0.26) b.append(el("span", "likely maybe", "Possible"));
    b.onclick = guard(async () => {
      const [into, from] = keeper(o, person);
      d.close();
      await mergeInto(into, [from], after);
    });
    list.append(b);
  }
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
    video.src = "/api/file?" + new URLSearchParams({ hash: it.hash });
    // Found by meaning: start at the moment that matched.
    if (it.moment > 0) video.addEventListener("loadedmetadata", () => { video.currentTime = it.moment; }, { once: true });
    stage.append(video);
    zoom.attach(null);
    $("stage").classList.remove("zoomed");
  } else {
    // Cached thumbnail at once, then the 1600 px preview, then the original at full
    // resolution (formats the web view draws), each swapped in only once decoded.
    const img = el("img");
    img.alt = it.caption || filename(it.path);
    img.draggable = false;
    img.src = previewUrl(it.hash);
    const swap = (url, full) => {
      const next = new Image();
      next.src = url;
      return next.decode().then(
        () => {
          if (state.viewerIndex !== index || zoom.img !== img || (img.dataset.full && !full)) return;
          img.src = next.src;
          if (full) img.dataset.full = "1";
        },
        () => {},
      );
    };
    stage.append(img, zoomBar());
    zoom.attach(img, it);
    swap(previewUrl(it.hash, { size: "large" }), false).then(() => {
      if (sharpOriginal(it)) swap("/api/file?" + new URLSearchParams({ hash: it.hash }), true);
    });
  }
  // Warm the neighbours so the arrow keys feel instant.
  for (const n of [index + 1, index - 1]) {
    const x = state.items[n];
    if (x && x.kind !== "video") new Image().src = previewUrl(x.hash, { size: "large" });
  }
  await renderPanel(it.hash);
  if (index >= state.items.length - 3 && !state.done) loadMore();
}
/** Show the original file straight away when it is sharper than the 1600 px preview, the web
 * view can draw it, and it isn't huge (those load when zoomed in). */
function sharpOriginal(it) {
  const ext = (it.path || "").split(".").pop().toLowerCase();
  const drawable = ["jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff"].includes(ext);
  return drawable && Math.max(it.width || 0, it.height || 0) > 1600 && (it.width || 0) * (it.height || 0) <= 60e6 && (it.size || 0) <= 80e6;
}
/** Zoom and pan of one element inside a box. Every zoom eases to its target around a fixed
    screen point (the pointer), so mouse-wheel notches glide instead of jumping, and quick
    notches add up. Used by the viewer and the editor. */
class SmoothZoom {
  constructor(box, { max = 12, onApply } = {}) {
    Object.assign(this, { box, max, onApply, img: null, item: null, s: 1, x: 0, y: 0, anim: null, raf: 0 });
    this.tick = this.tick.bind(this);
  }
  /** Where the zoom is heading (the current scale once it settles). */
  get target() {
    return this.anim ? this.anim.ts : this.s;
  }
  attach(img, item = null) {
    cancelAnimationFrame(this.raf);
    Object.assign(this, { img, item, s: 1, x: 0, y: 0, anim: null, raf: 0 });
    this.apply();
  }
  rect() {
    return this.box().getBoundingClientRect();
  }
  /** Keep the picture over the box: no panning past its edges. */
  limit(s, x, y) {
    const r = this.rect();
    const mx = Math.max(0, (this.img.offsetWidth * s - r.width) / 2);
    const my = Math.max(0, (this.img.offsetHeight * s - r.height) / 2);
    return [Math.min(mx, Math.max(-mx, x)), Math.min(my, Math.max(-my, y))];
  }
  /** Ease to scale `ts`, keeping the screen point (cx, cy) still; `ms` 0 jumps there. */
  to(ts, cx, cy, ms = 200) {
    if (!this.img) return;
    const r = this.rect();
    if (cx === undefined) [cx, cy] = [r.left + r.width / 2, r.top + r.height / 2];
    ts = Math.min(this.max, Math.max(1, ts));
    if (ts < 1.002) ts = 1;
    const ox = cx - (r.left + r.width / 2), oy = cy - (r.top + r.height / 2);
    const { s: s0, x: x0, y: y0 } = this;
    const free = (s) => [ox - (ox - x0) * (s / s0), oy - (oy - y0) * (s / s0)];
    const [fx, fy] = free(ts);
    const [tx, ty] = ts === 1 ? [0, 0] : this.limit(ts, fx, fy);
    // Past an edge the picture slides back in step with the zoom, never in a jump at the end.
    this.anim = { s0, ts, free, dx: tx - fx, dy: ty - fy, t0: performance.now(), ms };
    if (ms <= 0) this.tick(performance.now());
    else if (!this.raf) this.raf = requestAnimationFrame(this.tick);
  }
  by(f, cx, cy, ms) {
    this.to(this.target * f, cx, cy, ms);
  }
  reset(ms = 260) {
    this.to(1, undefined, undefined, ms);
  }
  pan(dx, dy) {
    if (!this.img || this.target <= 1) return;
    this.anim = null; // a pan ends a zoom where it is
    [this.x, this.y] = this.limit(this.s, this.x + dx, this.y + dy);
    this.apply();
  }
  tick(now) {
    this.raf = 0;
    const a = this.anim;
    if (!a) return;
    const p = a.ms > 0 ? Math.min(1, (now - a.t0) / a.ms) : 1;
    const k = 1 - (1 - p) ** 3;
    this.s = Math.exp(Math.log(a.s0) + (Math.log(a.ts) - Math.log(a.s0)) * k);
    const [fx, fy] = a.free(this.s);
    [this.x, this.y] = [fx + a.dx * k, fy + a.dy * k];
    if (p >= 1) {
      this.s = a.ts;
      this.anim = null;
      if (this.s === 1) this.x = this.y = 0;
    }
    this.apply();
    if (this.anim) this.raf = requestAnimationFrame(this.tick);
  }
  apply() {
    if (!this.img) return;
    this.img.style.transition = "none";
    this.img.style.transform = `translate(${this.x}px, ${this.y}px) scale(${this.s})`;
    this.onApply?.(this);
  }
  /** After the window or the picture changes size. */
  refit() {
    if (!this.img) return;
    [this.x, this.y] = this.s === 1 ? [0, 0] : this.limit(this.s, this.x, this.y);
    this.apply();
  }
  /** Wheel and pinch: a mouse wheel zooms in eased steps around the pointer; a trackpad pinch
      (a wheel with ctrlKey) follows the fingers; a two-finger swipe pans once zoomed in. */
  wheel(e) {
    const dy = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaMode === 2 ? e.deltaY * 400 : e.deltaY;
    if (e.ctrlKey) return this.by(Math.exp(-dy * 0.011), e.clientX, e.clientY, 70);
    // A burst of wheel events is one gesture: decide mouse or trackpad from its first event.
    const now = performance.now();
    if (now - (this.wheelAt || 0) > 280)
      this.mouse = e.deltaMode !== 0 || (e.deltaX === 0 && Number.isInteger(e.deltaY) && Math.abs(e.deltaY) >= 40);
    this.wheelAt = now;
    if (this.mouse || e.metaKey) {
      const step = this.mouse ? Math.sign(dy) * Math.min(0.4, 0.12 + Math.abs(dy) * 0.002) : dy * 0.008;
      return this.by(Math.exp(-step), e.clientX, e.clientY, 220);
    }
    if (this.target > 1) this.pan(-e.deltaX, -e.deltaY);
    else this.by(Math.exp(-dy * 0.006), e.clientX, e.clientY, 110);
  }
}
/* The viewer's zoom. Pinch, the mouse wheel, ⌘-scroll or +/− zoom around the pointer;
   double-click toggles between fit and 2×; drag or swipe to pan while zoomed; 0 fits again.
   Past the preview's sharpness the original file is loaded (formats the web view can draw). */
const zoom = new SmoothZoom(() => $("stage"), {
  onApply(z) {
    $("stage").classList.toggle("zoomed", z.target > 1);
    const pct = $("zoomPct");
    if (pct) pct.textContent = `${Math.round(z.target * 100)}%`;
    const img = z.img;
    // Shown larger than the 1600 px preview: switch to the original once.
    if (z.target > 1.2 && !img.dataset.full && z.item?.kind === "image") {
      img.dataset.full = "1";
      const full = new Image();
      full.src = "/api/file?" + new URLSearchParams({ hash: z.item.hash });
      full.decode().then(() => z.img === img && (img.src = full.src), () => {});
    }
  },
});
function zoomBar() {
  const bar = el("div", "zoom-bar");
  const b = (label, title, fn) => {
    const x = el("button", "", label);
    x.type = "button";
    x.title = title;
    x.onclick = (e) => {
      e.stopPropagation();
      fn();
    };
    return x;
  };
  const pct = el("span", "zoom-pct", "Fit");
  pct.id = "zoomPct";
  bar.append(b("−", "Zoom out (−)", () => zoom.by(1 / 1.5)), pct, b("+", "Zoom in (+)", () => zoom.by(1.5)), b("Fit", "Fit to window (0)", () => zoom.reset()));
  return bar;
}
(() => {
  const stage = $("stage");
  // Over the picture the wheel works like a map (see SmoothZoom.wheel). The side panel
  // scrolls as usual.
  stage.addEventListener(
    "wheel",
    (e) => {
      if (!zoom.img || !$("viewer").open) return;
      e.preventDefault();
      zoom.wheel(e);
    },
    { passive: false },
  );
  // Touch screens: two fingers pinch and move, one finger pans when zoomed in.
  const touches = new Map();
  let pinch = null;
  stage.addEventListener("pointerdown", (e) => {
    if (e.pointerType !== "touch" || !zoom.img) return;
    touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    stage.setPointerCapture?.(e.pointerId);
    if (touches.size === 2) {
      const [a, b] = [...touches.values()];
      pinch = { d: Math.hypot(a.x - b.x, a.y - b.y), cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2 };
    }
  });
  stage.addEventListener("pointermove", (e) => {
    const t = touches.get(e.pointerId);
    if (!t) return;
    e.preventDefault();
    const dx = e.clientX - t.x;
    const dy = e.clientY - t.y;
    t.x = e.clientX;
    t.y = e.clientY;
    if (touches.size >= 2 && pinch) {
      const [a, b] = [...touches.values()];
      const d = Math.hypot(a.x - b.x, a.y - b.y);
      const cx = (a.x + b.x) / 2;
      const cy = (a.y + b.y) / 2;
      zoom.by(d / pinch.d, cx, cy, 0);
      zoom.pan(cx - pinch.cx, cy - pinch.cy);
      pinch = { d, cx, cy };
    } else if (touches.size === 1 && zoom.target > 1) {
      zoom.pan(dx, dy);
    }
  });
  const lift = (e) => {
    touches.delete(e.pointerId);
    if (touches.size < 2) pinch = null;
  };
  stage.addEventListener("pointerup", lift);
  stage.addEventListener("pointercancel", lift);
  // Trackpad pinch in WebKit arrives as gesture events.
  // Older WebKit sends pinches as gesture events instead of ctrl-wheel; use them only then.
  let base = 1;
  let viaWheel = false;
  stage.addEventListener("wheel", (e) => e.ctrlKey && (viaWheel = true), { passive: true });
  stage.addEventListener("gesturestart", (e) => {
    e.preventDefault();
    base = zoom.target;
  });
  stage.addEventListener("gesturechange", (e) => {
    e.preventDefault();
    if (!viaWheel) zoom.to(base * e.scale, e.clientX, e.clientY, 0);
  });
  stage.addEventListener("gestureend", (e) => e.preventDefault());
  stage.addEventListener("dblclick", (e) => {
    if (!zoom.img || e.target !== zoom.img) return;
    if (zoom.target > 1) zoom.reset();
    else zoom.to(2, e.clientX, e.clientY, 280);
  });
  let drag = null;
  stage.addEventListener("mousedown", (e) => {
    if (zoom.target > 1 && e.target === zoom.img && e.button === 0) {
      drag = { x: e.clientX, y: e.clientY, moved: false };
      stage.classList.add("panning");
      e.preventDefault();
    }
  });
  window.addEventListener("mousemove", (e) => {
    if (!drag) return;
    zoom.pan(e.clientX - drag.x, e.clientY - drag.y);
    drag.x = e.clientX;
    drag.y = e.clientY;
  });
  window.addEventListener("mouseup", () => {
    drag = null;
    stage.classList.remove("panning");
  });
  window.addEventListener("resize", () => zoom.refit());
  // Right-click on the picture.
  stage.addEventListener("contextmenu", (e) => {
    const it = state.viewerItem;
    if (!it || !e.target.closest("img, video")) return;
    const pic = it.kind !== "video";
    const mac = /Mac/.test(navigator.platform);
    contextMenu(e, [
      { label: "Copy picture", icon: MI.copy, key: "⌘C", hidden: !pic || !it.path, run: () => copyPicture({ hash: it.hash }) },
      { label: "Edit a copy…", icon: MI.edit, key: "E", hidden: !pic || !it.path, run: () => state.viewerKeys.e?.() },
      "-",
      { label: "Zoom in", icon: MI.zin, key: "+", hidden: !pic, run: () => zoom.by(1.5, e.clientX, e.clientY) },
      { label: "Zoom out", icon: MI.zout, key: "−", hidden: !pic, disabled: zoom.target <= 1, run: () => zoom.by(1 / 1.5) },
      { label: "Fit to window", icon: MI.fit, key: "0", hidden: !pic, disabled: zoom.target <= 1, run: () => zoom.reset() },
      "-",
      { label: mac ? "Show in Finder" : "Show in folder", icon: MI.finder, hidden: !it.path, run: () => api("reveal", { path: it.path }) },
      { label: "Copy file path", icon: MI.path, hidden: !it.path, run: async () => (await copyText(it.path), toast("Path copied")) },
      "-",
      { label: "Move to Trash…", icon: MI.trash, key: "⌘⌫", danger: true, hidden: !it.path, run: () => state.viewerKeys.trash?.() },
    ]);
  });
})();
/** Short quality label from pixel size, by the longer side (same rule as the library tags). */
function quality(w, h) {
  const m = Math.max(w || 0, h || 0);
  return !m ? "" : m >= 7680 ? "8K" : m >= 3840 ? "4K" : m >= 1920 ? "Full HD" : m >= 1280 ? "HD" : "SD";
}
function step(delta) {
  const next = state.viewerIndex + delta;
  if (next >= 0 && next < state.items.length) openViewer(next).catch((e) => toast(e.message));
}
/* Viewer sections. Tags and the actions always show; the rest fold. Which ones are open is
   kept while Tags runs, so moving to the next photo keeps them, and starts closed at launch. */
const openFolds = new Set();
function fold(key, title, hint = "") {
  const s = el("section", "fold" + (openFolds.has(key) ? " open" : ""));
  const head = el("button", "fold-head");
  head.type = "button";
  head.setAttribute("aria-expanded", String(openFolds.has(key)));
  const h = el("span", "fold-hint", hint);
  head.append(el("span", "fold-title", title), h, svg('<path d="m9 6 6 6-6 6"/>'));
  const inner = el("div", "fold-inner");
  const body = el("div", "fold-body");
  body.append(inner);
  Element.prototype.append.call(s, head, body);
  s.append = (...n) => inner.append(...n);
  s.hint = (x) => (h.textContent = x);
  head.onclick = () => {
    const on = !openFolds.has(key);
    on ? openFolds.add(key) : openFolds.delete(key);
    s.classList.toggle("open", on);
    head.setAttribute("aria-expanded", String(on));
  };
  return s;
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
  const badges = el("div", "badges");
  const q = quality(a.width, a.height);
  if (q) {
    const qb = el("span", "badge q-" + q.replace(/\s/g, "").toLowerCase(), q);
    qb.title = `${a.width.toLocaleString()} × ${a.height.toLocaleString()} pixels`;
    badges.append(qb);
  }
  if (a.width && a.kind !== "video") badges.append(el("span", "badge", `${((a.width * a.height) / 1e6).toFixed(1)} MP`));
  const ext = (present[0]?.path || a.paths[0]?.path || "").split(".").pop();
  if (ext && ext.length <= 5) badges.append(el("span", "badge", ext.toUpperCase()));
  if (a.kind === "video" && a.duration) badges.append(el("span", "badge", duration(a.duration)));
  if (badges.childElementCount) head.append(badges);
  head.append(el("div", "taken", a.capture_ts ? `${day(a.capture_ts)}, ${fmtTime.format(a.capture_ts * 1000)}` : "Date unknown"));
  if (a.caption) head.append(el("p", "caption", a.caption));
  panel.append(head);

  // Tags: every chip can be removed (a wrong AI guess included), and removals stick.
  const tagSec = section("Tags");
  const chips = el("div", "chips");
  const order = { user: 0, ai: 1, "event-inferred": 2, scene: 3, format: 4, metadata: 5 };
  // Grouped so a detailed set stays readable: what it shows, the scene, the file.
  const groups = { scene: el("div", "chips"), content: chips, format: el("div", "chips") };
  const SCENE_HELP = {
    indoors: "Indoors or outdoors, from the picture (97% right on a scene benchmark)",
    outdoors: "Indoors or outdoors, from the picture (97% right on a scene benchmark)",
    graphic: "A graphic, logo or illustration rather than a photograph",
    "1 person": "Counted from the faces found", "2 people": "Counted from the faces found", "3+ people": "Counted from the faces found",
    morning: "From the time the camera recorded", afternoon: "From the time the camera recorded", evening: "From the time the camera recorded", "night time": "From the time the camera recorded",
    vertical: "Shape of the picture", horizontal: "Shape of the picture", square: "Shape of the picture", panoramic: "Shape of the picture",
  };
  // File facts (size band, orientation, date) live under Details; colours have their own row.
  const tags = [...a.tags].filter((t) => t.name !== "no detected faces" && t.source !== "metadata" && t.source !== "color" && t.source !== "place").sort((x, y) => (order[x.source] ?? 5) - (order[y.source] ?? 5) || y.confidence - x.confidence);
  for (const t of tags) {
    const kind = t.source === "user" ? "user" : t.source === "learned" ? "learned" : t.source === "format" ? "format" : t.source === "event-inferred" ? "event" : t.source === "scene" ? "scene" : "";
    const chip = tagChip(t.name, kind, () => {
      $("viewer").close();
      return filterBy({ tag: t.name, label: t.name });
    });
    chip.title = t.source === "ai" || t.source === "detail" ? `Found by on-device AI (${Math.round(t.confidence * 100)}% sure)` : t.source === "user" ? "Added by you" : t.source === "learned" ? "Learned from the photos you tagged. ✓ confirms it, × removes it, and Tags learns from either." : t.source === "format" ? "File type" : t.source === "scene" ? SCENE_HELP[t.name] || "What kind of photo it is (94% right on a benchmark)" : "From the event";
    const x = el("span", "x", "×");
    x.setAttribute("role", "button");
    x.title = `Remove “${t.name}”`;
    x.setAttribute("aria-label", `Remove ${t.name}`);
    x.onclick = guard(async (e) => {
      e.stopPropagation();
      await editTags({ remove: [t.name] }, [hash]);
    });
    if (t.source === "learned") {
      const ok = el("span", "x ok", "✓");
      ok.setAttribute("role", "button");
      ok.title = `Yes, this is “${t.name}”`;
      ok.setAttribute("aria-label", ok.title);
      ok.onclick = guard(async (e) => {
        e.stopPropagation();
        await editTags({ add: [t.name] }, [hash]);
      });
      chip.append(ok);
    }
    chip.append(x);
    (t.source === "scene" ? groups.scene : t.source === "format" ? groups.format : chips).append(chip);
  }
  const add = el("form", "add-tag");
  const input = el("input");
  input.placeholder = "Add a tag";
  input.setAttribute("aria-label", "Add a tag");
  input.setAttribute("list", "tagVocabulary");
  input.onfocus = () => loadVocabulary();
  const more = el("button", "quiet", "Edit tags…");
  more.type = "button";
  more.onclick = guard(() => openTagEditor([hash]));
  add.append(input, more);
  add.onsubmit = guard(async (e) => {
    e.preventDefault();
    const names = input.value.split(",").map((x) => x.trim()).filter(Boolean);
    if (!names.length) return;
    await editTags({ add: names }, [hash]);
  });
  const labelled = (name, box) => {
    if (!box.childElementCount) return [];
    const wrap = el("div", "tag-group");
    wrap.append(el("span", "tag-group-label", name), box);
    return [wrap];
  };
  tagSec.append(...labelled("In the picture", chips), ...labelled("Scene", groups.scene), ...labelled("File", groups.format), add);
  panel.append(tagSec);

  // People
  if (a.faces.length) {
    const named = [...new Set(a.faces.map((f) => f.name).filter(Boolean))];
    const unnamed = a.faces.filter((f) => !f.name).length;
    const ps = fold("people", "People", [named.slice(0, 2).join(", ") + (named.length > 2 ? ` +${named.length - 2}` : ""), unnamed ? `${unnamed} unnamed` : ""].filter(Boolean).join(" · "));
    const faces = el("div", "faces");
    const people = state.people || (state.people = await api("people").catch(() => []));
    const personOf = (f) => people.find((x) => x.id === f.person_id) || { id: f.person_id, name: f.name, hash, face: f.id, count: 1 };
    for (const f of a.faces) {
      const chip = el("div", "face-chip");
      const avatar = el("span", "face-avatar");
      avatar.append(image(hash, { face: f.id }, f.name || "Unnamed person"));
      avatar.title = "Drag onto another face to say they're the same person";
      chip.append(avatar);
      chip.append(inlineName(f.name, "Add a name", async (v) => {
        await api("person", { id: f.person_id, name: v });
        state.people = null;
        await renderPanel(hash);
      }));
      const acts = el("div", "face-acts");
      const same = el("button", "mini", "Same as…");
      same.type = "button";
      same.title = "This is someone who already has a profile";
      same.onclick = guard(() => sameAs(personOf(f), () => renderPanel(hash)));
      const notFace = el("button", "mini", "Not a face");
      notFace.type = "button";
      notFace.title = "Remove this detection (a poster, statue or pattern). Analysing again won't bring it back.";
      notFace.onclick = guard(async () => {
        await api("face/remove", { face_id: f.id });
        state.people = null;
        undoable("Face removed");
        await renderPanel(hash);
      });
      const fix = el("select", "mini-select");
      fix.setAttribute("aria-label", "Move this face to another person");
      fix.append(new Option("Move to…", ""));
      for (const p of people.filter((p) => p.id !== f.person_id && p.name)) fix.append(new Option(p.name, p.id));
      fix.append(new Option("Someone new", "0"));
      fix.onchange = guard(async () => {
        if (fix.value === "") return;
        await api("face-reassign", { face_id: f.id, person_id: Number(fix.value), name: "" });
        state.people = null;
        undoable("Face moved");
        await renderPanel(hash);
      });
      acts.append(same, notFace, fix);
      chip.append(acts);
      // Drag one face onto another in this picture: they're the same person.
      avatar.draggable = true;
      avatar.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/x-face", String(f.person_id));
        e.dataTransfer.effectAllowed = "move";
        chip.classList.add("dragging");
      });
      avatar.addEventListener("dragend", () => {
        chip.classList.remove("dragging");
        faces.querySelectorAll(".drop").forEach((x) => x.classList.remove("drop"));
      });
      chip.addEventListener("dragover", (e) => {
        if (![...e.dataTransfer.types].includes("text/x-face") || chip.classList.contains("dragging")) return;
        e.preventDefault();
        chip.classList.add("drop");
      });
      chip.addEventListener("dragleave", (e) => !chip.contains(e.relatedTarget) && chip.classList.remove("drop"));
      chip.addEventListener("drop", guard(async (e) => {
        e.preventDefault();
        chip.classList.remove("drop");
        const from = Number(e.dataTransfer.getData("text/x-face"));
        if (!from || from === f.person_id) return toast("Already the same person");
        const other = a.faces.find((x) => x.person_id === from);
        const [into, gone] = keeper(personOf(f), other ? personOf(other) : { id: from, name: "", count: 1 });
        await mergeInto(into, [gone], () => renderPanel(hash));
      }));
      faces.append(chip);
    }
    ps.append(faces);
    if (a.faces.length > 1) ps.append(el("p", "note face-hint", "Drag a face onto another to merge them into one person."));
    panel.append(ps);
  }

  // What's said in a video (the Speech in videos pack)
  if ((a.speech || "").trim()) {
    const words = a.speech.trim();
    const sf = fold("speech", "What's said", words.length > 28 ? words.slice(0, 27) + "…" : words);
    const box = el("div", "ocr-text");
    const terms = (state.q || "").toLowerCase().split(/\s+/).filter((w) => w.length > 1);
    const p = el("p");
    for (const part of words.split(/([\p{L}\p{N}]+)/u)) {
      const hit = part && terms.some((t) => part.toLowerCase().startsWith(t));
      p.append(hit ? el("mark", "", part) : document.createTextNode(part));
    }
    box.append(p);
    sf.append(box);
    panel.append(sf);
  }

  // Text read in the picture (searchable, never tags)
  if ((a.text || "").trim()) {
    const lines = a.text.split("\n").filter((l) => l.trim());
    const first = lines[0].length > 28 ? lines[0].slice(0, 27) + "…" : lines[0];
    const tf = fold("text", "Text in the picture", lines.length > 1 ? `${first} +${lines.length - 1}` : first);
    const box = el("div", "ocr-text");
    // Words of the current search are marked, so it's clear why this picture matched.
    const terms = (state.q || "").toLowerCase().split(/\s+/).filter((w) => w.length > 1);
    for (const line of lines) {
      const p = el("p");
      if (!terms.length) p.textContent = line;
      else
        for (const part of line.split(/([\p{L}\p{N}]+)/u)) {
          const hit = part && terms.some((t) => part.toLowerCase().startsWith(t));
          p.append(hit ? el("mark", "", part) : document.createTextNode(part));
        }
      box.append(p);
    }
    const copy = el("button", "mini", "Copy text");
    copy.type = "button";
    copy.onclick = guard(async () => {
      await copyText(lines.join("\n"));
      toast("Text copied");
    });
    tf.append(box, el("div", "ocr-foot", ""), copy);
    tf.querySelector(".ocr-foot").append(el("span", "note", L("Read on this Mac. Search finds any of these words.")));
    panel.append(tf);
  }

  // Details
  const det = fold("details", "Details", [a.width ? `${a.width.toLocaleString()} × ${a.height.toLocaleString()}` : "", size(a.size)].filter(Boolean).join(" · "));
  const swatches = el("div", "swatches");
  for (const c of (a.colors || "").split(",").filter((x) => /^#[0-9a-f]{6}$/i.test(x))) {
    const s = el("button", "swatch-btn");
    s.type = "button";
    s.style.background = c;
    const value = () => colorAs(c, prefs.get("colorCopy", "hex"));
    s.title = `${value()}: click to copy`;
    s.setAttribute("aria-label", `Copy ${value()}`);
    s.onmouseenter = () => (s.title = `${value()}: click to copy`);
    s.onclick = guard(async () => {
      await copyText(value());
      s.classList.add("copied");
      setTimeout(() => s.classList.remove("copied"), 900);
      toast(`Copied ${value()}`);
    });
    swatches.append(s);
  }
  // Named colours measured from the pixels, with the share of the picture each covers.
  const colourTags = a.tags.filter((t) => t.source === "color").sort((x, y) => y.confidence - x.confidence);
  const colourNames = el("div", "colour-names");
  for (const t of colourTags) {
    const chip = tagChip(t.name, "colour", () => {
      $("viewer").close();
      return filterBy({ tag: t.name, label: t.name });
    });
    if (!["black and white", "colorful"].includes(t.name)) chip.prepend(Object.assign(el("i", "dot-colour"), { style: `--c: ${t.name}` }));
    chip.title = `${Math.round(t.confidence * 100)}% of the picture`;
    colourNames.append(chip);
  }
  // Place: the town named offline from GPS, plus everything taken within about 1 km.
  let where = "";
  if (a.lat != null) {
    where = el("div", "place-cell");
    const names = a.tags.filter((t) => t.source === "place").map((t) => t.name);
    if (names.length) {
      const chips = el("div", "chips");
      for (const n of names) chips.append(tagChip(n, "place", () => {
        $("viewer").close();
        return filterBy({ tag: n, label: n });
      }));
      where.append(chips);
    }
    const row = el("div", "place-row");
    row.append(el("span", "coords", `${a.lat.toFixed(4)}, ${a.lon.toFixed(4)}`));
    const near = el("button", "link", "Photos taken nearby");
    near.type = "button";
    near.onclick = guard(() => {
      $("viewer").close();
      return filterBy({ near: hash, label: names[0] ? `near ${names[0]}` : "nearby" });
    });
    row.append(near);
    where.append(row);
  }
  const colourCell = el("div", "colour-cell");
  if (swatches.childElementCount) colourCell.append(swatches);
  if (colourNames.childElementCount) colourCell.append(colourNames);
  det.append(
    facts([
      ["Type", a.kind === "video" ? `Video, ${duration(a.duration)}` : "Photo"],
      ["Dimensions", a.width ? `${a.width.toLocaleString()} × ${a.height.toLocaleString()}` : ""],
      ["File size", size(a.size)],
      ["Camera", a.device.trim()],
      ["Codec", a.codec],
      ["Date from", a.date_source.replace(" (fallback)", "").replace("exif (local wall time)", "camera metadata").replace("filesystem modified", "file modified time").replace("container", "video metadata")],
      ["Place", where],
      ["Quality", q ? `${q}${a.width ? ` · ${((a.width * a.height) / 1e6).toFixed(1)} megapixels` : ""}` : ""],
      ["Colours", colourCell.childElementCount ? colourCell : ""],
    ]),
  );
  panel.append(det);
  // Camera settings and file dates, read from the file when the viewer opens.
  const meta = fold("camera", "Camera & file", a.device.trim());
  panel.append(meta);
  api("metadata?hash=" + encodeURIComponent(hash))
    .then((m) => {
      if (state.items[state.viewerIndex]?.hash !== hash) return;
      const when = (t) => (t ? `${day(t)}, ${fmtTime.format(t * 1000)}` : "");
      const rows = [...m.camera, ["File name", m.name], ["Format", m.format], ["Created", when(m.created)], ["Modified", when(m.modified)]];
      meta.append(facts(rows));
    })
    .catch(() => meta.remove());

  // Similar
  const sim = fold("similar", "Looks similar");
  const grid = el("div", "similar");
  sim.append(grid);
  panel.append(sim);
  api("similar?hash=" + hash)
    .then((list) => {
      const others = list.filter((s) => s.hash !== hash).slice(0, 9);
      if (!others.length) return sim.remove();
      sim.hint(String(others.length));
      // The best of a burst: among this photo and its near-identical shots, the one that
      // looks best (sharpest, best exposed), when it's clearly better.
      const near = others.filter((s) => (s.hamming !== null && s.hamming <= 10) || s.semantic >= 0.92);
      const mine = a.quality ?? null;
      let best = null;
      if (near.length && mine !== null) {
        const top = near.reduce((x, y) => ((y.quality ?? -1) > (x.quality ?? -1) ? y : x));
        best = (top.quality ?? -1) > mine + 0.05 ? top.hash : null;
        if (!best && near.every((s) => (s.quality ?? 1) < mine - 0.05)) sim.append(el("p", "sim-note", `This is the best of ${near.length + 1} similar shots.`));
      }
      for (const s of others) {
        const b = el("button");
        b.type = "button";
        b.title = s.hamming !== null && s.hamming <= 6 ? "Near-identical" : "Visually similar";
        b.append(image(s.hash, {}, ""));
        if (s.hash === best) {
          b.classList.add("best");
          b.title = "A better shot of the same moment: sharper or better exposed";
          b.append(el("span", "best-badge", "Best"));
        }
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
  const where0 = (present[0]?.path || a.paths[0]?.path || "").split("/").slice(-2, -1)[0] || "";
  const files = fold("files", a.paths.length > 1 ? `Stored in ${a.paths.length} places` : "Stored at", where0);
  const paths = el("div", "paths");
  const onDiskN = a.paths.filter((p) => p.present).length;
  for (const p of a.paths) {
    const row = el("div");
    const unplugged = p.drive && !p.connected;
    const note = unplugged ? ` (on “${p.drive}”, not plugged in)` : p.present ? "" : " (no longer there)";
    row.append(el("span", "dot" + (unplugged ? " offline" : p.present ? "" : " gone")), el("span", "", p.path + note));
    if (p.present && !unplugged && onDiskN > 1) {
      const t = el("button", "path-trash");
      t.type = "button";
      t.title = L("Move this copy to the Trash");
      t.setAttribute("aria-label", L("Move this copy to the Trash"));
      t.append(svg('<path d="M4 7h16M10 11v6M14 11v6M5.5 7l1 12a2 2 0 0 0 2 2h7a2 2 0 0 0 2-2l1-12M9 7V4.5h6V7"/>'));
      t.onclick = guard(async () => {
        if (await trashItems({ paths: [p.path] })) await renderPanel(hash);
      });
      row.append(t);
    }
    paths.append(row);
  }
  files.append(paths);
  panel.append(files);

  const tech = fold("tech", "Technical details", a.ai_state === "done" ? "" : a.ai_state);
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
  panel.append(tech);

  // Actions, always shown at the bottom.
  const act = section("");
  act.classList.add("act-sec");
  const actions = el("div", "actions");
  const AICON = {
    edit: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
    inspect: '<circle cx="11" cy="11" r="6"/><path d="m20 20-4.5-4.5"/>',
    select: '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="m8.5 12 2.5 2.5 4.5-5"/>',
    finder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
    verify: '<path d="M12 3.5 5 6.5v5c0 4.2 3 7.6 7 9 4-1.4 7-4.8 7-9v-5z"/><path d="m9 12 2 2 4-4"/>',
    trash: '<path d="M4 7h16M10 11v6M14 11v6M5.5 7l1 12a2 2 0 0 0 2 2h7a2 2 0 0 0 2-2l1-12M9 7V4.5h6V7"/>',
    again: '<path d="M4.5 12a7.5 7.5 0 0 1 12.8-5.3L19.5 9"/><path d="M19.5 4.5V9H15"/><path d="M19.5 12a7.5 7.5 0 0 1-12.8 5.3L4.5 15"/><path d="M4.5 19.5V15H9"/>',
  };
  const mk = (label, fn, cls = "quiet", icon) => {
    const b = el("button", cls);
    b.type = "button";
    if (icon) b.append(svg(AICON[icon]));
    b.append(el("span", "", label));
    b.onclick = guard(fn);
    return b;
  };
  const onDisk = a.paths.find((x) => x.present);
  state.viewerKeys = {};
  state.viewerItem = { hash, kind: a.kind, path: onDisk?.path || "", width: a.width, height: a.height };
  if (onDisk) {
    state.viewerKeys.e = a.kind === "video"
      ? () => (document.querySelectorAll("#stageMedia video").forEach((v) => v.pause()), openVideoEditor([{ hash, kind: "video", path: onDisk.path, width: a.width, height: a.height, duration: a.duration }]))
      : () => openEditor({ hash, path: onDisk.path, width: a.width, height: a.height });
    const b = mk("Edit", state.viewerKeys.e, "primary edit-btn", "edit");
    b.append(el("kbd", "", "E"));
    b.title = "Edit a copy (E)";
    actions.append(b);
  }
  if (onDisk) {
    state.viewerKeys.i = () => inspectItem(hash, onDisk.path);
    const b = mk("Check for hidden content", state.viewerKeys.i, "quiet hidden-btn", "inspect");
    b.title = "Check for hidden content (I)";
    actions.append(b);
  }
  actions.append(
    mk(state.selected.has(hash) ? "Selected" : "Select", async () => {
      toggleSelect(hash, document.querySelector(`.tile[data-hash="${hash}"]`));
      await renderPanel(hash);
    }, "quiet", "select"),
    mk(/Mac/.test(navigator.platform) ? "Show in Finder" : "Show in folder", async () => {
      const p = a.paths.find((x) => x.present);
      if (!p) return toast("No copy of this file is on disk");
      await api("reveal", { path: p.path });
    }, "quiet", "finder"),
    mk("Check integrity", async () => {
      const r = await api("verify", { hash });
      toast(r.match ? "Intact. The file matches its fingerprint exactly." : "This file has changed since it was indexed.");
    }, "quiet", "verify"),
    mk("Analyse again", async () => {
      await api("retry-ai", { hash });
      toast("Queued for analysis");
    }, "quiet", "again"),
  );
  if (onDisk) {
    state.viewerKeys.trash = async () => {
      if (await trashItems({ hashes: [hash], name: filename(onDisk.path) })) await afterTrash([hash], true);
    };
    const t = mk(L("Move to Trash"), state.viewerKeys.trash, "quiet trash-btn", "trash");
    t.title = L("Move to Trash (⌘⌫)");
    actions.append(t);
  }
  act.append(actions);
  panel.append(act);
}

/* ---------- Move to Trash ---------- */
/** Confirm, then move files to the system Trash. `hashes`: every copy of those items;
    `paths`: single copies. Returns true when something was moved. */
async function trashItems({ hashes = [], paths = [], name = "" }) {
  const plan = await api("trash", { hashes, paths });
  const n = plan.files.length;
  const lib = plan.protected.length ? ` ${plan.protected.length === 1 ? "One copy is" : `${plan.protected.length} copies are`} inside a Photos or Photo Booth library and stays there; remove it in that app.` : "";
  if (!n) {
    toast(lib.trim() || "Nothing to move: the files are no longer on disk.");
    return false;
  }
  const items = new Set(plan.files.map((f) => f.hash)).size;
  const title = n === 1 ? `Move “${name || filename(plan.files[0].path)}” to the Trash?` : items === 1 ? `Move all ${n} copies to the Trash?` : `Move ${n} files to the Trash?`;
  const copies = items === 1 && n > 1 ? `It is stored in ${n} places; every copy goes. ` : items > 1 && n > items ? `${items} items, ${n} files including copies. ` : "";
  const body = `${copies}${size(plan.bytes)} will be moved to the Trash. You can put ${n === 1 ? "it" : "them"} back from there until the Trash is emptied; names and tags are kept.${lib}`;
  if (!(await ask(title, body, "Move to Trash", true))) return false;
  const r = await api("trash", { hashes, paths, execute: true });
  if (r.failed.length) toast(`${r.trashed} moved to the Trash; ${r.failed.length} couldn't be: ${r.failed[0].error}`);
  else toast(r.trashed === 1 ? "Moved to the Trash" : `${r.trashed} files moved to the Trash`);
  return r.trashed > 0;
}
/** After items left the library: drop them from the wall and the viewer. */
async function afterTrash(hashes, fromViewer) {
  const gone = new Set(hashes);
  for (const h of gone) {
    document.querySelector(`.tile[data-hash="${h}"]`)?.remove();
    state.selected.delete(h);
  }
  updateSelection();
  if (fromViewer) {
    const i = state.viewerIndex;
    const still = await api("detail?hash=" + encodeURIComponent(hashes[0])).catch(() => null);
    if (still && still.paths?.some((p) => p.present)) return renderPanel(hashes[0]);
    state.items.splice(i, 1);
    if (state.items.length) await openViewer(Math.min(i, state.items.length - 1));
    else $("viewer").close();
  } else state.items = state.items.filter((x) => !gone.has(x.hash));
  status();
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
      settingsDirty(true);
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
    else if (f.type === "number" && typeof cfg[f.name] === "number") {
      // Stored as f32: show 0.38, not 0.379999…
      const places = (f.step.split(".")[1] || "").length;
      f.value = String(Number(cfg[f.name].toFixed(places)));
    } else f.value = cfg[f.name] ?? "";
  }
  renderRoots();
  renderModels();
  renderDrives();
  settingsDirty(false);
  requestAnimationFrame(settingsSpy);
}
/* ---------- More AI: models downloaded on request (src/models.rs) ---------- */
const MODEL_INFO = {
  meaning: ["Search by meaning", "Describe what you're looking for, like “dog on a beach at sunset”, and find the photos that show it, whatever their tags say. Uses about 1.6 GB of memory while you search."],
  speech: ["Search what's said in videos", "Listens to the first ten minutes of each video and writes down what's said, so you can search for it. About 1 second per 30 seconds of sound."],
  describe: ["Photo descriptions", "Writes a few sentences about each photo, like “a woman sitting on a boat holding a paddle”. Search finds its words, and screen readers read it aloud. About 3 seconds a photo, after tagging."],
  readplus: ["Sharper text reading", "A larger text reader for signs, posters and stylised lettering. It finds more words but is five times slower; pictures where text was found are read again with it."],
  cutout: ["Remove background", "The photo editor's Remove background tool. Also downloaded the first time you use it."],
};
let modelTimer = 0;
async function renderModels() {
  clearTimeout(modelTimer);
  const box = $("modelList");
  if (!box) return;
  let list;
  try {
    list = await api("models");
  } catch (e) {
    box.replaceChildren(el("div", "card-row", e.message));
    return;
  }
  box.replaceChildren();
  for (const m of list) {
    const [title, about] = MODEL_INFO[m.id] || [m.title, ""];
    const row = el("div", "card-row model-row");
    const text = el("span", "rt");
    text.append(el("b", "", title), el("small", "", about));
    const act = el("span", "model-act");
    const btn = (label, cls, fn) => {
      const b = el("button", cls, label);
      b.type = "button";
      b.onclick = guard(async () => {
        await fn();
        renderModels();
      });
      act.append(b);
    };
    if (m.downloading) {
      const pct = m.bytes ? Math.min(100, Math.round((m.done / m.bytes) * 100)) : 0;
      const bar = el("span", "model-prog");
      const fill = el("i");
      fill.style.width = pct + "%";
      bar.append(fill);
      act.append(el("small", "model-size", `${mbOf(m.done)} of ${mbOf(m.bytes)} MB`), bar);
      btn("Stop", "quiet", () => api("models/stop", {}));
    } else if (m.installed) {
      act.append(el("small", "model-on", "On"));
      if (m.removable) btn("Remove", "quiet", async () => {
        if (await ask(`Remove ${title}?`, `Frees ${mbOf(m.bytes)} MB. You can download it again any time.`, "Remove", true)) await api("models/remove", { id: m.id });
      });
    } else {
      if (m.queued) act.append(el("small", "model-size", "Waiting"));
      else act.append(el("small", "model-size", `${mbOf(m.bytes)} MB`));
      if (m.error) text.append(el("small", "model-err", m.error));
      btn(m.error ? "Try again" : "Download", "primary", () => api("models/download", { id: m.id }));
    }
    row.append(text, act);
    box.append(row);
  }
  if (list.some((m) => m.downloading || m.queued)) modelTimer = setTimeout(() => !$("settings").hidden && renderModels(), 700);
  else status();
}
/** The floating save bar shows only while there are unsaved changes. */
function settingsDirty(on) {
  $("setSave").hidden = !on;
  $("saveNote").textContent = "Unsaved changes";
}
$("settingsForm").addEventListener("input", (e) => e.target.name && settingsDirty(true));
$("settingsForm").addEventListener("change", (e) => e.target.name && settingsDirty(true));
$("setRevert").onclick = guard(renderSettings);
// Category list: jump to a group, and follow along while scrolling.
$("setNav").addEventListener("click", (e) => {
  const a = e.target.closest("a[data-set]");
  if (!a) return;
  e.preventDefault();
  $("set-" + a.dataset.set).scrollIntoView({ behavior: "smooth", block: "start" });
});
function settingsSpy() {
  if ($("settings").hidden) return;
  const line = innerHeight * 0.3;
  const groups = [...document.querySelectorAll(".set-group")];
  const atEnd = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
  let cur = groups[0];
  for (const g of groups) if (g.getBoundingClientRect().top <= line) cur = g;
  if (atEnd) cur = groups[groups.length - 1];
  document.querySelectorAll("#setNav a").forEach((a) => a.classList.toggle("on", "set-" + a.dataset.set === cur.id));
}
addEventListener("scroll", settingsSpy, { passive: true });
async function saveRoots(roots, scan) {
  await api("config", { roots });
  state.config = await api("config");
  if (scan) await api("scan", {});
  toast(scan ? "Folder added. Finding photos now." : "Saved");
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
  if (v.text) add("Text read", v.text.available ? `${v.text.read.toLocaleString()} of ${v.text.total.toLocaleString()} pictures` : "Model missing", v.text.available);
  add("Analysis errors", s.ai_errors.toLocaleString(), s.ai_errors === 0);
  const list = $("errorList");
  list.replaceChildren();
  const files = errors.files || [];
  const btn = (label, fn, cls = "quiet") => {
    const b = el("button", cls, label);
    b.type = "button";
    b.onclick = guard(async () => {
      b.disabled = true;
      try {
        await fn();
      } finally {
        b.disabled = false;
      }
    });
    return b;
  };
  const retry = async (body, note) => {
    await api("errors/retry", body);
    toast(note);
    await renderDiagnostics();
    status();
  };
  if (files.length > 1)
    list.append(btn("Retry all", () => retry({ files: true }, "Looking again. Anything still unreadable will show up here.")));
  if (!files.length) list.append(el("p", "note", "None"));
  if (files.some((e) => e.protected)) {
    const tip = el("div", "err-tip");
    tip.append(
      el("p", "", "macOS keeps some folders private, such as the Photos and Photo Booth libraries. To include them, give Tags Full Disk Access, then choose Retry. Otherwise choose Ignore and Tags will stop trying."),
      btn("Open Privacy Settings", () => api("privacy", {})),
    );
    list.append(tip);
  }
  for (const e of files) {
    const row = el("div", "err");
    const text = el("div", "err-text");
    text.append(el("b", "", e.path), el("span", "", e.protected ? "macOS doesn't allow Tags to read this folder" : e.message));
    const acts = el("div", "err-actions");
    acts.append(
      btn("Retry", () => retry({ path: e.path }, "Looking again")),
      btn("Ignore", async () => {
        const r = await api("errors/ignore", { path: e.path });
        toast(r.removed ? `Ignored. ${plural(r.removed, "file")} from there left the library; nothing on disk changed.` : "Ignored. Tags won't scan it again.");
        tiles.clear();
        await renderDiagnostics();
        status();
      }),
    );
    row.append(text, acts);
    list.append(row);
  }
  const ai = $("aiErrorList");
  ai.replaceChildren();
  const analysis = errors.analysis || [];
  $("aiErrorsTitle").hidden = ai.hidden = !analysis.length;
  if (analysis.length > 1) ai.append(btn("Retry all", () => retry({ analysis: true }, "Queued for analysis")));
  const ignore = async (path, what) => {
    const r = await api("errors/ignore", { path });
    toast(r.removed ? `Ignored ${what}. ${plural(r.removed, "file")} left the library; nothing on disk changed.` : `Ignored ${what}. Tags won't scan it again.`);
    tiles.clear();
    await renderDiagnostics();
    status();
  };
  if (analysis.some((e) => /not permitted|os error 1\)/.test(e.message))) {
    const tip = el("div", "err-tip");
    tip.append(
      el("p", "", "These files are in folders macOS keeps private. Give Tags Full Disk Access and choose Retry, or ignore the folder to take its files out of the library (nothing on disk is changed)."),
      btn("Open Privacy Settings", () => api("privacy", {})),
    );
    ai.append(tip);
  }
  // Grouped by the folder to ignore: a Photos or Photo Booth library counts as one.
  const groups = new Map();
  for (const e of analysis) {
    const k = e.folder || "";
    if (!groups.has(k)) groups.set(k, []);
    groups.get(k).push(e);
  }
  for (const [folder, items] of groups) {
    const group = el("div", "err-group");
    if (folder) {
      const head = el("div", "err err-head");
      const text = el("div", "err-text");
      text.append(el("b", "", folder), el("span", "", plural(items.length, "file") + " couldn't be analysed"));
      const acts = el("div", "err-actions");
      acts.append(
        btn("Retry these", async () => {
          for (const e of items) await api("errors/retry", { hash: e.hash });
          toast("Queued for analysis");
          await renderDiagnostics();
        }),
        btn("Ignore folder", () => ignore(folder, "the folder")),
      );
      head.append(text, acts);
      group.append(head);
    }
    for (const e of items) {
      const row = el("div", "err err-child");
      const text = el("div", "err-text");
      const rel = folder && e.path.startsWith(folder + "/") ? e.path.slice(folder.length + 1) : e.path || e.hash.slice(0, 12);
      text.append(el("b", "", rel), el("span", "", /not permitted|os error 1\)/.test(e.message) ? "macOS doesn't allow Tags to read this file" : e.message));
      const acts = el("div", "err-actions");
      acts.append(btn("Retry", () => retry({ hash: e.hash }, "Queued for analysis")));
      if (e.path) acts.append(btn("Ignore", () => ignore(e.path, "the file")));
      row.append(text, acts);
      group.append(row);
    }
    ai.append(group);
  }
  const ign = $("ignoredList");
  ign.replaceChildren();
  const ignored = errors.ignored || [];
  $("ignoredTitle").hidden = ign.hidden = !ignored.length;
  for (const p of ignored) {
    const row = el("div", "err");
    const text = el("div", "err-text");
    text.append(el("b", "", p));
    const acts = el("div", "err-actions");
    acts.append(
      btn("Stop ignoring", async () => {
        await api("errors/ignore", { path: p, undo: true });
        toast("Tags will scan it again and bring its files back");
        await renderDiagnostics();
      }),
    );
    row.append(text, acts);
    ign.append(row);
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
/** The last few searches, newest first; only RECENT_MAX are kept. */
const RECENT_MAX = 4;
function recent() {
  try {
    const v = JSON.parse(localStorage.getItem("tagsRecent") || "[]");
    return Array.isArray(v) ? v.slice(0, RECENT_MAX) : [];
  } catch {
    return [];
  }
}
function saveRecent(list) {
  try {
    if (list.length) localStorage.setItem("tagsRecent", JSON.stringify(list.slice(0, RECENT_MAX)));
    else localStorage.removeItem("tagsRecent");
  } catch {}
}
function remember(q) {
  if (q) saveRecent([q, ...recent().filter((x) => x !== q)]);
}
function forget(q) {
  saveRecent(q === undefined ? [] : recent().filter((x) => x !== q));
  suggest();
  $("pq").focus();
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
      const r = await fetch("/api/suggest?q=" + encodeURIComponent(q), { signal: pal.ctrl.signal });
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
    const clear = el("button", "p-clear", "Clear");
    clear.type = "button";
    clear.title = "Forget all recent searches";
    clear.onclick = () => forget();
    g.firstChild.append(clear);
    for (const r of d.recent) {
      const row = el("div", "p-recent");
      const b = el("button", "p-row");
      b.append(svg('<circle cx="12" cy="12" r="8"/><path d="M12 8v4l2.5 2"/>'), el("span", "", r));
      const x = el("button", "p-forget");
      x.type = "button";
      x.title = `Remove “${r}” from recent searches`;
      x.setAttribute("aria-label", x.title);
      x.append(svg('<path d="M7 7l10 10M17 7 7 17"/>'));
      x.onclick = (e) => {
        e.stopPropagation();
        forget(r);
      };
      row.append(add(b, () => { $("pq").value = r; suggest(); }), x);
      row.dataset.recent = r;
      g.append(row);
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
  if (q && state.meaningOn && q.length >= 3) {
    const g = group("By meaning");
    g.classList.add("p-meaning");
    const grid = el("div", "p-grid");
    grid.append(el("div", "p-wait", "Looking…"));
    g.append(grid);
    meaningPeek(q, grid, (hash) => go(() => searchAll(q, hash, true)), add);
  }
  if (q) {
    const b = el("button", "p-row");
    b.append(el("span", "", `All results for “${q}”`));
    body.append(add(b, go(() => searchAll(q))));
  }
  if (!pal.items.length) body.append(el("div", "palette-empty", q ? "No matches" : "Start typing"));
  select(0);
}
/** The palette's "By meaning" row: a short pause after typing, then the closest photos. */
let peekTimer = 0;
function meaningPeek(q, grid, open, add) {
  clearTimeout(peekTimer);
  peekTimer = setTimeout(async () => {
    let r;
    try {
      r = await api("meaning", { q, limit: 8 });
    } catch (e) {
      grid.replaceChildren(el("div", "p-wait", e.message));
      return;
    }
    if (pal.q !== q) return;
    grid.replaceChildren();
    if (!r.items.length || r.near) {
      grid.append(el("div", "p-wait", "Nothing looks like that"));
      return;
    }
    // Added after the rows above, so the highlighted row stays where it was.
    for (const it of r.items) {
      const b = el("button");
      b.title = filename(it.path);
      b.append(image(it.hash, {}, ""));
      grid.append(add(b, open(it.hash)));
    }
  }, 220);
}
function select(i) {
  if (i < 0 || !pal.items.length) return;
  pal.items[pal.sel]?.node.classList.remove("sel");
  pal.sel = Math.min(i, pal.items.length - 1);
  const n = pal.items[pal.sel].node;
  n.classList.add("sel");
  n.scrollIntoView({ block: "nearest" });
}
async function searchAll(q, openHash, meaning) {
  state.q = q;
  // Undecided: Every word first, By meaning when nothing has every word (loadMore).
  state.meaning = meaning;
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
  // ⇧⌫ on a highlighted recent search forgets it.
  const cur = pal.items[pal.sel]?.node.closest?.(".p-recent");
  if (e.key === "Backspace" && e.shiftKey && cur) {
    e.preventDefault();
    return forget(cur.dataset.recent);
  }
  if (e.key === "Escape") {
    e.preventDefault();
    $("palette").close();
    return;
  }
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
$("shortcut").textContent = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘K" : "Ctrl K";

/* ---------- appearance ---------- */
const THEMES = [
  ["graphite", "Graphite", "Warm charcoal"],
  ["ink", "Ink", "Deep blue night"],
  ["forest", "Forest", "Quiet green dark"],
  ["paper", "Paper", "Light and calm"],
];
/** Each card is a miniature window drawn with the theme's own colours (data-theme on the preview). */
/* ---------- hidden-content check ---------- */
const METHOD_NAMES = {
  structure: "File structure", metadata: "Metadata", polyglot: "Two formats in one", "chi-square": "Chi-square test",
  "rs-spa-ws": "RS · SPA · WS", palette: "Palette", message: "Read out", jsteg: "JSteg test", f5: "F5 calibration",
  jpeg: "JPEG", audio: "Sound", frames: "Video frames",
};
function payloadText(f) {
  if (f.payload == null) return "";
  if (f.unit === "bytes") return size(f.payload);
  return `${(f.payload * 100).toFixed(f.payload < 0.1 ? 1 : 0)}% of the ${f.unit.replace(/^share of (the )?/, "")}`;
}
async function inspectItem(hash, path) {
  const body = $("inspectBody");
  body.replaceChildren(el("p", "note", `Reading ${filename(path)}…`));
  $("inspectDialog").showModal();
  let r;
  try {
    r = await api("inspect", { hash });
  } catch (e) {
    body.replaceChildren(el("p", "note", e.message));
    return;
  }
  const pct = Math.round(r.likelihood * 100);
  const level = r.likelihood >= 0.85 ? "high" : r.likelihood >= 0.5 ? "mid" : r.likelihood >= 0.2 ? "low" : "none";
  const head = el("div", "inspect-head " + level);
  const meter = el("div", "inspect-meter");
  meter.style.setProperty("--p", pct + "%");
  head.append(el("b", "", r.verdict), el("span", "", `${pct}% likely something is hidden · ${r.kind}, ${size(r.size)}`), meter);
  const list = el("ul", "inspect-list");
  for (const f of r.findings) {
    const li = el("li", "inspect-" + f.level);
    const text = el("div");
    const title = el("b", "", f.title);
    text.append(title);
    const facts = [METHOD_NAMES[f.method] || f.method];
    const p = payloadText(f);
    if (p && f.level !== "info") facts.push(`about ${p}`);
    if (f.false_alarms != null && f.level !== "info") facts.push(f.false_alarms === 0 ? "no false alarms on the test set" : `${(f.false_alarms * 100).toFixed(1)}% false alarms on the test set`);
    text.append(el("small", "inspect-facts", facts.join(" · ")), el("span", "", f.detail));
    li.append(text);
    if ((f.offset != null && f.length) || f.recipe) {
      const x = el("button", "mini", "Extract…");
      x.type = "button";
      x.title = f.recipe ? "Read the hidden data out and save it as a new file" : `Copy ${size(f.length)} starting at byte ${f.offset} into a new file`;
      x.onclick = guard(async () => {
        const dir = await pickFolder("Save the extracted data in…");
        if (!dir) return;
        const out = await api("inspect/extract", { hash, finding: f, dir });
        toast(`Extracted to ${filename(out.path)}`);
      });
      li.append(x);
    }
    list.append(li);
  }
  body.replaceChildren(head, list, el("p", "note", `Checked ${r.scanned}. The file was only read, never changed. ${r.limits}`));
}
/** Checks many items in the background and follows the progress. */
async function scanHidden(body, what) {
  const r = await api("hidden/scan", body);
  const d = $("hiddenScanDialog");
  $("hiddenScanShow").hidden = true;
  $("hiddenScanStop").hidden = false;
  d.showModal();
  const bar = $("hiddenScanBar");
  const tick = async () => {
    const p = await api("hidden/progress");
    const pct = p.total ? Math.round((100 * p.done) / p.total) : 100;
    bar.style.setProperty("--p", pct + "%");
    $("hiddenScanText").textContent = p.running
      ? `${p.done} of ${plural(p.total, "item")} in ${what}${p.flagged ? `, ${p.flagged} flagged` : ""}${p.current ? ` · ${p.current}` : ""}`
      : `Checked ${p.done} of ${plural(p.total, "item")}: ${p.flagged ? plural(p.flagged, "item") + " flagged" : "nothing hidden found"}.${p.stopping ? " Stopped." : ""}`;
    if (p.running && d.open) setTimeout(tick, 700);
    else {
      $("hiddenScanStop").hidden = true;
      $("hiddenScanShow").hidden = !p.flagged;
    }
  };
  if (r.total) tick();
  else $("hiddenScanText").textContent = "Nothing to check.";
}
$("hiddenScanStop").onclick = guard(() => api("hidden/stop", {}));
$("hiddenScanShow").onclick = guard(async () => {
  $("hiddenScanDialog").close();
  await searchAll("hidden:yes", null, false);
});
$("checkHidden").onclick = guard(() => {
  const all = state.selected.size >= state.items.length && !state.done;
  // Everything selected in a longer list: check the whole list, not just what's loaded.
  if (all) return scanHidden({ filter: { ...filterBody(), offset: 0, limit: 1000000 } }, "these results");
  return scanHidden({ hashes: [...state.selected] }, "the selection");
});

/* ---------- colours ---------- */
const NAMED = {
  black: "#000000", white: "#ffffff", gray: "#808080", silver: "#c0c0c0", charcoal: "#36454f",
  red: "#e53935", maroon: "#800000", crimson: "#dc143c", coral: "#ff7f50", salmon: "#fa8072",
  orange: "#ff9800", amber: "#ffbf00", gold: "#ffd700", yellow: "#ffeb3b", beige: "#f5f5dc",
  cream: "#fffdd0", ivory: "#fffff0", khaki: "#c3b091", tan: "#d2b48c", brown: "#795548",
  chocolate: "#7b3f00", olive: "#808000", lime: "#cddc39", green: "#4caf50", "forest green": "#228b22",
  mint: "#98ff98", teal: "#008080", turquoise: "#40e0d0", cyan: "#00bcd4", "sky blue": "#87ceeb",
  blue: "#2196f3", navy: "#000080", indigo: "#3f51b5", lavender: "#e6e6fa", purple: "#9c27b0",
  violet: "#8f00ff", magenta: "#ff00ff", pink: "#f48fb1", "hot pink": "#ff69b4", rose: "#ff007f",
};
const rgbOf = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
/** A colour written as hex, rgb(), hsl() or its nearest common name. */
function colorAs(hex, format) {
  const [r, g, b] = rgbOf(hex);
  if (format === "rgb") return `rgb(${r}, ${g}, ${b})`;
  if (format === "hsl") {
    const [R, G, B] = [r / 255, g / 255, b / 255];
    const max = Math.max(R, G, B), min = Math.min(R, G, B), l = (max + min) / 2, d = max - min;
    let h = 0;
    const sat = d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1));
    if (d) h = max === R ? ((G - B) / d) % 6 : max === G ? (B - R) / d + 2 : (R - G) / d + 4;
    return `hsl(${Math.round(((h * 60) + 360) % 360)}, ${Math.round(sat * 100)}%, ${Math.round(l * 100)}%)`;
  }
  if (format === "name") {
    let best = "", dist = Infinity;
    for (const [n, h] of Object.entries(NAMED)) {
      const [x, y, z] = rgbOf(h);
      // Weighted RGB distance, closer to how eyes judge colour than plain RGB.
      const dd = 2 * (x - r) ** 2 + 4 * (y - g) ** 2 + 3 * (z - b) ** 2;
      if (dd < dist) [best, dist] = [n, dd];
    }
    return best;
  }
  return hex.toUpperCase();
}
/** Clipboard: the async API where the web view allows it, else the classic copy command. */
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch {}
  const t = Object.assign(document.createElement("textarea"), { value: text });
  t.style.cssText = "position:fixed;opacity:0;pointer-events:none";
  document.body.append(t);
  t.select();
  const ok = document.execCommand("copy");
  t.remove();
  if (!ok) throw new Error("Couldn't copy to the clipboard");
}

/* ---------- preferences kept in this window (like the theme) ---------- */
const prefs = (() => {
  let v = {};
  try {
    v = JSON.parse(localStorage.getItem("tagsPrefs") || "{}") || {};
  } catch {}
  return {
    get: (k, d) => (v[k] === undefined ? d : v[k]),
    set(k, x) {
      v[k] = x;
      try {
        localStorage.setItem("tagsPrefs", JSON.stringify(v));
      } catch {}
    },
  };
})();
const NAV_ITEMS = [
  ["images", "Photos"],
  ["videos", "Videos"],
  ["people", "People"],
  ["events", "Events"],
  ["duplicates", "Duplicates"],
  ["missing", "Moved or deleted"],
];
/** A small segmented control. */
function seg(host, options, current, onPick) {
  host.replaceChildren(
    ...options.map(([value, label]) => {
      const b = el("button", value === current ? "on" : "", label);
      b.type = "button";
      b.setAttribute("role", "radio");
      b.setAttribute("aria-checked", value === current);
      b.onclick = () => {
        onPick(value);
        seg(host, options, value, onPick);
      };
      return b;
    }),
  );
}
/** Sidebar sections: shown, shown on hover, or hidden behind More. */
function applyNav() {
  const modes = prefs.get("nav", {});
  let hidden = 0;
  for (const [view] of NAV_ITEMS) {
    const b = document.querySelector(`.nav button[data-view="${view}"]`);
    if (!b) continue;
    const m = modes[view] || "show";
    b.classList.toggle("nav-hover", m === "hover");
    b.classList.toggle("nav-hidden", m === "hide");
    if (m === "hide") hidden++;
  }
  $("navMore").hidden = !hidden;
  $("navMore").querySelector("span").textContent = $("nav").classList.contains("reveal") ? "Less" : `More (${hidden})`;
}
$("navMore").onclick = () => {
  $("nav").classList.toggle("reveal");
  applyNav();
};
function renderPrefs() {
  $("prefMemories").checked = prefs.get("memories", true);
  $("prefMemories").onchange = () => {
    prefs.set("memories", $("prefMemories").checked);
    state.memoriesFor = null;
  };
  const modes = prefs.get("nav", {});
  $("navPrefs").replaceChildren(
    ...NAV_ITEMS.map(([view, label]) => {
      const row = el("div", "card-row");
      const host = el("span", "seg");
      host.setAttribute("role", "radiogroup");
      host.setAttribute("aria-label", label);
      seg(host, [["show", "Shown"], ["hover", "On hover"], ["hide", "Hidden"]], modes[view] || "show", (m) => {
        const next = { ...prefs.get("nav", {}), [view]: m };
        prefs.set("nav", next);
        applyNav();
      });
      const rt = el("span", "rt");
      rt.append(el("b", "", label));
      row.append(rt, host);
      return row;
    }),
  );
  seg($("colorCopy"), [["hex", "Hex"], ["rgb", "RGB"], ["hsl", "HSL"], ["name", "Name"]], prefs.get("colorCopy", "hex"), (f) => prefs.set("colorCopy", f));
  api("hidden/summary")
    .then((r) => {
      if (r.checked || r.left) $("hiddenSummary").textContent = `${plural(r.checked, "item")} checked${r.left ? ` (${r.left} still to go)` : ""}, ${plural(r.flagged, "item")} flagged. hidden:yes in the search box lists what was flagged.`;
    })
    .catch(() => {});
  api("autostart").then((r) => ($("autostart").checked = !!r.on)).catch(() => {});
}
$("hiddenLibrary").onclick = guard(() => scanHidden({ filter: {} }, "the library"));
function renderThemes() {
  const current = document.documentElement.dataset.theme || "graphite";
  $("themes").replaceChildren(
    ...THEMES.map(([id, name, note]) => {
      const b = el("button", "theme" + (id === current ? " on" : ""));
      b.type = "button";
      b.setAttribute("aria-pressed", id === current);
      const pv = el("span", "tp");
      pv.dataset.theme = id;
      const rail = el("span", "tp-rail");
      rail.append(el("i", "tp-logo"), el("i", "tp-nav on"), el("i", "tp-nav"), el("i", "tp-nav"), el("i", "tp-nav"));
      const main = el("span", "tp-main");
      const grid = el("span", "tp-grid");
      for (let i = 0; i < 6; i++) grid.append(el("i", "tp-tile t" + i));
      main.append(el("i", "tp-search"), el("span", "tp-chips"), grid);
      main.querySelector(".tp-chips").append(el("i", "on"), el("i"), el("i"));
      pv.append(rail, main);
      const label = el("span", "theme-label");
      label.append(el("b", "", name), el("span", "", note));
      b.append(pv, label);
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
window.addEventListener(
  "scroll",
  () => {
    state.scrollAt = Date.now();
    $("topbar").classList.toggle("scrolled", window.scrollY > 4);
  },
  { passive: true },
);

/* ---------- wiring ---------- */
document.querySelectorAll("[data-view]").forEach((b) =>
  b.addEventListener("click", (e) => {
    e.preventDefault();
    show(b.dataset.view).catch((err) => toast(err.message));
  }),
);
document.querySelectorAll("[data-close]").forEach((b) => (b.onclick = () => $(b.dataset.close).close()));
$("sort").onchange = guard(refresh);
$("filters").onchange = guard(async () => {
  renderActiveFilters();
  loadMemories();
  await refresh();
});
$("filtersBtn").onclick = () => {
  const f = $("filters");
  f.hidden = !f.hidden;
  $("filtersBtn").setAttribute("aria-expanded", String(!f.hidden));
};
$("clear").onclick = guard(clearAll);
$("scan").onclick = guard(async () => {
  await api("scan", {});
  toast("Looking for new and changed files");
  setTimeout(status, 400);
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
  if (body.allow_remote && !state.config.allow_remote && !(await ask("Allow a remote endpoint?", "A remote service will receive reduced copies of your photos.", "Allow"))) return;
  await api("config", body);
  state.config = await api("config");
  settingsDirty(false);
  toast("Settings saved. Changes apply right away.");
});
$("browse").onclick = guard(async () => {
  const path = await pickFolder("Add a folder to your library");
  if (!path) return;
  if (!state.roots.includes(path)) state.roots.push(path);
  renderRoots();
  // Start right away: discovery is cheap, so there is no reason to wait for Save.
  await saveRoots(state.roots, true);
});
$("addFolderTop").onclick = guard(addFolder);
$("parent").onclick = guard(() => browse(null, browseAt.parent));
$("choose").onclick = guard(async () => {
  $("browseDialog").close();
  if (browseDone) await browseDone(browseAt.path);
});
$("autostart").onchange = async () => {
  const box = $("autostart");
  const on = box.checked;
  box.disabled = true;
  try {
    await api("autostart", { action: on ? "install" : "remove" });
    toast(on ? "Tags will open when you log in" : "Tags won't open at login");
  } catch (e) {
    box.checked = !on;
    toast(e.message || String(e));
  } finally {
    box.disabled = false;
  }
};
/* ---------- updates (src/update.rs) ---------- */
const openLink = (url) => url && hasNative && native("open-url", { url });
const mbOf = (n) => Math.round(n / 1048576).toLocaleString();
function ago(t) {
  const s = Date.now() / 1000 - t;
  return s < 90 ? "just now" : s < 5400 ? `${Math.round(s / 60)} minutes ago` : s < 129600 ? `${Math.round(s / 3600)} hours ago` : `${Math.round(s / 86400)} days ago`;
}
function showUpdate(u) {
  const latest = (u.latest || "").replace(/^v/, "");
  const rate = u.bytes_per_second;
  const seconds = rate ? Math.ceil((u.total - u.done) / rate) : 0;
  const speed = rate >= 1048576 ? (rate / 1048576).toFixed(1) + " MB/s" : Math.ceil(rate / 1024) + " KB/s";
  const eta = seconds < 60 ? seconds + "s" : Math.ceil(seconds / 60) + " min";
  const transfer = seconds > 0 ? ` · ${speed} · about ${eta} left` : "";
  const notes = {
    dev: "A development build doesn't update itself. Pull the latest source and build it.",
    off: "Updates are turned off for this run (TAGS_NO_UPDATE).",
    idle: "Tags will check for a new version shortly.",
    checking: "Checking GitHub for a new version…",
    current: `Tags ${u.version} is the latest version${u.checked ? `. Checked ${ago(u.checked)}` : ""}.`,
    available: `Tags ${latest} is out. ${u.message || ""}`,
    downloading: `Downloading Tags ${latest}: ${mbOf(u.done)} of ${mbOf(u.total)} MB${transfer}`,
    preparing: `Checking Tags ${latest} before it's installed…`,
    ready: `Tags ${latest} is downloaded and checked. It's installed when Tags restarts.`,
    error: u.message || "The last check didn't work. Tags will try again later.",
  };
  let note = notes[u.state] || "";
  if (u.message && !["available", "error"].includes(u.state)) note += " " + u.message;
  $("updNote").textContent = note.trim();
  const btn = $("updBtn");
  btn.hidden = u.state === "dev" || u.state === "off";
  btn.textContent = u.state === "ready" ? "Restart now" : u.state === "available" ? "Download" : "Check now";
  btn.classList.toggle("primary", u.state === "ready" || u.state === "available");
  btn.disabled = ["checking", "downloading", "preparing"].includes(u.state);
  btn.dataset.state = u.state;
  $("updPage").hidden = !u.page || !["available", "ready", "downloading", "preparing"].includes(u.state);
  $("updReady").hidden = u.state !== "ready";
  $("updReadyNote").textContent = `Tags ${latest}`;
  // Say once that an update went in.
  if (u.updated && prefs.get("updatedTo", "") !== u.version) {
    prefs.set("updatedTo", u.version);
    toast(`Tags was updated to ${u.version}`);
  }
  state.update = u;
}
async function restartForUpdate() {
  if (!(await ask("Restart Tags now?", `Tags ${(state.update?.latest || "").replace(/^v/, "")} goes in while Tags is closed, then Tags opens again. Indexing carries on where it left off.`, "Restart"))) return;
  await api("update/restart", {});
}
$("updBtn").onclick = guard(async () => {
  const s = $("updBtn").dataset.state;
  if (s === "ready") return restartForUpdate();
  if (s === "available") return openLink(state.update.page);
  await api("update/check", {});
  setTimeout(status, 600);
});
$("updReady").onclick = guard(restartForUpdate);
// Links to the website, changelog, source and Sponsor page open in the browser.
document.querySelectorAll("a.ext").forEach((a) => {
  a.target = "_blank";
  a.rel = "noopener";
  a.onclick = (e) => {
    if (!hasNative) return;
    e.preventDefault();
    openLink(a.href);
  };
});
$("updPage").onclick = (e) => {
  e.preventDefault();
  openLink(state.update?.page);
};
$("retry").onclick = guard(async () => {
  await api("retry-ai", {});
  toast("Failed items queued again");
});
$("stop").onclick = guard(async () => {
  if (!(await ask("Quit Tags?", "Indexing stops until you open Tags again.", "Quit", true))) return;
  await api("stop", {});
});
$("clearSelection").onclick = () => {
  state.selected.clear();
  document.querySelectorAll(".tile.selected").forEach((t) => t.classList.remove("selected"));
  updateSelection();
};
$("trashSelected").onclick = guard(async () => {
  const hashes = [...state.selected];
  if (await trashItems({ hashes })) await afterTrash(hashes, false);
});
$("organize").onclick = () => {
  plan = null;
  $("plan").replaceChildren();
  $("execute").disabled = true;
  $("orgCount").textContent = plural(state.selected.size, "item");
  $("organizeDialog").showModal();
};
$("pickDest").onclick = guard(async () => {
  const path = await pickFolder("Choose where to put the files");
  if (!path) return;
  $("organizeForm").elements.destination.value = path;
  plan = null;
  $("execute").disabled = true;
});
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
  if (!(await ask(`${verb} ${plural(plan.hashes.length, "file")}?`, `To ${plan.destination}`, verb, plan.operation === "move"))) return;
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
  zoom.attach(null);
  $("stage").classList.remove("zoomed");
  $("stageMedia").replaceChildren();
});
// Escape while zoomed returns to fit first; a second Escape closes the viewer.
$("viewer").addEventListener("cancel", (e) => {
  if (zoom.target > 1) {
    e.preventDefault();
    zoom.reset();
  }
});
$("stage").addEventListener("click", (e) => {
  if (e.target === $("stage") || e.target === $("stageMedia")) $("viewer").close();
});
document.addEventListener("keydown", (e) => {
  if (typeof editorKey === "function" && editorKey(e)) return;
  if (typeof videoKey === "function" && videoKey(e)) return;
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
    const f = document.activeElement;
    if (!(f && (f.tagName === "TEXTAREA" || f.tagName === "INPUT"))) {
      e.preventDefault();
      undo().catch((x) => toast(x.message));
      return;
    }
  }
  if (e.key === "Escape" && !$("queue").hidden && !document.querySelector("dialog[open]")) {
    closeQueue();
    return;
  }
  const typingField = ["INPUT", "TEXTAREA", "SELECT"].includes(document.activeElement?.tagName);
  // ⌘⌫ (Delete on other systems): Move to Trash, always after a confirmation.
  if (!typingField && !e.repeat && ((e.metaKey && e.key === "Backspace") || (!e.metaKey && !e.ctrlKey && e.key === "Delete")) && !document.querySelector("dialog.sheet[open]")) {
    if ($("viewer").open && state.viewerKeys?.trash) {
      e.preventDefault();
      guard(state.viewerKeys.trash)();
      return;
    }
    if (!document.querySelector("dialog[open]") && state.selected.size) {
      e.preventDefault();
      $("trashSelected").click();
      return;
    }
  }
  // ⌘C in the viewer copies the picture, unless some text is selected.
  if ($("viewer").open && !typingField && (e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "c" && !String(getSelection()) && !document.querySelector("dialog.sheet[open], dialog.editor[open]")) {
    const it = state.viewerItem;
    if (it?.path && it.kind !== "video") {
      e.preventDefault();
      guard(() => copyPicture({ hash: it.hash }))();
      return;
    }
  }
  if ($("viewer").open && !typingField && !e.metaKey && !e.ctrlKey && !e.altKey && !document.querySelector("dialog.sheet[open]")) {
    const k = state.viewerKeys?.[e.key.toLowerCase()];
    if (k) {
      e.preventDefault();
      guard(k)();
      return;
    }
  }
  if ($("viewer").open && !typingField) {
    if (zoom.target === 1 && e.key === "ArrowLeft") step(-1);
    if (zoom.target === 1 && e.key === "ArrowRight") step(1);
    if (zoom.target > 1 && e.key.startsWith("Arrow")) {
      const d = 80;
      zoom.pan(e.key === "ArrowLeft" ? d : e.key === "ArrowRight" ? -d : 0, e.key === "ArrowUp" ? d : e.key === "ArrowDown" ? -d : 0);
    }
    if (e.key === "+" || e.key === "=") zoom.by(1.5);
    if (e.key === "-" || e.key === "_") zoom.by(1 / 1.5);
    if (e.key === "0") zoom.reset();
    return;
  }
  // Instant search: Command-T, Control-T, Command/Control-K anywhere, or "/" when not typing.
  const k = e.key.toLowerCase();
  const combo = (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && (k === "t" || k === "k");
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
  const tick = async () => {
    await status().catch(() => {});
    // Every second while working, every 3 s when idle, every 10 s with the window hidden.
    setTimeout(tick, document.hidden ? 10000 : state.busy ? 1000 : 3000);
  };
  setTimeout(tick, 1500);
})();

/* ---------- indexing queue ---------- */
const STAGE = { index: "Reading", ai: "Tagging" };
let queueTimer = null;
function openQueue() {
  $("queue").hidden = false;
  requestAnimationFrame(() => $("queue").classList.add("open"));
  renderQueue();
}
function closeQueue() {
  $("queue").classList.remove("open");
  clearTimeout(queueTimer);
  queueTimer = null;
  setTimeout(() => {
    if (!$("queue").classList.contains("open")) $("queue").hidden = true;
  }, 260);
}
function folderOf(p) {
  const parts = (p || "").split(/[\\/]/);
  parts.pop();
  return parts.slice(-2).join("/") || "/";
}
function ago(ms) {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s < 5) return "just now";
  if (s < 60) return `${s}s ago`;
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  return `${Math.round(s / 3600)} h ago`;
}
function pace(perMin) {
  if (!perMin) return "";
  return perMin >= 240 ? `${Math.round(perMin / 60).toLocaleString()}/s` : `${Math.round(perMin)}/min`;
}
function eta(left, perMin) {
  if (!left || !perMin) return "";
  const m = left / perMin;
  if (m < 1) return "under a minute";
  if (m < 60) return `about ${Math.round(m)} min`;
  return `about ${(m / 60).toFixed(m < 600 ? 1 : 0)} h`;
}
function qrow(item, opts = {}) {
  const row = el("div", "q-row" + (opts.cls ? " " + opts.cls : ""));
  const thumb = el("div", "q-thumb" + (item.kind === "video" ? " video" : ""));
  if (item.hash) thumb.append(image(item.hash, {}, ""));
  else thumb.append(svg(item.kind === "video" ? '<rect x="3.5" y="5.5" width="12" height="13" rx="2"/><path d="m15.5 10.5 5-3v9l-5-3"/>' : '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="10" r="1.8"/><path d="m4 17 5-4.5 4 3.5 3-2.5 4 3.5"/>'));
  const text = el("div", "q-text");
  text.append(el("b", "", filename(item.path)), el("span", "", opts.sub ?? folderOf(item.path)));
  row.append(thumb, text);
  if (opts.right) row.append(el("span", "q-right" + (opts.rightCls ? " " + opts.rightCls : ""), opts.right));
  if (item.hash && opts.open) {
    row.classList.add("clickable");
    row.onclick = opts.open;
  }
  return row;
}
async function renderQueue() {
  clearTimeout(queueTimer);
  if ($("queue").hidden) return;
  let q;
  try {
    q = await api("queue");
  } catch (e) {
    $("queueBody").replaceChildren(el("p", "note", e.message));
    queueTimer = setTimeout(renderQueue, 2000);
    return;
  }
  const p = q.progress, w = q.worker || {};
  const now = Date.now();
  const paused = !!w.paused;
  const phase = paused ? "paused" : w.phase || "idle";
  const d = p.discovery || {};
  const indexLeft = q.index_pending, aiLeft = q.ai_pending || 0;
  const label = { discovering: "Finding files", indexing: "Reading files", "AI tagging": "Tagging", "reading text": "Reading text in pictures", idle: "Up to date", paused: "Paused", "waiting for resources": "Waiting for a quieter moment" }[phase] || phase;
  $("queueMeta").textContent = label;

  // Pipeline: three steps, each with its own count and pace.
  const step = (key, name, big, sub, state_) => {
    const s = el("div", "step " + state_);
    s.dataset.step = key;
    const dot = el("span", "step-dot");
    s.append(dot, el("div", "step-name", name), el("div", "step-big", big), el("div", "step-sub", sub));
    return s;
  };
  const discState = d.running ? "now" : d.finished ? "done" : "";
  const idxState = phase === "indexing" ? "now" : indexLeft ? "" : d.finished ? "done" : "";
  const aiState = !q.ai_enabled ? "off" : phase === "AI tagging" ? "now" : aiLeft ? "" : "done";
  $("pipeline").replaceChildren(
    step("discover", "Find", d.running ? d.found.toLocaleString() : (d.found || 0).toLocaleString(), d.running ? `found in ${filename(d.root)}` : d.finished ? `files, checked ${ago(now - d.finished)}` : "not run yet", discState),
    step("index", "Read", indexLeft.toLocaleString(), indexLeft ? `waiting${p.index.per_min ? ` · ${pace(p.index.per_min)}` : ""}${eta(indexLeft, p.index.per_min) ? ` · ${eta(indexLeft, p.index.per_min)}` : ""}` : `all read${p.index.session ? ` · ${p.index.session.toLocaleString()} this session` : ""}`, idxState),
    step("ai", "Tag", q.ai_enabled ? aiLeft.toLocaleString() : "Off", !q.ai_enabled ? "AI is off or not installed" : aiLeft ? `waiting${p.ai.per_min ? ` · ${pace(p.ai.per_min)}` : ""}${eta(aiLeft, p.ai.per_min) ? ` · ${eta(aiLeft, p.ai.per_min)}` : ""}` : `all tagged${p.ai.session ? ` · ${p.ai.session.toLocaleString()} this session` : ""}`, aiState),
  );

  const body = $("queueBody");
  const frag = document.createDocumentFragment();
  const group = (title, note) => {
    const g = el("section", "q-group");
    const h = el("h3", "", title);
    if (note) h.append(el("small", "", note));
    g.append(h);
    frag.append(g);
    return g;
  };
  if (p.active.length) {
    const g = group("Working on", p.active.length > 1 ? `${p.active.length} at once` : "");
    for (const a of p.active.slice().sort((x, y) => x.started - y.started)) {
      g.append(qrow({ path: a.path, hash: a.hash }, { cls: "live", right: `${STAGE[a.stage] || a.stage} · ${((now - a.started) / 1000).toFixed(1)}s` }));
    }
  } else if (d.running) {
    const g = group("Working on");
    g.append(qrow({ path: d.root + "/" }, { sub: `Looking through ${d.root}`, right: `${d.found.toLocaleString()} found`, cls: "live" }));
  }
  if (q.index_upcoming.length) {
    const mix = q.index_mix || {};
    const g = group("Up next to read", `${plural(indexLeft, "file")}${mix.bytes ? `, ${size(mix.bytes)}` : ""}`);
    for (const it of q.index_upcoming.slice(0, 25)) g.append(qrow(it, { right: size(it.size) }));
    if (indexLeft > 25) g.append(el("p", "q-more", `and ${(indexLeft - 25).toLocaleString()} more`));
  }
  if (q.ai_enabled && q.ai_upcoming.length) {
    const g = group("Up next to tag", plural(aiLeft, "item"));
    const grid = el("div", "q-grid");
    for (const it of q.ai_upcoming.slice(0, 18)) {
      const b = el("div", "q-cell");
      b.title = filename(it.path);
      b.append(image(it.hash, {}, ""));
      grid.append(b);
    }
    g.append(grid);
  }
  if (p.recent.length) {
    const g = group("Just finished");
    for (const r of p.recent.slice(0, 20)) {
      g.append(
        qrow({ path: r.path, hash: r.ok ? r.hash : "" }, {
          sub: r.ok ? `${STAGE[r.stage]} · ${r.ms < 1000 ? r.ms + " ms" : (r.ms / 1000).toFixed(1) + " s"} · ${ago(now - r.at)}` : r.error,
          right: r.ok ? "" : "Failed",
          rightCls: "bad",
          cls: r.ok ? "" : "failed",
        }),
      );
    }
  }
  if (!frag.childNodes.length) {
    const e = el("div", "q-empty");
    e.append(el("b", "", "Nothing waiting"), el("span", "", state.config?.roots?.length ? "New and changed files are picked up automatically." : "Add a folder to start."));
    frag.append(e);
  }
  body.replaceChildren(frag);
  $("queuePause").textContent = paused ? "Resume" : "Pause";
  queueTimer = setTimeout(renderQueue, 1000);
}
$("openQueue").onclick = () => ($("queue").hidden ? openQueue() : closeQueue());
$("closeQueue").onclick = closeQueue;
$("queuePause").onclick = guard(async () => {
  await api("pause", { paused: $("queuePause").textContent === "Pause" });
  await status();
  renderQueue();
});
$("queueScan").onclick = guard(async () => {
  await api("scan", {});
  setTimeout(() => {
    renderQueue();
    status();
  }, 300);
});

/* ---------- menu commands from the native app ---------- */
// Windows and Linux have no menu bar: the same shortcuts, with Ctrl.
if (!MAC && hasNative) {
  document.addEventListener("keydown", (e) => {
    if (!e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
    const k = e.key.toLowerCase();
    const cmd = e.shiftKey ? { r: "scan" }[k] : { ",": "settings", j: "queue", o: "add", 1: "library", 2: "people", 3: "events", f: "search", q: "quit" }[k];
    if (!cmd) return;
    e.preventDefault();
    if (cmd === "quit") post("quit");
    else window.tagsCommand(cmd);
  });
}
window.tagsCommand = (what) => {
  const run = {
    undo: () => (ed.open ? editorUndo() : ve.open ? videoUndo() : undo()),
    redo: () => (ed.open ? editorRedo() : ve.open ? videoRedo() : document.execCommand("redo")),
    settings: () => show("settings"),
    search: () => openPalette(),
    queue: () => ($("queue").hidden ? openQueue() : closeQueue()),
    scan: () => $("scan").onclick(),
    add: () => addFolder(),
    library: () => show("library"),
    people: () => show("people"),
    events: () => show("events"),
  }[what];
  if (run) Promise.resolve(run()).catch((e) => toast(e.message));
};
// Sidebar sections as chosen in Settings (after prefs above is defined).
applyNav();

/* ---------- smart albums ---------- */
// A smart album is a saved search, run again whenever it's opened, so new photos that match
// appear in it by themselves (src/albums.rs).
function albumFilter() {
  return { view: state.view, q: state.q, meaning: !!(state.q && state.meaning), special: state.special, form: formFilters(), sort: $("sort").value };
}
const ALBUM_ICON = '<path d="M4.5 7.5h15v11a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2z"/><path d="M6.5 4.5h11M9 11.5l2.2 2.2L15.5 9.5"/>';
async function renderAlbums() {
  const list = await api("albums").catch(() => []);
  state.albums = list;
  const box = $("albumList");
  box.replaceChildren(
    ...list.map((a) => {
      const b = el("button", state.album?.id === a.id ? "active" : "");
      b.type = "button";
      b.title = `Open “${a.name}”. Photos that match its search join it by themselves.`;
      b.append(svg(ALBUM_ICON), el("span", "album-name", a.name));
      b.onclick = guard(() => openAlbum(a));
      return b;
    }),
  );
  $("albumNav").hidden = !list.length;
}
async function openAlbum(a) {
  const f = a.filter || {};
  $("filters").reset();
  for (const [k, v] of Object.entries(f.form || {})) {
    const input = $("filters").elements[k];
    if (input) input.value = v;
  }
  if (f.sort) $("sort").value = f.sort;
  state.q = f.q || "";
  state.meaning = f.meaning ? true : undefined;
  state.special = f.special || {};
  state.album = { id: a.id, name: a.name };
  await show(WALL_VIEWS.includes(f.view) ? f.view : "library", true);
}
function saveAlbumButton() {
  const b = el("button", "quiet album-save", "Save as album");
  b.type = "button";
  b.title = "Keep this search in the sidebar. New photos that match join the album by themselves.";
  b.onclick = () => {
    const input = el("input", "inline-input");
    input.placeholder = "Album name";
    input.value = state.special.label || state.q || "";
    input.setAttribute("aria-label", "Album name");
    b.replaceWith(input);
    input.focus();
    input.select();
    let done = false;
    const finish = guard(async (commit) => {
      if (done) return;
      done = true;
      const name = input.value.trim();
      if (!commit || !name) return renderActiveFilters();
      const r = await api("albums/save", { name, filter: albumFilter() });
      state.album = { id: r.id, name };
      $("title").textContent = name;
      renderActiveFilters();
      await renderAlbums();
      toast(`Saved “${name}” to Albums`);
    });
    input.onkeydown = (e) => {
      if (e.key === "Enter") finish(true);
      if (e.key === "Escape") finish(false);
    };
    input.onblur = () => finish(true);
  };
  return b;
}
function albumActions() {
  const box = el("span", "album-actions");
  const save = el("button", "quiet", "Update album");
  save.type = "button";
  save.title = "Save the current search and filters as this album";
  save.onclick = guard(async () => {
    await api("albums/save", { id: state.album.id, name: state.album.name, filter: albumFilter() });
    toast(`Updated “${state.album.name}”`);
  });
  const rename = el("button", "quiet", "Rename");
  rename.type = "button";
  rename.onclick = () => {
    const input = el("input", "inline-input");
    input.value = state.album.name;
    input.setAttribute("aria-label", "Album name");
    rename.replaceWith(input);
    input.focus();
    input.select();
    let done = false;
    const finish = guard(async (commit) => {
      if (done) return;
      done = true;
      const name = input.value.trim();
      if (commit && name && name !== state.album.name) {
        await api("albums/save", { id: state.album.id, name });
        state.album.name = name;
        $("title").textContent = name;
        await renderAlbums();
      }
      renderActiveFilters();
    });
    input.onkeydown = (e) => {
      if (e.key === "Enter") finish(true);
      if (e.key === "Escape") finish(false);
    };
    input.onblur = () => finish(true);
  };
  const del = el("button", "quiet", "Delete album");
  del.type = "button";
  del.title = "Remove the album from the sidebar. Its photos stay in your library.";
  del.onclick = guard(async () => {
    const { name } = state.album;
    const r = await api("albums/remove", { id: state.album.id });
    await clearAll();
    toast(`Deleted “${name}”. Its photos are still in your library.`, {
      label: "Undo",
      run: async () => {
        const back = await api("albums/save", { name: r.removed.name, filter: JSON.parse(r.removed.filter) });
        await renderAlbums();
        await openAlbum({ id: back.id, name: r.removed.name, filter: JSON.parse(r.removed.filter) });
      },
    });
  });
  box.append(save, rename, del);
  return box;
}

/* ---------- memories ---------- */
// "On this day": photos taken around today's date in earlier years, on the Library page
// when nothing is searched or filtered.
async function loadMemories() {
  const box = $("memories");
  const quiet = state.view === "library" && !state.q && !state.special.label && !state.album && !Object.keys(formFilters()).length && prefs.get("memories", true);
  if (!quiet) {
    box.hidden = true;
    return;
  }
  const d = new Date();
  const today = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  if (state.memoriesFor !== today) {
    state.memories = await api("memories?today=" + today).catch(() => []);
    state.memoriesFor = today;
  }
  const list = state.memories || [];
  box.replaceChildren();
  if (!list.length) {
    box.hidden = true;
    return;
  }
  const head = el("div", "mem-head");
  head.append(el("h2", "", "On this day"));
  const hide = el("button", "link", "Hide");
  hide.type = "button";
  hide.title = "Stop showing memories (turn them back on in Settings › Appearance)";
  hide.onclick = () => {
    prefs.set("memories", false);
    box.hidden = true;
  };
  head.append(hide);
  const row = el("div", "mem-row");
  for (const m of list) {
    const card = el("button", "mem");
    card.type = "button";
    const covers = el("span", "mem-covers n" + m.covers.length);
    for (const h of m.covers) covers.append(image(h, {}, ""));
    const ago = m.years_ago === 1 ? "A year ago" : `${m.years_ago} years ago`;
    const when = fmtDay.format(Date.parse(m.from + "T00:00:00Z") + 3 * 86400000);
    card.append(covers, el("span", "mem-text", ""));
    card.lastChild.append(el("b", "", ago), el("small", "", `${when} · ${plural(m.count, "item")}`));
    card.onclick = guard(() => filterBy({ from: m.from, to: m.to, label: `${ago}, around ${when}` }));
    row.append(card);
  }
  box.append(head, row);
  box.hidden = false;
}
