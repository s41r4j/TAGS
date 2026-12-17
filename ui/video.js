/* Tags video editor.
   An edit is a recipe: clips (trimmed, sped up or slowed down, louder or quieter), the frame
   (shape, fill or fit, rotation), the photo editor's adjustments and filters, crossfades and a
   cover frame. The preview plays the clips live on a canvas through the same colour code as
   the photo editor (editor.js `develop`); saving hands the recipe to the server, which runs
   FFmpeg once and writes "name (edited).mp4" beside the first clip. Originals are never
   changed. The recipe is the same JSON the Android app uses. */

const STILL = 3;
const SPEEDS = [0.25, 0.5, 1, 1.5, 2, 3, 4];
const SHAPES = [["original", "Original"], ["9:16", "9:16"], ["1:1", "1:1"], ["4:5", "4:5"], ["16:9", "16:9"]];
const SIZES = [[720, "720p"], [1080, "1080p"], [2160, "4K"]];
const VICON = {
  clip: '<rect x="3.5" y="6" width="17" height="12" rx="2"/><path d="M8 6v12M16 6v12"/>',
  sound: '<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  cover: '<rect x="4" y="3.5" width="16" height="17" rx="2"/><path d="m4 16 5-5 4 4 2.5-2.5L20 17"/><circle cx="15" cy="8.5" r="1.6"/>',
  frame: '<path d="M7 3v14h14"/><path d="M3 7h14v14"/>',
  play: '<path d="M7 4.5v15l12.5-7.5z" fill="currentColor"/>',
  pause: '<path d="M7 4.5h3.5v15H7zM13.5 4.5H17v15h-3.5z" fill="currentColor"/>',
  split: '<path d="M12 3v18"/><path d="M8 7 4 12l4 5M16 7l4 5-4 5"/>',
  dup: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5.5A1.5 1.5 0 0 0 14.5 4h-9A1.5 1.5 0 0 0 4 5.5v9A1.5 1.5 0 0 0 5.5 16H8"/>',
  del: '<path d="M4.5 7h15M10 11v6M14 11v6M6 7l1 12.5h10L18 7M9 7V4.5h6V7"/>',
  add: '<path d="M12 5v14M5 12h14"/>',
  left: '<path d="m14.5 5-7 7 7 7"/>',
  right: '<path d="m9.5 5 7 7-7 7"/>',
  mute: '<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="m16 9.5 5 5M21 9.5l-5 5"/>',
  fade: '<path d="M3 18 10 6M14 18l7-12"/><path d="M7 18h10" stroke-dasharray="2 2"/>',
  cut: '<path d="M12 4v16"/>',
};
Object.assign(EICON, VICON);
const vicon = eicon;
const VTABS = { clip: "Clip", adjust: "Adjust", filters: "Filters", frame: "Frame", sound: "Sound", cover: "Cover" };

const VFRESH = () => ({ v: 1, clips: [], aspect: "original", fit: "fill", rotate: 0, filter: "none", adj: {}, transition: "none", fade: 0.5, cover: -1, size: 1080, mute: false });
const ve = {
  open: false, r: VFRESH(), hist: [], fut: [], sel: 0, t: 0, playing: false, clock: 0, raf: 0,
  info: {}, media: new Map(), tab: "clip", dirty: false, escAt: 0, pxs: 1, drag: null, drawQueued: false,
};

/* ---------- timing ---------- */
const clipLen = (c) => Math.max(0, (c.out - c.in) / c.speed);
function fadeLen(r = ve.r) {
  if (r.transition !== "crossfade" || r.clips.length < 2) return 0;
  const shortest = Math.min(...r.clips.map(clipLen));
  return Math.max(0, Math.min(Math.max(0.1, Math.min(2, r.fade)), shortest / 2));
}
function starts(r = ve.r) {
  const f = fadeLen(r);
  const s = [];
  let t = 0;
  for (const c of r.clips) {
    s.push(t);
    t += clipLen(c) - f;
  }
  return s;
}
function totalLen(r = ve.r) {
  const f = fadeLen(r);
  return r.clips.reduce((a, c) => a + clipLen(c), 0) - f * Math.max(0, r.clips.length - 1);
}
/** Clip index at time t (the earlier one where two overlap) and how far into the next one's fade. */
function clipAt(t) {
  const s = starts();
  const f = fadeLen();
  const n = ve.r.clips.length;
  for (let i = 0; i < n; i++) {
    const end = s[i] + clipLen(ve.r.clips[i]);
    if (t < end - (i < n - 1 ? 0 : -1e-6) || i === n - 1) {
      const next = i < n - 1 && f > 0 && t >= s[i + 1] ? (t - s[i + 1]) / f : 0;
      return { i, local: Math.max(0, t - s[i]), next: Math.min(1, next) };
    }
  }
  return { i: 0, local: 0, next: 0 };
}
const srcTime = (c, local) => Math.min(c.out - 0.02, c.in + local * c.speed);
const clock = (s) => {
  s = Math.max(0, s);
  const m = Math.floor(s / 60);
  return `${m}:${(s - m * 60).toFixed(1).padStart(4, "0")}`;
};

