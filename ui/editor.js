/* Tags photo editor.
   Edits are a recipe (geometry, adjustments, filter, markup) drawn live on a screen-sized
   preview and drawn once more at full resolution when saving. Saving writes a new file next
   to the original ("name (edited).jpg"); the original is never changed. The AI tools
   (Enhance, Remove background) replace the working picture and can be undone like any edit. */

const ADJUST = [
  ["exposure", "Exposure", -100, 100],
  ["brightness", "Brightness", -100, 100],
  ["contrast", "Contrast", -100, 100],
  ["highlights", "Highlights", -100, 100],
  ["shadows", "Shadows", -100, 100],
  ["saturation", "Saturation", -100, 100],
  ["warmth", "Warmth", -100, 100],
  ["tint", "Tint", -100, 100],
  ["sharpness", "Sharpness", 0, 100],
  ["grain", "Grain", 0, 100],
  ["vignette", "Vignette", 0, 100],
  ["blur", "Blur", 0, 100],
];
const FILTERS = {
  none: { name: "Original" },
  vivid: { name: "Vivid", adj: { saturation: 35, contrast: 15 } },
  warm: { name: "Warm", adj: { warmth: 35, saturation: 5 } },
  cool: { name: "Cool", adj: { warmth: -35, tint: -5 } },
  chrome: { name: "Chrome", adj: { contrast: 20, saturation: 15, highlights: -15 } },
  drama: { name: "Drama", adj: { contrast: 35, shadows: 20, highlights: -30, saturation: -10, vignette: 25 } },
  fade: { name: "Fade", adj: { contrast: -25, shadows: 25, saturation: -20 } },
  matte: { name: "Matte", adj: { shadows: 30, contrast: -10, saturation: -10 } },
  vintage: { name: "Vintage", adj: { contrast: -10, warmth: 20, vignette: 30, grain: 20 }, sepia: 0.35 },
  sepia: { name: "Sepia", sepia: 1 },
  mono: { name: "Mono", mono: 1, adj: { contrast: 10 } },
  noir: { name: "Noir", mono: 1, adj: { contrast: 45, exposure: -10, vignette: 35 } },
};
const MARK_COLORS = ["#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#0a84ff", "#bf5af2", "#ffffff", "#000000"];
const FRESH = () => ({ base: 0, rot: 0, flipX: false, flipY: false, angle: 0, crop: { x: 0, y: 0, w: 1, h: 1 }, adj: {}, filter: "none", marks: [] });

const ed = {
  open: false,
  hash: null,
  ext: "",
  bases: [], // [{ img, w, h, alpha }]
  st: FRESH(),
  hist: [],
  fut: [],
  tab: "adjust",
  tool: "pen",
  color: MARK_COLORS[0],
  width: 5,
  aspect: 0,
  geo: null, // cached geometry at preview size
  drawing: null,
  comparing: false,
  escAt: 0,
  dirty: false,
  frame: 0,
};

/* ---------- geometry ---------- */
function frameOf(st, b = ed.bases[st.base]) {
  return st.rot % 2 ? [b.h, b.w] : [b.w, b.h];
}
function coverScale(W, H, a) {
  const c = Math.abs(Math.cos(a)), s = Math.abs(Math.sin(a));
  return Math.max((W * c + H * s) / W, (W * s + H * c) / H);
}
/** Draw the base through rotation, flips, straightening and crop into a canvas `outW` wide. */
function drawGeometry(ctx, st, outW, full) {
  const b = ed.bases[st.base];
  const [W, H] = frameOf(st, b);
  const crop = full ? { x: 0, y: 0, w: 1, h: 1 } : st.crop;
  const k = outW / (crop.w * W);
  const a = (st.angle * Math.PI) / 180;
  const s = coverScale(W, H, a);
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  ctx.scale(k, k);
  ctx.translate(-crop.x * W, -crop.y * H);
  ctx.translate(W / 2, H / 2);
  ctx.rotate(a);
  ctx.scale(s * (st.flipX ? -1 : 1), s * (st.flipY ? -1 : 1));
  ctx.rotate((st.rot * Math.PI) / 2);
  ctx.drawImage(b.img, -b.w / 2, -b.h / 2, b.w, b.h);
  ctx.restore();
}
function outputSize(st) {
  const [W, H] = frameOf(st);
  return [Math.max(1, Math.round(st.crop.w * W)), Math.max(1, Math.round(st.crop.h * H))];
}