/** Output size, as video_edit.rs frame_size(). */
function outSize(r = ve.r) {
  const c0 = r.clips[0];
  const inf = c0 && ve.info[c0.hash];
  let w = inf?.width || 1920, h = inf?.height || 1080;
  if (r.rotate % 2) [w, h] = [h, w];
  const shape = { "9:16": 9 / 16, "1:1": 1, "4:5": 4 / 5, "16:9": 16 / 9, "4:3": 4 / 3, "3:4": 3 / 4 }[r.aspect] || w / h;
  const short = Math.min(Math.max(2, Math.min(w, h)), Math.max(240, Math.min(2160, r.size)));
  let [ow, oh] = shape >= 1 ? [short * shape, short] : [short, short / shape];
  const long = Math.max(ow, oh);
  if (long > 3840) [ow, oh] = [(ow * 3840) / long, (oh * 3840) / long];
  const even = (x) => Math.max(2, Math.round(x / 2) * 2);
  return [even(ow), even(oh)];
}

/* ---------- media ---------- */
function keyOf(i) {
  const c = ve.r.clips[i];
  let n = 0;
  for (let j = 0; j < i; j++) if (ve.r.clips[j].hash === c.hash) n++;
  return c.hash + "#" + n;
}
/** The element that plays clip i: one per clip, so a clip split in two can crossfade with itself. */
function mediaOf(i) {
  const c = ve.r.clips[i];
  const k = keyOf(i);
  let m = ve.media.get(k);
  if (m) return m;
  if (c.kind === "image") {
    const img = new Image();
    img.decoding = "async";
    img.src = previewUrl(c.hash, { size: "large" });
    img.onload = queueDraw;
    m = { el: img, ready: () => img.complete && img.naturalWidth > 0 };
  } else {
    const v = document.createElement("video");
    v.preload = "auto";
    v.playsInline = true;
    const inf = ve.info[c.hash] || {};
    v.src = "/api/file?" + new URLSearchParams({ hash: c.hash, ...(inf.useProxy ? { proxy: 1 } : {}) });
    v.addEventListener("seeked", queueDraw);
    v.addEventListener("loadeddata", queueDraw);
    v.addEventListener("error", () => playableCopy(c.hash), { once: true });
    m = { el: v, ready: () => v.readyState >= 2 };
  }
  ve.media.set(k, m);
  return m;
}
/** The web view can't play this file: make (once) and use a small H.264 copy. */
async function playableCopy(hash) {
  const inf = ve.info[hash] || (ve.info[hash] = {});
  if (inf.useProxy || inf.proxying || !ve.open) return;
  inf.proxying = true;
  $("veNote").textContent = "Making a playable copy of a clip for the preview. The saved video uses the original.";
  try {
    await api("video/proxy", { hash });
    inf.useProxy = true;
    for (const [k, m] of ve.media) if (k.startsWith(hash + "#")) ve.media.delete(k), m.el.removeAttribute("src");
    $("veNote").textContent = "";
    syncMedia(true);
    queueDraw();
  } catch (e) {
    $("veNote").textContent = "A clip can't be shown here (" + e.message + "). It's still saved with the rest.";
  } finally {
    inf.proxying = false;
  }
}
function dropMedia() {
  for (const m of ve.media.values()) {
    if (m.el.tagName === "VIDEO") {
      m.el.pause();
      m.el.removeAttribute("src");
      m.el.load();
    }
  }
  ve.media.clear();
}
/** Keep every clip's element where the playhead says: playing, paused, or seeked. */
function syncMedia(force = false) {
  const { i, local, next } = clipAt(ve.t);
  const s = starts();
  ve.r.clips.forEach((c, j) => {
    if (c.kind !== "video") return;
    const active = j === i || (j === i + 1 && next > 0);
    const near = j === i + 1 && s[j] - ve.t < 1.5;
    if (!active && !near && !ve.media.has(keyOf(j))) return;
    const v = mediaOf(j).el;
    if (!active) {
      if (!v.paused) v.pause();
      // Ready at its first frame before it's needed.
      if (near && Math.abs(v.currentTime - c.in) > 0.05 && !v.seeking) v.currentTime = c.in;
      return;
    }
    const want = srcTime(c, j === i ? local : ve.t - s[j]);
    v.playbackRate = c.speed;
    v.muted = ve.r.mute || c.volume === 0;
    v.volume = Math.min(1, c.volume);
    if (ve.playing) {
      if (Math.abs(v.currentTime - want) > 0.3 || force) v.currentTime = want;
      if (v.paused) v.play().catch(() => {});
    } else {
      if (!v.paused) v.pause();
      if (Math.abs(v.currentTime - want) > 0.02 || force) v.currentTime = want;
    }
  });
}