/* ---------- colour and texture ---------- */
function effective(st) {
  const f = FILTERS[st.filter] || FILTERS.none;
  const v = {};
  for (const [k, , lo, hi] of ADJUST) v[k] = Math.max(lo, Math.min(hi, (st.adj[k] || 0) + (f.adj?.[k] || 0))) / 100;
  v.mono = f.mono || 0;
  v.sepia = f.sepia || 0;
  return v;
}
const toLin = (x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);
const toSrgb = (x) => (x <= 0.0031308 ? x * 12.92 : 1.055 * x ** (1 / 2.4) - 0.055);
/** One lookup table per channel for every per-channel step, then one colour matrix. */
function colourPlan(v) {
  const gain = [1 + 0.22 * v.warmth + 0.08 * v.tint, 1 - 0.18 * v.tint, 1 - 0.22 * v.warmth + 0.08 * v.tint];
  const ev = 2 ** (v.exposure * 2);
  const gamma = 2 ** (-v.brightness * 0.8);
  const luts = gain.map((g) => {
    const t = new Uint8ClampedArray(256);
    for (let i = 0; i < 256; i++) {
      let x = toSrgb(Math.min(1, toLin(i / 255) * ev * g));
      x = x ** gamma;
      x += v.shadows * 1.5 * x * (1 - x) * (1 - x);
      x += v.highlights * 1.5 * x * x * (1 - x);
      x = (x - 0.5) * (v.contrast >= 0 ? 1 + v.contrast * 1.2 : 1 + v.contrast * 0.8) + 0.5;
      t[i] = Math.round(Math.max(0, Math.min(1, x)) * 255);
    }
    return t;
  });
  // Saturation, then mono / sepia blended in.
  const s = 1 + v.saturation;
  const [lr, lg, lb] = [0.2126, 0.7152, 0.0722];
  let m = [
    lr * (1 - s) + s, lg * (1 - s), lb * (1 - s),
    lr * (1 - s), lg * (1 - s) + s, lb * (1 - s),
    lr * (1 - s), lg * (1 - s), lb * (1 - s) + s,
  ];
  const mix = (a, b, t) => a.map((x, i) => x * (1 - t) + b[i] * t);
  const mul = (a, b) => [0, 1, 2].flatMap((r) => [0, 1, 2].map((c) => a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c]));
  const I = [1, 0, 0, 0, 1, 0, 0, 0, 1];
  if (v.mono) m = mul(mix(I, [lr, lg, lb, lr, lg, lb, lr, lg, lb], v.mono), m);
  if (v.sepia) m = mul(mix(I, [0.393, 0.769, 0.189, 0.349, 0.686, 0.168, 0.272, 0.534, 0.131], v.sepia), m);
  const identity = m.every((x, i) => Math.abs(x - I[i]) < 1e-6);
  return { luts, m, identity };
}
/** Three box blurs ≈ a Gaussian; RGB only, alpha kept. */
function boxBlur(d, w, h, r) {
  r = Math.max(1, Math.round(r));
  const tmp = new Uint8ClampedArray(d.length);
  const pass = (src, dst, len, lines, stride, step) => {
    const div = 2 * r + 1;
    for (let line = 0; line < lines; line++) {
      const o = line * stride;
      for (let c = 0; c < 3; c++) {
        let acc = 0;
        for (let i = -r; i <= r; i++) acc += src[o + Math.min(len - 1, Math.max(0, i)) * step + c];
        for (let i = 0; i < len; i++) {
          dst[o + i * step + c] = acc / div;
          acc += src[o + Math.min(len - 1, i + r + 1) * step + c] - src[o + Math.max(0, i - r) * step + c];
        }
      }
      for (let i = 0; i < len; i++) dst[o + i * step + 3] = src[o + i * step + 3];
    }
  };
  for (let k = 0; k < 3; k++) {
    pass(d, tmp, w, h, w * 4, 4);
    pass(tmp, d, h, w, 4, w * 4);
  }
  return d;
}
/** Colour, blur, sharpening, vignette and grain on a canvas, in place. `px` is how many
    output pixels one canvas pixel stands for, so the preview matches the saved file. */