/* ---------- drawing ---------- */
/** Draw a source into the frame: turned, then cropped to fill or fitted with black bars. */
function place(ctx, src, sw, sh, W, H, r) {
  ctx.save();
  ctx.translate(W / 2, H / 2);
  ctx.rotate((r.rotate * Math.PI) / 2);
  const [bw, bh] = r.rotate % 2 ? [H, W] : [W, H];
  const k = r.fit === "fit" ? Math.min(bw / sw, bh / sh) : Math.max(bw / sw, bh / sh);
  ctx.drawImage(src, (-sw * k) / 2, (-sh * k) / 2, sw * k, sh * k);
  ctx.restore();
}
function sourceSize(m) {
  const e = m.el;
  return e.tagName === "VIDEO" ? [e.videoWidth, e.videoHeight] : [e.naturalWidth, e.naturalHeight];
}
function queueDraw() {
  if (ve.drawQueued || ve.playing) return;
  ve.drawQueued = true;
  requestAnimationFrame(() => {
    ve.drawQueued = false;
    draw();
  });
}
/** Frame at the playhead, on the preview canvas, with the look applied. */
function draw(target = $("veCanvas"), at = ve.t, look = true) {
  if (!ve.open || !ve.r.clips.length) return;
  const [W, H] = outSize();
  // Preview at most 720 px on the long side; `px` keeps blur and grain the size they'll be.
  const k = Math.min(1, 720 / Math.max(W, H));
  const cw = Math.round(W * k), ch = Math.round(H * k);
  if (target.width !== cw || target.height !== ch) Object.assign(target, { width: cw, height: ch });
  const ctx = target.getContext("2d", { willReadFrequently: true });
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, cw, ch);
  const { i, next } = clipAt(at);
  const drawClip = (j, alpha) => {
    const m = mediaOf(j);
    if (!m.ready()) return;
    const [sw, sh] = sourceSize(m);
    if (!sw) return;
    ctx.globalAlpha = alpha;
    place(ctx, m.el, sw, sh, cw, ch, ve.r);
    ctx.globalAlpha = 1;
  };
  drawClip(i, 1);
  if (next > 0 && i + 1 < ve.r.clips.length) drawClip(i + 1, next);
  if (look) develop(target, { adj: ve.r.adj, filter: ve.r.filter }, 1 / k);
}
function loop() {
  if (!ve.playing) return;
  const total = totalLen();
  ve.t = (performance.now() - ve.clock) / 1000;
  if (ve.t >= total) {
    ve.t = total;
    pause();
    return;
  }
  syncMedia();
  draw();
  placeHead();
  ve.raf = requestAnimationFrame(loop);
}
function play() {
  if (!ve.r.clips.length) return;
  if (ve.t >= totalLen() - 0.05) ve.t = 0;
  ve.playing = true;
  ve.clock = performance.now() - ve.t * 1000;
  syncMedia(true);
  $("vePlay").replaceChildren(vicon("pause"));
  $("vePlay").title = "Pause (Space)";
  cancelAnimationFrame(ve.raf);
  ve.raf = requestAnimationFrame(loop);
}
function pause() {
  ve.playing = false;
  cancelAnimationFrame(ve.raf);
  for (const m of ve.media.values()) if (m.el.tagName === "VIDEO" && !m.el.paused) m.el.pause();
  $("vePlay").replaceChildren(vicon("play"));
  $("vePlay").title = "Play (Space)";
  syncMedia();
  placeHead();
  queueDraw();
}
function seek(t) {
  ve.t = Math.max(0, Math.min(totalLen(), t));
  if (ve.playing) ve.clock = performance.now() - ve.t * 1000;
  syncMedia();
  placeHead();
  queueDraw();
}

/* ---------- history ---------- */
const vsnap = () => JSON.stringify(ve.r);
function vcommit() {
  const s = vsnap();
  if (ve.hist[ve.hist.length - 1] === s) return;
  ve.hist.push(s);
  if (ve.hist.length > 200) ve.hist.shift();
  ve.fut = [];
  ve.dirty = true;
  afterChange();
}
function vjump(from, to) {
  if (from.length < (from === ve.hist ? 2 : 1)) return;
  if (from === ve.hist) {
    to.push(from.pop());
    ve.r = JSON.parse(from[from.length - 1]);
  } else {
    const s = from.pop();
    to.push(s);
    ve.r = JSON.parse(s);
  }
  ve.sel = Math.min(ve.sel, ve.r.clips.length - 1);
  afterChange();
}
const videoUndo = () => vjump(ve.hist, ve.fut);
const videoRedo = () => vjump(ve.fut, ve.hist);
function afterChange() {
  // Elements are per clip position; a different clip list needs fresh ones.
  const keys = new Set(ve.r.clips.map((_, i) => keyOf(i)));
  for (const [k, m] of ve.media) if (!keys.has(k)) (m.el.pause?.(), ve.media.delete(k));
  ve.t = Math.min(ve.t, totalLen());
  $("veUndo").disabled = ve.hist.length < 2;
  $("veRedo").disabled = !ve.fut.length;
  $("veSave").disabled = !ve.r.clips.length;
  const [w, h] = ve.r.clips.length ? outSize() : [0, 0];
  $("veSize").textContent = ve.r.clips.length ? `${plural(ve.r.clips.length, "clip")} · ${clock(totalLen())} · ${w} × ${h}` : "No clips";
  renderTrack();
  renderVTab();
  syncMedia(true);
  queueDraw();
}