function develop(canvas, st, px) {
  const v = effective(st);
  const w = canvas.width, h = canvas.height;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  const plan = colourPlan(v);
  const flat = plan.identity && plan.luts.every((t) => t.every((x, i) => x === i));
  if (flat && !v.blur && !v.sharpness && !v.vignette && !v.grain) return;
  const img = ctx.getImageData(0, 0, w, h);
  const d = img.data;
  if (!flat) {
    const [R, G, B] = plan.luts, m = plan.m;
    for (let i = 0; i < d.length; i += 4) {
      const r = R[d[i]], g = G[d[i + 1]], b = B[d[i + 2]];
      if (plan.identity) {
        d[i] = r; d[i + 1] = g; d[i + 2] = b;
      } else {
        d[i] = m[0] * r + m[1] * g + m[2] * b;
        d[i + 1] = m[3] * r + m[4] * g + m[5] * b;
        d[i + 2] = m[6] * r + m[7] * g + m[8] * b;
      }
    }
  }
  const diag = Math.hypot(w, h) * px;
  if (v.blur) boxBlur(d, w, h, (v.blur * 0.012 * diag) / px / 2);
  if (v.sharpness) {
    const soft = boxBlur(new Uint8ClampedArray(d), w, h, Math.max(1, 1.2 / px));
    const amt = v.sharpness * 1.6 * Math.min(1, 1 / px + 0.35);
    for (let i = 0; i < d.length; i += 4) for (let c = 0; c < 3; c++) d[i + c] = d[i + c] + amt * (d[i + c] - soft[i + c]);
  }
  if (v.vignette || v.grain) {
    const cx = w / 2, cy = h / 2, R = Math.hypot(cx, cy);
    const amp = v.grain * 46;
    let seed = 1234567;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        let f = 1;
        if (v.vignette) {
          const r = Math.hypot(x - cx, y - cy) / R;
          const t = Math.max(0, Math.min(1, (r - 0.4) / 0.6));
          f = 1 - v.vignette * 0.8 * t * t * (3 - 2 * t);
        }
        let n = 0;
        if (amp) {
          seed = (seed * 1103515245 + 12345) & 0x7fffffff;
          n = ((seed / 0x7fffffff) - 0.5) * amp;
        }
        d[i] = d[i] * f + n;
        d[i + 1] = d[i + 1] * f + n;
        d[i + 2] = d[i + 2] * f + n;
      }
    }
  }
  ctx.putImageData(img, 0, 0);
}
/** Markup: privacy blur first, then pen, boxes and arrows. Coordinates are 0–1 of the output. */
function drawMarks(canvas, marks) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width, h = canvas.height, diag = Math.hypot(w, h);
  for (const m of marks.filter((m) => m.t === "blur")) {
    const x = Math.round(Math.min(m.a[0], m.b[0]) * w), y = Math.round(Math.min(m.a[1], m.b[1]) * h);
    const rw = Math.round(Math.abs(m.b[0] - m.a[0]) * w), rh = Math.round(Math.abs(m.b[1] - m.a[1]) * h);
    if (rw < 2 || rh < 2) continue;
    const block = Math.max(6, Math.round(Math.max(rw, rh) / 14));
    const t = document.createElement("canvas");
    t.width = Math.max(1, Math.round(rw / block));
    t.height = Math.max(1, Math.round(rh / block));
    t.getContext("2d").drawImage(canvas, x, y, rw, rh, 0, 0, t.width, t.height);
    ctx.save();
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(t, 0, 0, t.width, t.height, x, y, rw, rh);
    ctx.restore();
  }
  for (const m of marks) {
    if (m.t === "blur") continue;
    ctx.save();
    ctx.strokeStyle = ctx.fillStyle = m.c;
    ctx.lineWidth = (m.w / 1000) * diag;
    ctx.lineCap = ctx.lineJoin = "round";
    if (m.t === "pen" && m.p.length) {
      ctx.beginPath();
      ctx.moveTo(m.p[0][0] * w, m.p[0][1] * h);
      for (let i = 1; i < m.p.length - 1; i++) {
        const [x0, y0] = m.p[i], [x1, y1] = m.p[i + 1];
        ctx.quadraticCurveTo(x0 * w, y0 * h, ((x0 + x1) / 2) * w, ((y0 + y1) / 2) * h);
      }
      const last = m.p[m.p.length - 1];
      ctx.lineTo(last[0] * w + 0.01, last[1] * h);
      ctx.stroke();
    } else if (m.t === "rect") {
      ctx.strokeRect(m.a[0] * w, m.a[1] * h, (m.b[0] - m.a[0]) * w, (m.b[1] - m.a[1]) * h);
    } else if (m.t === "arrow") {
      const [x0, y0, x1, y1] = [m.a[0] * w, m.a[1] * h, m.b[0] * w, m.b[1] * h];
      const ang = Math.atan2(y1 - y0, x1 - x0), head = Math.max(ctx.lineWidth * 3.2, 10);
      const len = Math.hypot(x1 - x0, y1 - y0);
      if (len < 2) {
        ctx.restore();
        continue;
      }
      ctx.beginPath();
      ctx.moveTo(x0, y0);
      ctx.lineTo(x1 - Math.cos(ang) * head * 0.6, y1 - Math.sin(ang) * head * 0.6);
      ctx.stroke();
      ctx.beginPath();
      ctx.moveTo(x1, y1);
      ctx.lineTo(x1 - head * Math.cos(ang - 0.45), y1 - head * Math.sin(ang - 0.45));
      ctx.lineTo(x1 - head * Math.cos(ang + 0.45), y1 - head * Math.sin(ang + 0.45));
      ctx.closePath();
      ctx.fill();
    }
    ctx.restore();
  }
}