/* ---------- edits ---------- */
const cur = () => ve.r.clips[ve.sel];
function split() {
  const { i, local } = clipAt(ve.t);
  const c = ve.r.clips[i];
  if (!c) return;
  const at = srcTime(c, local);
  if (at - c.in < 0.2 || c.out - at < 0.2) return toast("Move the playhead further into the clip to split it.");
  const a = { ...c, out: at }, b = { ...c, in: at };
  ve.r.clips.splice(i, 1, a, b);
  ve.sel = i + 1;
  vcommit();
}
function removeClip(i = ve.sel) {
  if (!ve.r.clips[i]) return;
  ve.r.clips.splice(i, 1);
  ve.sel = Math.max(0, Math.min(i, ve.r.clips.length - 1));
  vcommit();
}
function duplicate(i = ve.sel) {
  const c = ve.r.clips[i];
  if (!c) return;
  ve.r.clips.splice(i + 1, 0, { ...c });
  ve.sel = i + 1;
  vcommit();
}
function moveClip(d) {
  const i = ve.sel, j = i + d;
  if (!ve.r.clips[i] || j < 0 || j >= ve.r.clips.length) return;
  [ve.r.clips[i], ve.r.clips[j]] = [ve.r.clips[j], ve.r.clips[i]];
  ve.sel = j;
  vcommit();
}
function selectClip(i, jump = true) {
  ve.sel = i;
  if (jump) seek(starts()[i] + 0.001);
  ve.tab = ve.tab === "clip" || ve.tab === "sound" ? ve.tab : "clip";
  renderTrack();
  renderVTab();
}

/* ---------- timeline ---------- */
function renderTrack() {
  const track = $("veTrack");
  const total = totalLen();
  const s = starts();
  const f = fadeLen();
  const W = track.clientWidth || 800;
  // Fixed while trimming, so the clip under the pointer doesn't run away.
  const pps = ve.drag?.pps || (total > 0 ? W / total : 1);
  ve.pps = pps;
  const blocks = ve.r.clips.map((c, i) => {
    const inf = ve.info[c.hash] || {};
    const len = clipLen(c);
    const b = el("div", "ve-clip" + (i === ve.sel ? " on" : "") + (c.kind === "image" ? " still" : ""));
    b.style.left = s[i] * pps + "px";
    b.style.width = Math.max(18, len * pps - 2) + "px";
    if (c.kind === "image") {
      b.style.backgroundImage = `url("${previewUrl(c.hash)}")`;
    } else if (inf.duration) {
      const full = (len * pps * inf.duration) / (c.out - c.in);
      b.style.backgroundImage = `url("/api/video/strip?${new URLSearchParams({ hash: c.hash, n: 10, h: 72 })}")`;
      b.style.backgroundSize = `${full}px 100%`;
      b.style.backgroundPosition = `${(-c.in / inf.duration) * full}px 0`;
    }
    const tag = el("span", "ve-clip-tag", `${c.speed !== 1 ? c.speed + "× · " : ""}${clock(len)}${c.volume === 0 && c.kind === "video" ? " · muted" : ""}`);
    const hl = el("i", "ve-h l"), hr = el("i", "ve-h r");
    hl.title = hr.title = "Drag to trim";
    b.append(tag, hl, hr);
    b.onpointerdown = (e) => clipDown(e, i);
    return b;
  });
  // Where clips meet: the transition.
  const joins = [];
  for (let i = 1; i < ve.r.clips.length; i++) {
    const j = el("button", "ve-join" + (ve.r.transition === "crossfade" ? " on" : ""));
    j.type = "button";
    j.style.left = (s[i] + f / 2) * pps + "px";
    j.title = ve.r.transition === "crossfade" ? "Crossfade between clips (click for a cut)" : "Cut between clips (click for a crossfade)";
    j.append(vicon(ve.r.transition === "crossfade" ? "fade" : "cut"));
    j.onclick = (e) => {
      e.stopPropagation();
      ve.r.transition = ve.r.transition === "crossfade" ? "none" : "crossfade";
      vcommit();
    };
    joins.push(j);
  }
  const head = el("div", "ve-head");
  head.id = "veHead";
  const cover = el("i", "ve-cover-mark");
  cover.id = "veCoverMark";
  cover.title = "Cover";
  track.replaceChildren(...blocks, ...joins, cover, head);
  placeHead();
}
function placeHead() {
  const h = $("veHead");
  if (h) h.style.left = ve.t * (ve.pps || 1) + "px";
  const cm = $("veCoverMark");
  if (cm) {
    cm.hidden = ve.r.cover < 0;
    cm.style.left = Math.min(ve.r.cover, totalLen()) * (ve.pps || 1) + "px";
  }
  $("veTime").textContent = `${clock(ve.t)} / ${clock(totalLen())}`;
}
function clipDown(e, i) {
  if (e.button !== 0) return;
  e.preventDefault();
  const handle = e.target.classList.contains("ve-h") ? (e.target.classList.contains("l") ? "l" : "r") : null;
  const c = ve.r.clips[i];
  if (!handle) {
    // Click a clip: select it and move the playhead there.
    const rect = $("veTrack").getBoundingClientRect();
    if (ve.sel !== i) {
      ve.sel = i;
      renderVTab();
    }
    seek((e.clientX - rect.left) / ve.pps);
    scrubFrom(e);
    renderTrack();
    return;
  }
  ve.sel = i;
  const inf = ve.info[c.hash] || {};
  const max = c.kind === "image" ? 60 : inf.duration || c.out;
  ve.drag = { pps: ve.pps, x: e.clientX, a: c.in, b: c.out };
  pause();
  const move = (ev) => {
    const ds = ((ev.clientX - ve.drag.x) / ve.drag.pps) * c.speed;
    if (handle === "l") {
      c.in = Math.max(0, Math.min(ve.drag.a + ds, c.out - 0.2));
      if (c.kind === "image") c.in = 0, (c.out = Math.max(0.5, Math.min(max, ve.drag.b - ds)));
      ve.t = starts()[i];
    } else {
      c.out = Math.min(max, Math.max(ve.drag.b + ds, c.in + 0.2));
      ve.t = starts()[i] + clipLen(c) - 0.01;
    }
    syncMedia();
    renderTrack();
    queueDraw();
    $("veTrim").textContent = `${clock(c.in)} – ${clock(c.out)}`;
  };
  const up = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
    ve.drag = null;
    vcommit();
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", up);
}
function scrubFrom(e) {
  const rect = $("veTrack").getBoundingClientRect();
  const move = (ev) => seek((ev.clientX - rect.left) / ve.pps);
  const up = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", up);
}