/* ---------- preview ---------- */
function stageBox() {
  const r = $("edStage").getBoundingClientRect();
  return [Math.max(100, r.width - 48), Math.max(100, r.height - 48)];
}
function render() {
  cancelAnimationFrame(ed.frame);
  ed.frame = requestAnimationFrame(renderNow);
}
function renderNow() {
  if (!ed.open || !ed.bases.length) return;
  const st = ed.st;
  const cropping = ed.tab === "crop";
  const c = $("edCanvas");
  if (ed.comparing) {
    // The untouched original, same size on screen.
    const b = ed.bases[0];
    const [bw, bh] = stageBox();
    const k = Math.min(bw / b.w, bh / b.h, 1);
    const dpr = devicePixelRatio || 1;
    c.width = Math.round(b.w * k * dpr);
    c.height = Math.round(b.h * k * dpr);
    c.style.width = Math.round(b.w * k) + "px";
    c.style.height = Math.round(b.h * k) + "px";
    c.getContext("2d").drawImage(b.img, 0, 0, c.width, c.height);
    $("edCrop").hidden = true;
    return;
  }
  const [W, H] = frameOf(st);
  const [ow, oh] = cropping ? [W, H] : outputSize(st);
  const [bw, bh] = stageBox();
  const k = Math.min(bw / ow, bh / oh, 1);
  const cssW = Math.max(1, Math.round(ow * k)), cssH = Math.max(1, Math.round(oh * k));
  const dpr = Math.min(devicePixelRatio || 1, 2);
  let pw = Math.round(cssW * dpr), ph = Math.round(cssH * dpr);
  const cap = 2600 / Math.max(pw, ph);
  if (cap < 1) [pw, ph] = [Math.round(pw * cap), Math.round(ph * cap)];
  // Geometry is cached: dragging a slider only re-develops colours.
  const key = JSON.stringify([st.base, st.rot, st.flipX, st.flipY, st.angle, cropping ? 0 : st.crop, pw, ph]);
  if (!ed.geo || ed.geo.key !== key) {
    const g = document.createElement("canvas");
    g.width = pw;
    g.height = ph;
    drawGeometry(g.getContext("2d"), st, pw, cropping);
    ed.geo = { key, canvas: g };
  }
  c.width = pw;
  c.height = ph;
  c.style.width = cssW + "px";
  c.style.height = cssH + "px";
  const ctx = c.getContext("2d", { willReadFrequently: true });
  ctx.clearRect(0, 0, pw, ph);
  ctx.drawImage(ed.geo.canvas, 0, 0);
  develop(c, st, ow / pw);
  const live = ed.drawing ? [...st.marks, ed.drawing] : st.marks;
  if (!cropping && live.length) drawMarks(c, live);
  placeCropBox();
}

/* ---------- history ---------- */
const snap = () => JSON.stringify(ed.st);
function commit() {
  const s = snap();
  if (ed.hist[ed.hist.length - 1] === s) return;
  ed.hist.push(s);
  if (ed.hist.length > 120) ed.hist.splice(1, 1);
  ed.fut = [];
  ed.dirty = true;
  syncBar();
}
function editorUndo() {
  if (ed.hist.length < 2) return;
  ed.fut.push(ed.hist.pop());
  ed.st = JSON.parse(ed.hist[ed.hist.length - 1]);
  afterJump();
}
function editorRedo() {
  if (!ed.fut.length) return;
  ed.hist.push(ed.fut.pop());
  ed.st = JSON.parse(ed.hist[ed.hist.length - 1]);
  afterJump();
}
function afterJump() {
  ed.geo = null;
  renderTab();
  render();
  syncBar();
}
function syncBar() {
  $("edUndo").disabled = ed.hist.length < 2;
  $("edRedo").disabled = !ed.fut.length;
  const [w, h] = ed.bases.length ? outputSize(ed.st) : [0, 0];
  $("edSize").textContent = w ? `${w.toLocaleString()} × ${h.toLocaleString()}` : "";
}

/* ---------- panel ---------- */
function slider(label, value, lo, hi, onInput, onDone, fmt = (x) => (x > 0 ? "+" + x : String(x))) {
  const row = el("label", "ed-slider");
  const top = el("span", "ed-slider-top");
  const out = el("output", "", fmt(value));
  top.append(el("span", "", label), out);
  const r = Object.assign(document.createElement("input"), { type: "range", min: lo, max: hi, step: 1, value });
  r.oninput = () => {
    out.textContent = fmt(Number(r.value));
    onInput(Number(r.value));
  };
  r.onchange = onDone;
  // Double-click a slider to reset it.
  row.ondblclick = () => {
    r.value = lo < 0 ? 0 : lo;
    r.oninput();
    onDone();
  };
  row.append(top, r);
  return row;
}
function renderTab() {
  document.querySelectorAll("#edTabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === ed.tab));
  const body = $("edBody");
  const st = ed.st;
  body.replaceChildren();
  $("edNote").textContent = "";
  $("edWrap").classList.toggle("marking", ed.tab === "markup");
  if (ed.tab === "adjust") {
    for (const [k, label, lo, hi] of ADJUST) {
      if (k === "sharpness") body.append(el("div", "ed-sep"));
      body.append(
        slider(label, st.adj[k] || 0, lo, hi, (x) => {
          st.adj[k] = x;
          render();
        }, commit),
      );
    }
    $("edNote").textContent = "Double-click a slider to reset it.";
  } else if (ed.tab === "filters") {
    const grid = el("div", "ed-filters");
    const thumbSrc = filterThumbSource();
    for (const [id, f] of Object.entries(FILTERS)) {
      const b = el("button", "ed-filter" + (st.filter === id ? " on" : ""));
      b.type = "button";
      const c = document.createElement("canvas");
      c.width = thumbSrc.width;
      c.height = thumbSrc.height;
      c.getContext("2d").drawImage(thumbSrc, 0, 0);
      develop(c, { ...st, adj: {}, filter: id }, thumbSrc.px);
      b.append(c, el("span", "", f.name));
      b.onclick = () => {
        st.filter = id;
        commit();
        renderTab();
        render();
      };
      grid.append(b);
    }
    body.append(grid);
    $("edNote").textContent = "Filters add to your adjustments.";
  } else if (ed.tab === "crop") {
    const ratios = [["Free", 0], ["Original", -1], ["Square", 1], ["4:5", 4 / 5], ["3:2", 3 / 2], ["16:9", 16 / 9], ["9:16", 9 / 16]];
    const seg = el("div", "ed-chips");
    for (const [name, r] of ratios) {
      const b = el("button", "mini" + (ed.aspect === r ? " on" : ""), name);
      b.type = "button";
      b.onclick = () => {
        ed.aspect = r;
        if (r) fitAspect();
        commit();
        renderTab();
        render();
      };
      seg.append(b);
    }
    body.append(el("h4", "", "Aspect"), seg);
    const turns = el("div", "ed-chips");
    const act = (label, fn) => {
      const b = el("button", "mini", label);
      b.type = "button";
      b.onclick = () => {
        fn();
        ed.geo = null;
        commit();
        renderTab();
        render();
      };
      return b;
    };
    turns.append(
      act("⟲ Rotate left", () => turn(-1)),
      act("⟳ Rotate right", () => turn(1)),
      act("⇋ Flip", () => (st.flipX = !st.flipX)),
      act("⇵ Flip vertical", () => (st.flipY = !st.flipY)),
    );
    body.append(el("h4", "", "Rotate"), turns);
    body.append(
      slider("Straighten", st.angle, -45, 45, (x) => {
        st.angle = x;
        render();
      }, commit, (x) => `${x > 0 ? "+" : ""}${x}°`),
    );
    const reset = el("button", "mini", "Reset crop");
    reset.type = "button";
    reset.onclick = () => {
      Object.assign(st, { rot: 0, flipX: false, flipY: false, angle: 0, crop: { x: 0, y: 0, w: 1, h: 1 } });
      ed.aspect = 0;
      commit();
      renderTab();
      render();
    };
    body.append(el("div", "ed-sep"), reset);
    $("edNote").textContent = "Drag the frame or its corners. Straightening zooms in just enough to keep the corners filled.";
  } else if (ed.tab === "markup") {
    const tools = el("div", "ed-chips");
    for (const [id, name] of [["pen", "✎ Pen"], ["rect", "▭ Box"], ["arrow", "➚ Arrow"], ["blur", "▦ Hide area"]]) {
      const b = el("button", "mini" + (ed.tool === id ? " on" : ""), name);
      b.type = "button";
      b.onclick = () => {
        ed.tool = id;
        renderTab();
      };
      tools.append(b);
    }
    body.append(el("h4", "", "Tool"), tools);
    if (ed.tool !== "blur") {
      const sw = el("div", "ed-colors");
      for (const c of MARK_COLORS) {
        const b = el("button", "ed-color" + (ed.color === c ? " on" : ""));
        b.type = "button";
        b.style.background = c;
        b.setAttribute("aria-label", c);
        b.onclick = () => {
          ed.color = c;
          renderTab();
        };
        sw.append(b);
      }
      const pick = Object.assign(document.createElement("input"), { type: "color", value: ed.color, className: "ed-pick", title: "Any colour" });
      pick.oninput = () => (ed.color = pick.value);
      sw.append(pick);
      body.append(el("h4", "", "Colour"), sw);
      body.append(slider("Thickness", ed.width, 1, 30, (x) => (ed.width = x), () => {}, String));
    }
    if (st.marks.length) {
      const clear = el("button", "mini", `Clear markup (${st.marks.length})`);
      clear.type = "button";
      clear.onclick = () => {
        st.marks = [];
        commit();
        renderTab();
        render();
      };
      body.append(el("div", "ed-sep"), clear);
    }
    $("edNote").textContent = ed.tool === "blur" ? "Drag over faces, plates or text to pixelate them." : "Draw on the picture.";
  } else if (ed.tab === "ai") {
    const have = ed.tools || {};
    const big = (label, sub, ok, fn) => {
      const b = el("button", "ed-ai");
      b.type = "button";
      b.append(el("b", "", label), el("span", "", sub));
      b.disabled = !ok;
      b.onclick = guard(fn);
      return b;
    };
    const [w, h] = outputSize(st);
    const mp = (w * h) / 1e6;
    body.append(
      big("Enhance ×2", mp <= 2.1 ? "Sharper edges and less noise, twice the size. Best for small or soft pictures." : `For pictures up to 2.1 MP; this crop is ${mp.toFixed(1)} MP.`, have.enhance && mp <= 2.1, () => runAi("enhance", 2)),
      big("Enhance ×4", mp <= 1 ? "Four times the size, for very small pictures." : `For pictures up to 1 MP; this crop is ${mp.toFixed(1)} MP.`, have.enhance && mp <= 1, () => runAi("enhance", 4)),
      big("Remove background", "Keeps the main subject on a transparent background. Saves as PNG.", have.cutout, () => runAi("cutout")),
    );
    $("edNote").textContent = have.enhance || have.cutout
      ? "Runs on this Mac only. Enhance invents fine detail, so it suits soft pictures more than sharp ones. Remove background takes about 10 seconds."
      : "The AI models aren't installed. Run scripts/setup.sh to add them.";
  }
}
function filterThumbSource() {
  // A centred square, so the swatches aren't squashed.
  const [ow, oh] = outputSize(ed.st);
  const S = 96, k = S / Math.min(ow, oh);
  const full = document.createElement("canvas");
  full.width = Math.max(S, Math.round(ow * k));
  full.height = Math.max(S, Math.round(oh * k));
  drawGeometry(full.getContext("2d"), ed.st, full.width, false);
  const c = document.createElement("canvas");
  c.width = c.height = S;
  c.getContext("2d").drawImage(full, (full.width - S) / 2, (full.height - S) / 2, S, S, 0, 0, S, S);
  c.px = ow / full.width;
  return c;
}
/** Turn what's on screen a quarter (d = 1 clockwise). With one flip active a quarter turn
    of the source runs the other way on screen, so it's reversed. */
function turn(d) {
  const st = ed.st;
  st.rot = (st.rot + (st.flipX !== st.flipY ? -d : d) + 4) % 4;
  // Keep the crop on the same part of the picture.
  const { x, y, w, h } = st.crop;
  st.crop = d > 0 ? { x: 1 - y - h, y: x, w: h, h: w } : { x: y, y: 1 - x - w, w: h, h: w };
}
function fitAspect() {
  const st = ed.st;
  const [W, H] = frameOf(st);
  let r = ed.aspect === -1 ? ed.bases[st.base].w / ed.bases[st.base].h : ed.aspect;
  if (ed.aspect === -1 && st.rot % 2) r = 1 / r;
  const c = st.crop;
  const cx = c.x + c.w / 2, cy = c.y + c.h / 2;
  let w = c.w, h = (c.w * W) / r / H;
  if (h > c.h) {
    h = c.h;
    w = (c.h * H * r) / W;
  }
  st.crop = clampCrop({ x: cx - w / 2, y: cy - h / 2, w, h });
}
function clampCrop(c) {
  const w = Math.min(1, Math.max(0.02, c.w)), h = Math.min(1, Math.max(0.02, c.h));
  return { x: Math.min(1 - w, Math.max(0, c.x)), y: Math.min(1 - h, Math.max(0, c.y)), w, h };
}

/* ---------- crop box ---------- */
function placeCropBox() {
  const box = $("edCrop");
  box.hidden = ed.tab !== "crop" || ed.comparing;
  if (box.hidden) return;
  const c = ed.st.crop;
  const cv = $("edCanvas");
  const w = cv.offsetWidth, h = cv.offsetHeight;
  Object.assign(box.style, { left: cv.offsetLeft + c.x * w + "px", top: cv.offsetTop + c.y * h + "px", width: c.w * w + "px", height: c.h * h + "px" });
}
function cropDrag(e) {
  const handle = e.target.dataset.h || "move";
  const cv = $("edCanvas");
  const W = cv.offsetWidth, H = cv.offsetHeight;
  const start = { ...ed.st.crop }, x0 = e.clientX, y0 = e.clientY;
  const [fw, fh] = frameOf(ed.st);
  const ratio = ed.aspect === -1 ? (ed.st.rot % 2 ? ed.bases[ed.st.base].h / ed.bases[ed.st.base].w : ed.bases[ed.st.base].w / ed.bases[ed.st.base].h) : ed.aspect;
  e.preventDefault();
  e.target.setPointerCapture?.(e.pointerId);
  const move = (m) => {
    const dx = (m.clientX - x0) / W, dy = (m.clientY - y0) / H;
    let c = { ...start };
    if (handle === "move") {
      c.x += dx;
      c.y += dy;
      ed.st.crop = clampCrop(c);
    } else {
      if (handle.includes("w")) {
        c.x = Math.min(start.x + start.w - 0.02, Math.max(0, start.x + dx));
        c.w = start.x + start.w - c.x;
      }
      if (handle.includes("e")) c.w = Math.min(1 - start.x, Math.max(0.02, start.w + dx));
      if (handle.includes("n")) {
        c.y = Math.min(start.y + start.h - 0.02, Math.max(0, start.y + dy));
        c.h = start.y + start.h - c.y;
      }
      if (handle.includes("s")) c.h = Math.min(1 - start.y, Math.max(0.02, start.h + dy));
      if (ratio) {
        // Keep the aspect: height follows width, except on the top and bottom handles.
        if (handle === "n" || handle === "s") c.w = (c.h * fh * ratio) / fw;
        else c.h = (c.w * fw) / ratio / fh;
        if (handle.includes("n")) c.y = start.y + start.h - c.h;
        if (handle.includes("w")) c.x = start.x + start.w - c.w;
        if (c.x < -1e-6 || c.y < -1e-6 || c.x + c.w > 1 + 1e-6 || c.y + c.h > 1 + 1e-6) return;
      }
      ed.st.crop = clampCrop(c);
    }
    placeCropBox();
  };
  const up = () => {
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
    commit();
    syncBar();
  };
  addEventListener("pointermove", move);
  addEventListener("pointerup", up);
}

/* ---------- markup drawing ---------- */
function pointIn(e) {
  const r = $("edCanvas").getBoundingClientRect();
  return [Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)), Math.min(1, Math.max(0, (e.clientY - r.top) / r.height))];
}
function markStart(e) {
  if (ed.tab !== "markup" || e.button !== 0) return;
  e.preventDefault();
  $("edCanvas").setPointerCapture(e.pointerId);
  const p = pointIn(e);
  ed.drawing = ed.tool === "pen" ? { t: "pen", c: ed.color, w: ed.width, p: [p] } : { t: ed.tool, c: ed.color, w: ed.width, a: p, b: p };
  render();
}
function markMove(e) {
  if (!ed.drawing) return;
  const p = pointIn(e);
  if (ed.drawing.t === "pen") {
    const last = ed.drawing.p[ed.drawing.p.length - 1];
    if (Math.hypot(p[0] - last[0], p[1] - last[1]) > 0.0015) ed.drawing.p.push(p);
  } else ed.drawing.b = p;
  render();
}
function markEnd() {
  if (!ed.drawing) return;
  const d = ed.drawing;
  ed.drawing = null;
  const tiny = d.t === "pen" ? false : Math.hypot(d.b[0] - d.a[0], d.b[1] - d.a[1]) < 0.005;
  if (!tiny) {
    d.p &&= d.p.map(([x, y]) => [+x.toFixed(5), +y.toFixed(5)]);
    ed.st.marks.push(d);
    commit();
    renderTab();
  }
  render();
}