/* ---------- side panel ---------- */
function seg(options, value, onPick) {
  const s = el("div", "ed-seg");
  for (const [v, label] of options) {
    const b = el("button", v === value ? "on" : "", label);
    b.type = "button";
    b.onclick = () => onPick(v);
    s.append(b);
  }
  return s;
}
function group(title, ...kids) {
  const g = el("div", "ed-group");
  const h = el("div", "ed-group-head");
  h.append(el("h4", "", title));
  g.append(h, ...kids);
  return g;
}
function renderVTab() {
  document.querySelectorAll("#veTabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === ve.tab));
  $("vePanelTitle").textContent = VTABS[ve.tab];
  const body = $("veBody");
  const r = ve.r;
  const c = cur();
  const kids = [];
  if (!r.clips.length) {
    kids.push(el("p", "ed-note", "Add a video or photo to start."));
  } else if (ve.tab === "clip") {
    const inf = ve.info[c.hash] || {};
    const head = el("div", "ve-clip-head");
    head.append(el("b", "", `Clip ${ve.sel + 1} of ${r.clips.length}`), el("span", "", inf.name || (c.kind === "image" ? "Photo" : "Video")));
    const trim = el("span", "ve-trim");
    trim.id = "veTrim";
    trim.textContent = c.kind === "image" ? `On screen for ${clock(c.out - c.in)}` : `${clock(c.in)} – ${clock(c.out)} of ${clock(inf.duration || c.out)}`;
    kids.push(head, trim);
    const tools = el("div", "ed-tiles");
    tools.append(
      edTile("Split", vicon("split"), false, split),
      edTile("Duplicate", vicon("dup"), false, () => duplicate()),
      edTile("Earlier", vicon("left"), false, () => moveClip(-1)),
      edTile("Later", vicon("right"), false, () => moveClip(1)),
    );
    kids.push(tools);
    if (c.kind === "image") {
      kids.push(
        slider("Length", Math.round((c.out - c.in) * 10) / 10, 1, 15, (x) => ((c.in = 0), (c.out = x), renderTrack(), placeHead()), vcommit, (x) => x + " s", "clip", STILL),
      );
    } else {
      kids.push(
        group("Speed", seg(SPEEDS.map((s) => [s, s + "×"]), c.speed, (s) => {
          c.speed = s;
          vcommit();
        })),
        slider("Volume", Math.round(c.volume * 100), 0, 200, (x) => {
          c.volume = x / 100;
          syncMedia();
        }, vcommit, (x) => x + "%", "sound", 100),
      );
    }
    const del = pill("Remove this clip", "", () => removeClip(), "danger");
    del.prepend(vicon("del"));
    kids.push(del);
    kids.push(
      group(
        "Between clips",
        seg([["none", "Cut"], ["crossfade", "Crossfade"]], r.transition, (t) => {
          r.transition = t;
          vcommit();
        }),
        ...(r.transition === "crossfade" ? [slider("Crossfade", Math.round(r.fade * 10), 1, 20, (x) => ((r.fade = x / 10), renderTrack(), placeHead()), vcommit, (x) => (x / 10).toFixed(1) + " s", "fade", 5)] : []),
      ),
    );
  } else if (ve.tab === "adjust") {
    const top = el("div", "ed-group-head");
    const reset = el("button", "ed-link", "Reset");
    reset.type = "button";
    reset.onclick = () => {
      r.adj = {};
      vcommit();
    };
    top.append(el("span"), reset);
    kids.push(top);
    for (const [g, title] of Object.entries(GROUPS)) {
      const rows = ADJUST.filter((a) => a[4] === g).map(([k, label, lo, hi]) =>
        slider(label, r.adj[k] || 0, lo, hi, (x) => {
          r.adj[k] = x;
          queueDraw();
        }, vcommit, undefined, k),
      );
      kids.push(group(title, ...rows));
    }
  } else if (ve.tab === "filters") {
    const grid = el("div", "ed-filters");
    const src = document.createElement("canvas");
    draw(src, ve.t, false);
    for (const [k, f] of Object.entries(FILTERS)) {
      const b = el("button", "ed-filter" + (r.filter === k ? " on" : ""));
      b.type = "button";
      const cv = document.createElement("canvas");
      const s = Math.min(src.width, src.height) || 1;
      cv.width = cv.height = 96;
      cv.getContext("2d").drawImage(src, (src.width - s) / 2, (src.height - s) / 2, s, s, 0, 0, 96, 96);
      develop(cv, { adj: {}, filter: k }, s / 96);
      b.append(cv, el("span", "", f.name));
      b.onclick = () => {
        r.filter = k;
        vcommit();
      };
      grid.append(b);
    }
    kids.push(grid, el("p", "ed-note", "The same filters as the photo editor. Fine-tune them in Adjust."));
  } else if (ve.tab === "frame") {
    const shapes = el("div", "ed-tiles");
    for (const [k, label] of SHAPES) {
      const [a, b] = k === "original" ? [4, 3] : k.split(":").map(Number);
      const box = el("span", "ed-ratio");
      const m = 18 / Math.max(a, b);
      box.style.width = a * m + "px";
      box.style.height = b * m + "px";
      shapes.append(edTile(label, box, r.aspect === k, () => ((r.aspect = k), vcommit())));
    }
    kids.push(group("Shape", shapes));
    kids.push(group("Fill the frame", seg([["fill", "Fill (crop)"], ["fit", "Fit (black bars)"]], r.fit, (f) => ((r.fit = f), vcommit()))));
    const turn = el("div", "ed-tiles");
    turn.append(
      edTile("Left", "rotl", false, () => ((r.rotate = (r.rotate + 3) % 4), vcommit())),
      edTile("Right", "rotr", false, () => ((r.rotate = (r.rotate + 1) % 4), vcommit())),
    );
    kids.push(group("Rotate", turn));
    kids.push(group("Size", seg(SIZES, r.size, (s) => ((r.size = s), vcommit()))));
    kids.push(el("p", "ed-note", "Never larger than the first clip. 1080p suits phones and sharing."));
  } else if (ve.tab === "sound") {
    const mute = el("label", "card-row ve-row");
    const t = el("span", "tgl");
    const box = Object.assign(document.createElement("input"), { type: "checkbox", checked: r.mute });
    box.onchange = () => ((r.mute = box.checked), vcommit());
    t.append(box, el("i"));
    mute.append(el("span", "rt", "Mute the whole video"), t);
    kids.push(mute);
    r.clips.forEach((c, i) => {
      if (c.kind !== "video") return;
      const inf = ve.info[c.hash] || {};
      const row = slider(`Clip ${i + 1}${inf.audio === false ? " (no sound)" : ""}`, Math.round(c.volume * 100), 0, 200, (x) => ((c.volume = x / 100), syncMedia()), vcommit, (x) => x + "%", "sound", 100);
      kids.push(row);
    });
    kids.push(el("p", "ed-note", "Photos are silent. Over 100% makes a clip louder in the saved video; the preview plays it at full volume."));
  } else if (ve.tab === "cover") {
    const on = r.cover >= 0;
    kids.push(
      seg([["none", "No cover"], ["frame", "A frame as cover"]], on ? "frame" : "none", (x) => {
        r.cover = x === "frame" ? ve.t : -1;
        vcommit();
      }),
    );
    if (on) {
      kids.push(
        slider("Cover at", Math.round(r.cover * 10), 0, Math.max(1, Math.floor(totalLen() * 10) - 1), (x) => {
          r.cover = x / 10;
          seek(r.cover);
        }, vcommit, (x) => clock(x / 10), "cover", 0),
      );
      const use = pill("Use the frame at the playhead", "", () => ((r.cover = ve.t), vcommit()));
      kids.push(use);
    }
    kids.push(el("p", "ed-note", "The cover is the picture apps show before the video plays."));
  }
  body.replaceChildren(...kids);
}

/* ---------- adding clips ---------- */
async function infoFor(item) {
  const known = { name: filename(item.path || ""), path: item.path || "" };
  if (ve.info[item.hash]?.duration || item.kind === "image") {
    ve.info[item.hash] = { width: item.width, height: item.height, ...(ve.info[item.hash] || {}), ...known };
    return ve.info[item.hash];
  }
  const v = await api("video/info", { hash: item.hash });
  ve.info[item.hash] = { ...v, ...known, useProxy: !v.playable && v.proxy };
  return ve.info[item.hash];
}
async function addItems(items, at = ve.r.clips.length) {
  const add = [];
  for (const it of items) {
    if (it.kind !== "video" && it.kind !== "image") continue;
    const inf = await infoFor(it);
    add.push(it.kind === "image"
      ? { hash: it.hash, kind: "image", in: 0, out: STILL, speed: 1, volume: 1 }
      : { hash: it.hash, kind: "video", in: 0, out: Math.max(0.2, inf.duration || it.duration || 1), speed: 1, volume: 1 });
  }
  ve.r.clips.splice(at, 0, ...add);
  return add.length;
}
async function openPicker() {
  const d = $("vePick");
  const grid = $("vePickGrid");
  const picked = new Map();
  const run = async () => {
    const rows = await api("search", { q: $("vePickQ").value.trim(), sort: "newest", offset: 0, limit: 150 }).catch(() => []);
    grid.replaceChildren(
      ...rows.filter((x) => x.kind === "video" || x.kind === "image").map((it) => {
        const b = el("button", "ve-pick" + (picked.has(it.hash) ? " on" : ""));
        b.type = "button";
        const img = el("img");
        img.src = previewUrl(it.hash);
        img.loading = "lazy";
        b.append(img);
        if (it.kind === "video") b.append(el("span", "ve-pick-len", clock(it.duration || 0)));
        b.onclick = () => {
          picked.has(it.hash) ? picked.delete(it.hash) : picked.set(it.hash, it);
          b.classList.toggle("on", picked.has(it.hash));
          $("vePickAdd").textContent = picked.size ? `Add ${plural(picked.size, "clip")}` : "Add";
          $("vePickAdd").disabled = !picked.size;
        };
        return b;
      }),
    );
  };
  $("vePickQ").value = "";
  $("vePickAdd").textContent = "Add";
  $("vePickAdd").disabled = true;
  let timer = 0;
  $("vePickQ").oninput = () => (clearTimeout(timer), (timer = setTimeout(run, 250)));
  $("vePickAdd").onclick = guard(async () => {
    d.close();
    const at = ve.r.clips.length ? ve.sel + 1 : 0;
    const n = await addItems([...picked.values()], at);
    if (n) {
      ve.sel = at;
      vcommit();
      seek(starts()[at]);
    }
  });
  d.showModal();
  await run();
  $("vePickQ").focus();
}

/* ---------- saving ---------- */
function vbusy(text, opts = {}) {
  $("veBusy").hidden = !text;
  $("veBusyText").textContent = text || "";
  $("veBusySub").textContent = opts.sub || "";
  $("veStop").hidden = !opts.stoppable;
  $("veStop").disabled = false;
  $("veProgBar").style.width = "0";
  for (const b of document.querySelectorAll("#videoEditor button")) if (b.id !== "veStop") b.disabled = !!text;
  if (!text) afterChange();
}
async function saveVideo(as = false) {
  if (!ve.r.clips.length) return;
  pause();
  const firstPath = ve.info[ve.r.clips[0].hash]?.path || "";
  const body = { recipe: ve.r };
  if (as) {
    if (!hasNative) return toast("Save as… needs the Tags app window.");
    const stem = (ve.info[ve.r.clips[0].hash]?.name || "Video").replace(/\.[^.]+$/, "");
    const dir = firstPath.replace(/[\\/][^\\/]*$/, "");
    if (!(await native("pick-save", { title: "Save the video", name: stem + " (edited).mp4", ext: "mp4", dir }))) return;
    body.to = "chosen";
  }
  await api("video/export", body);
  vbusy("Saving the video", { stoppable: true, sub: "Preparing…" });
  const t0 = performance.now();
  try {
    let p;
    for (;;) {
      await new Promise((ok) => setTimeout(ok, 400));
      p = await api("video/progress");
      if (!p.running) break;
      const f = p.total ? p.done / p.total : 0;
      const secs = (performance.now() - t0) / 1000;
      $("veProgBar").style.width = (f * 100).toFixed(1) + "%";
      $("veBusyText").textContent = p.stage === "Adding the cover" ? "Adding the cover" : "Saving the video";
      $("veBusySub").textContent = p.stopping ? "Stopping…" : f > 0.02 ? `${Math.round(f * 100)}% · about ${dur(Math.max(1, (secs / f) * (1 - f)))} left` : "Starting…";
    }
    if (p.error) {
      if (p.error === "Stopped") return toast("Stopped. Nothing was saved.");
      throw Error(p.error);
    }
    const v = p.result;
    ve.dirty = false;
    closeVideoEditor(true);
    toast(`Saved “${v.name}”, ${v.width} × ${v.height}, ${clock(v.seconds)}`, {
      label: /Mac/.test(navigator.platform) ? "Show in Finder" : "Show",
      run: () => api("reveal", { path: v.path }),
    });
  } finally {
    if (ve.open) vbusy("");
  }
}

/* ---------- open / close ---------- */
/** Open the editor with these library items (videos and photos) as its clips. */
async function openVideoEditor(items) {
  const tools = await api("video/tools").catch(() => ({}));
  if (!tools.available) return toast("The video tools aren't installed, so videos can't be edited.");
  Object.assign(ve, { open: true, r: VFRESH(), hist: [], fut: [], sel: 0, t: 0, playing: false, tab: "clip", dirty: false, info: {} });
  dropMedia();
  $("veNote").textContent = "";
  $("videoEditor").showModal();
  vbusy("Opening…");
  try {
    await addItems(items);
    ve.hist = [vsnap()];
    $("veTitle").textContent = items.length === 1 ? filename(items[0].path || "") : "New video";
    vbusy("");
    // Unplayable formats (MKV, AVI…): make the preview copy now.
    for (const c of ve.r.clips) {
      const inf = ve.info[c.hash];
      if (c.kind === "video" && inf && !inf.playable && !inf.useProxy) playableCopy(c.hash);
    }
  } catch (e) {
    vbusy("");
    closeVideoEditor(true);
    throw e;
  }
}
function closeVideoEditor(force) {
  const changed = ve.dirty && ve.hist.length > 1 && ve.hist[ve.hist.length - 1] !== ve.hist[0];
  if (!force && changed && performance.now() - ve.escAt > 2500) {
    ve.escAt = performance.now();
    toast("You have unsaved edits. Press Close or Esc again to discard them.");
    return false;
  }
  pause();
  ve.open = false;
  dropMedia();
  $("videoEditor").close();
  return true;
}
/** Keys while the video editor is open; true when handled. */
function videoKey(e) {
  if (!ve.open) return false;
  if (!$("veBusy").hidden) return true;
  const typing = /input|select|textarea/i.test(e.target.tagName) && e.target.type !== "range";
  const mod = e.metaKey || e.ctrlKey;
  const k = e.key.toLowerCase();
  if (mod && k === "z") {
    e.preventDefault();
    e.shiftKey ? videoRedo() : videoUndo();
  } else if (mod && k === "s") {
    e.preventDefault();
    saveVideo(e.shiftKey).catch((x) => toast(x.message));
  } else if (typing || $("vePick").open) {
    return false;
  } else if (e.key === " ") {
    e.preventDefault();
    ve.playing ? pause() : play();
  } else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
    e.preventDefault();
    seek(ve.t + (e.key === "ArrowLeft" ? -1 : 1) * (e.shiftKey ? 1 : 1 / 30));
  } else if (k === "s") {
    split();
  } else if (e.key === "Delete" || e.key === "Backspace") {
    removeClip();
  } else if (e.key === "Home") {
    seek(0);
  } else if (e.key === "End") {
    seek(totalLen());
  } else return false;
  return true;
}