/* ---------- full-resolution output ---------- */
function renderFull(withEdits = true) {
  const st = ed.st;
  const [ow, oh] = outputSize(st);
  const c = document.createElement("canvas");
  c.width = ow;
  c.height = oh;
  drawGeometry(c.getContext("2d", { willReadFrequently: true }), st, ow, false);
  if (withEdits) {
    develop(c, st, 1);
    if (st.marks.length) drawMarks(c, st.marks);
  }
  return c;
}
const blobOf = (c, type, q) => new Promise((ok, no) => c.toBlob((b) => (b ? ok(b) : no(Error("The picture is too large to encode here."))), type, q));
function busy(text) {
  $("edBusy").hidden = !text;
  $("edBusyText").textContent = text || "";
  for (const b of document.querySelectorAll("#editor button, #editor select")) b.disabled = !!text;
  if (!text) {
    syncBar();
    if (ed.open && ed.tab === "ai") renderTab();
  }
}

async function runAi(kind, scale = 2) {
  busy(kind === "cutout" ? "Removing the background…" : `Enhancing ×${scale}…`);
  const t0 = performance.now();
  try {
    const src = await blobOf(renderFull(false), "image/png");
    const r = await fetch(`/api/edit/${kind}?` + new URLSearchParams({ scale }), { method: "POST", body: await src.arrayBuffer() });
    if (!r.ok) throw Error((await r.json().catch(() => ({}))).error || "That didn't work.");
    const img = await createImageBitmap(await r.blob());
    const alpha = kind === "cutout" || ed.bases[ed.st.base].alpha;
    ed.bases.push({ img, w: img.width, h: img.height, alpha });
    // The geometry is now part of the picture; adjustments and markup carry over.
    Object.assign(ed.st, { base: ed.bases.length - 1, rot: 0, flipX: false, flipY: false, angle: 0, crop: { x: 0, y: 0, w: 1, h: 1 } });
    ed.geo = null;
    if (alpha) $("edFormat").value = "png";
    commit();
    toast(`${kind === "cutout" ? "Background removed" : `Enhanced to ${img.width} × ${img.height}`} in ${((performance.now() - t0) / 1000).toFixed(1)} s. ⌘Z undoes it.`);
  } finally {
    busy("");
    renderTab();
    render();
  }
}