/* ---------- wiring ---------- */
(() => {
  $("veTabs").replaceChildren(
    ...Object.entries(VTABS).map(([k, label]) => {
      const b = el("button");
      b.type = "button";
      b.dataset.tab = k;
      b.title = label;
      b.append(k === "clip" ? vicon("clip") : k === "sound" ? vicon("sound") : k === "cover" ? vicon("cover") : k === "frame" ? vicon("frame") : k === "adjust" ? svg('<path d="M5 6h9M18 6h1M5 12h3M12 12h7M5 18h11M20 18h-1"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>') : svg('<circle cx="9" cy="9.5" r="5"/><circle cx="15" cy="9.5" r="5"/><circle cx="12" cy="14.5" r="5"/>'), el("span", "", label));
      b.onclick = () => {
        ve.tab = k;
        renderVTab();
      };
      return b;
    }),
  );
  $("vePlay").append(vicon("play"));
  $("vePlay").onclick = () => (ve.playing ? pause() : play());
  $("veSplit").prepend(vicon("split"));
  $("veSplit").onclick = split;
  $("veAdd").prepend(vicon("add"));
  $("veAdd").onclick = guard(openPicker);
  $("veUndo").onclick = videoUndo;
  $("veRedo").onclick = videoRedo;
  $("veClose").onclick = () => closeVideoEditor();
  $("veSave").onclick = guard(() => saveVideo(false));
  $("veSaveAs").onclick = guard(() => saveVideo(true));
  $("veStop").onclick = () => {
    $("veStop").disabled = true;
    $("veStop").textContent = "Stopping…";
    api("video/stop", {}).catch(() => {});
  };
  $("videoEditor").addEventListener("cancel", (e) => {
    e.preventDefault();
    if ($("veBusy").hidden) closeVideoEditor();
  });
  $("veTrack").addEventListener("pointerdown", (e) => {
    if (e.target !== $("veTrack") && !e.target.classList.contains("ve-head")) return;
    seek((e.clientX - $("veTrack").getBoundingClientRect().left) / ve.pps);
    scrubFrom(e);
  });
  new ResizeObserver(() => ve.open && renderTrack()).observe($("veTrack"));
})();