async function saveEdit() {
  const fmt = $("edFormat").value;
  const png = fmt === "png";
  busy("Saving at full resolution…");
  try {
    let c = renderFull(true);
    if (!png && ed.bases[ed.st.base].alpha) {
      // JPEG has no transparency: put the cut-out on white.
      const w = document.createElement("canvas");
      w.width = c.width;
      w.height = c.height;
      const x = w.getContext("2d");
      x.fillStyle = "#fff";
      x.fillRect(0, 0, w.width, w.height);
      x.drawImage(c, 0, 0);
      c = w;
    }
    const blob = await blobOf(c, png ? "image/png" : "image/jpeg", fmt === "jpg100" ? 1 : 0.95);
    const r = await fetch("/api/edit/save?" + new URLSearchParams({ hash: ed.hash, ext: png ? "png" : "jpg", suffix: "edited" }), { method: "POST", body: await blob.arrayBuffer() });
    const v = await r.json().catch(() => ({}));
    if (!r.ok) throw Error(v.error || "Couldn't save.");
    ed.dirty = false;
    closeEditor(true);
    toast(`Saved “${v.name}”${v.indexed ? " next to the original" : " in Pictures › Tags edits"}`, {
      label: /Mac/.test(navigator.platform) ? "Show in Finder" : "Show",
      run: () => api("reveal", { path: v.path }),
    });
  } finally {
    busy("");
  }
}

/* ---------- open / close ---------- */
async function openEditor(item) {
  const d = $("editor");
  Object.assign(ed, { open: true, hash: item.hash, bases: [], st: FRESH(), hist: [], fut: [], tab: "adjust", aspect: 0, geo: null, dirty: false, drawing: null });
  ed.ext = (item.path || "").split(".").pop().toLowerCase();
  $("edTitle").textContent = filename(item.path || "");
  $("edFormat").value = ["png", "gif", "bmp", "tif", "tiff"].includes(ed.ext) ? "png" : "jpg95";
  d.showModal();
  busy("Opening the full-size picture…");
  $("edNote").textContent = "";
  try {
    ed.tools = await api("edit/tools").catch(() => ({}));
    let img = new Image();
    img.src = "/api/file?" + new URLSearchParams({ hash: item.hash });
    let note = "";
    try {
      await img.decode();
    } catch {
      img = new Image();
      img.src = previewUrl(item.hash, { size: "large" });
      await img.decode();
      note = "This format can't be opened at full size here, so you're editing a 1600 px version.";
    }
    const alpha = ["png", "gif", "webp", "tif", "tiff"].includes(ed.ext);
    ed.bases = [{ img, w: img.naturalWidth, h: img.naturalHeight, alpha }];
    if (ed.ext === "gif") note = "Animated GIFs are saved as a single picture.";
    ed.hist = [snap()];
    busy("");
    renderTab();
    if (note) $("edNote").textContent = note;
    render();
  } catch (e) {
    busy("");
    closeEditor(true);
    throw e;
  }
}
function closeEditor(force) {
  if (!force && ed.dirty && performance.now() - ed.escAt > 2500) {
    ed.escAt = performance.now();
    toast("You have unsaved edits. Press Cancel or Esc again to discard them.");
    return false;
  }
  ed.open = false;
  ed.bases = [];
  ed.geo = null;
  $("editor").close();
  return true;
}
/** Keys while the editor is open; returns true when handled. */
function editorKey(e) {
  if (!ed.open) return false;
  const mod = e.metaKey || e.ctrlKey;
  if (mod && e.key.toLowerCase() === "z") {
    e.preventDefault();
    e.shiftKey ? editorRedo() : editorUndo();
    return true;
  }
  if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    guard(saveEdit)();
    return true;
  }
  return ["ArrowLeft", "ArrowRight"].includes(e.key) || mod;
}

$("edTabs").onclick = (e) => {
  const t = e.target.closest("button")?.dataset.tab;
  if (!t || t === ed.tab) return;
  ed.tab = t;
  ed.geo = null;
  renderTab();
  render();
};
$("edUndo").onclick = editorUndo;
$("edRedo").onclick = editorRedo;
$("edReset").onclick = () => {
  const base = ed.st.base;
  ed.st = { ...FRESH(), base };
  ed.aspect = 0;
  commit();
  afterJump();
};
$("edSave").onclick = guard(saveEdit);
$("edCancel").onclick = () => closeEditor(false);
$("editor").addEventListener("cancel", (e) => {
  e.preventDefault();
  if (!$("edBusy").hidden) return;
  closeEditor(false);
});
const compare = (on) => () => {
  if (ed.comparing === on) return;
  ed.comparing = on;
  render();
};
$("edCompare").addEventListener("pointerdown", compare(true));
for (const ev of ["pointerup", "pointerleave", "pointercancel"]) $("edCompare").addEventListener(ev, compare(false));
$("edCrop").addEventListener("pointerdown", cropDrag);
$("edCanvas").addEventListener("pointerdown", markStart);
$("edCanvas").addEventListener("pointermove", markMove);
$("edCanvas").addEventListener("pointerup", markEnd);
$("edCanvas").addEventListener("pointercancel", markEnd);
new ResizeObserver(() => ed.open && render()).observe($("edStage"));
