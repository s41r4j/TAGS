/* Tags photo editor.
   Edits are a recipe (geometry, adjustments, filter, markup) drawn live on a screen-sized
   preview and drawn once more at full resolution when saving. Saving writes a new file next
   to the original ("name (edited).jpg"); the original is never changed. The AI tools
   (Enhance, Remove background) replace the working picture and can be undone like any edit. */

const ADJUST = [
  ["exposure", "Exposure", -100, 100, "light"],
  ["brightness", "Brightness", -100, 100, "light"],
  ["contrast", "Contrast", -100, 100, "light"],
  ["highlights", "Highlights", -100, 100, "light"],
  ["shadows", "Shadows", -100, 100, "light"],
  ["saturation", "Saturation", -100, 100, "colour"],
  ["warmth", "Warmth", -100, 100, "colour"],
  ["tint", "Tint", -100, 100, "colour"],
  ["sharpness", "Sharpness", 0, 100, "detail"],
  ["blur", "Blur", 0, 100, "detail"],
  ["grain", "Grain", 0, 100, "detail"],
  ["vignette", "Vignette", 0, 100, "detail"],
];
const GROUPS = { light: "Light", colour: "Colour", detail: "Detail & effects" };
const EICON = {
  exposure: '<circle cx="12" cy="12" r="8.5"/><path d="M5.99 18.01 18.01 5.99"/><path d="M7 9.5h4M9 7.5v4M13.5 15h4"/>',
  brightness: '<circle cx="12" cy="12" r="3.6"/><path d="M12 3v2.2M12 18.8V21M3 12h2.2M18.8 12H21M5.6 5.6l1.6 1.6M16.8 16.8l1.6 1.6M5.6 18.4l1.6-1.6M16.8 7.2l1.6-1.6"/>',
  contrast: '<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5a8.5 8.5 0 0 1 0 17z" fill="currentColor" stroke="none"/>',
  highlights: '<circle cx="12" cy="11" r="4"/><path d="M12 3v1.6M5.5 5.5l1.1 1.1M18.5 5.5l-1.1 1.1M3.5 11h1.6M18.9 11h1.6M4 19.5h16"/>',
  shadows: '<path d="M19.5 14.6A8 8 0 1 1 9.4 4.5a6.4 6.4 0 0 0 10.1 10.1z"/>',
  saturation: '<path d="M12 3.5c3 3.7 6 7.1 6 10.6a6 6 0 0 1-12 0c0-3.5 3-6.9 6-10.6z"/><path d="M9 14.5a3 3 0 0 0 3 3"/>',
  warmth: '<path d="M10 4.8a2 2 0 0 1 4 0v9.1a4.2 4.2 0 1 1-4 0z"/><path d="M12 10v6.5"/>',
  tint: '<circle cx="9" cy="10" r="5"/><circle cx="15" cy="14" r="5"/>',
  sharpness: '<path d="M12 3.5 20.5 19h-17z"/><path d="M12 10v4.5"/>',
  blur: '<circle cx="12" cy="12" r="8.5" stroke-dasharray="2.2 2.6"/><circle cx="12" cy="12" r="3.5"/>',
  grain: '<circle cx="7" cy="7" r="1"/><circle cx="12" cy="9" r="1"/><circle cx="17" cy="6.5" r="1"/><circle cx="8" cy="13" r="1"/><circle cx="14.5" cy="13.5" r="1"/><circle cx="18" cy="17" r="1"/><circle cx="6.5" cy="18" r="1"/><circle cx="11.5" cy="17.5" r="1"/>',
  vignette: '<rect x="3.5" y="5" width="17" height="14" rx="3"/><ellipse cx="12" cy="12" rx="5" ry="3.8"/>',
  strength: '<path d="M4 17h16"/><path d="M4 17c3-9 13-9 16 0"/><path d="M12 17 15 11"/>',
  straighten: '<path d="M3.5 16 20.5 8"/><path d="M4 20h16"/>',
  thickness: '<path d="M4 7h16" stroke-width="1"/><path d="M4 12h16" stroke-width="2.2"/><path d="M4 17.5h16" stroke-width="3.4"/>',
  auto: '<path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.9L12 18.5l-1.8-5.8-5.7-1.9L10.2 9z"/>',
  rotl: '<path d="M8 4 4 8l4 4"/><path d="M4 8h9a7 7 0 1 1-6.5 9.5"/>',
  rotr: '<path d="m16 4 4 4-4 4"/><path d="M20 8h-9a7 7 0 1 0 6.5 9.5"/>',
  flipx: '<path d="M12 3v18" stroke-dasharray="2 2"/><path d="M9 7 4 17h5z"/><path d="m15 7 5 10h-5z"/>',
  flipy: '<path d="M3 12h18" stroke-dasharray="2 2"/><path d="M7 9 17 4v5z"/><path d="m7 15 10 5v-5z"/>',
  pen: '<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="m13.5 6.5 4 4"/>',
  rect: '<rect x="4" y="5.5" width="16" height="13" rx="1.5"/>',
  arrow: '<path d="M5 19 19 5"/><path d="M10 5h9v9"/>',
  hide: '<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 9.3h16M4 14.7h16M9.3 4v16M14.7 4v16"/>',
  enhance: '<path d="M12 3.5 13.8 9l5.7 1.8-5.7 1.9L12 18.5l-1.8-5.8-5.7-1.9L10.2 9z"/><path d="M19 3v3M17.5 4.5h3"/>',
  cutout: '<path d="M12 3.5a4 4 0 0 1 4 4c0 2.3-1.8 4.5-4 4.5s-4-2.2-4-4.5a4 4 0 0 1 4-4z"/><path d="M4.5 20.5c.8-4.2 3.9-6.5 7.5-6.5s6.7 2.3 7.5 6.5"/><path d="M3 3h3M18 3h3M3 3v3M21 3v3" />',
  reset: '<path d="M4.5 12a7.5 7.5 0 1 0 2.2-5.3L4.5 9"/><path d="M4.5 4.5V9H9"/>',
};
const eicon = (k) => svg(EICON[k] || "");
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
  ctx.drawImage(viewOf(st, b), -b.w / 2, -b.h / 2, b.w, b.h);
  ctx.restore();
}
/** An AI result shown at less than full strength: blended with the picture it came from. */
function viewOf(st, b) {
  const mix = st.mix ?? 1;
  if (!b.src || mix >= 1) return b.img;
  if (b.view && b.viewMix === mix) return b.view;
  const c = b.view || document.createElement("canvas");
  c.width = b.w;
  c.height = b.h;
  const x = c.getContext("2d");
  x.globalAlpha = 1;
  x.imageSmoothingQuality = "high";
  x.drawImage(b.src, 0, 0, b.w, b.h);
  x.globalAlpha = mix;
  x.drawImage(b.img, 0, 0);
  b.view = c;
  b.viewMix = mix;
  return c;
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
    $("edOrigTag").hidden = false;
    return;
  }
  $("edOrigTag").hidden = true;
  const [W, H] = frameOf(st);
  const [ow, oh] = cropping ? [W, H] : outputSize(st);
  const [bw, bh] = stageBox();
  const k = Math.min(bw / ow, bh / oh, 1);
  const cssW = Math.max(1, Math.round(ow * k)), cssH = Math.max(1, Math.round(oh * k));
  // Zoomed in, the preview is drawn with more pixels (up to the picture's own), so it stays sharp.
  const zk = cropping ? 1 : Math.max(1, edZoom.target);
  ed.drawnZoom = zk;
  const dpr = Math.min(devicePixelRatio || 1, 2) * zk;
  let pw = Math.round(cssW * dpr), ph = Math.round(cssH * dpr);
  let cap = (zk > 1 ? 4096 : 2600) / Math.max(pw, ph);
  if (zk > 1) cap = Math.min(cap, Math.max(ow / pw, 1 / zk));
  if (cap < 1) [pw, ph] = [Math.round(pw * cap), Math.round(ph * cap)];
  // Geometry is cached: dragging a slider only re-develops colours.
  const key = JSON.stringify([st.base, st.mix ?? 1, st.rot, st.flipX, st.flipY, st.angle, cropping ? 0 : st.crop, pw, ph]);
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
  histogram();
}
/* ---------- histogram and Auto ---------- */
let histAt = 0, histTimer = 0;
function histogram() {
  const hc = $("edHist");
  if (!hc) return;
  clearTimeout(histTimer);
  const wait = 120 - (performance.now() - histAt);
  if (wait > 0) return void (histTimer = setTimeout(histogram, wait));
  histAt = performance.now();
  const src = $("edCanvas");
  const k = Math.min(1, 240 / Math.max(src.width, src.height));
  const t = document.createElement("canvas");
  t.width = Math.max(1, Math.round(src.width * k));
  t.height = Math.max(1, Math.round(src.height * k));
  t.getContext("2d").drawImage(src, 0, 0, t.width, t.height);
  const d = t.getContext("2d", { willReadFrequently: true }).getImageData(0, 0, t.width, t.height).data;
  const bins = [new Float32Array(256), new Float32Array(256), new Float32Array(256)];
  for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 8) for (let c = 0; c < 3; c++) bins[c][d[i + c]]++;
  const W = (hc.width = hc.offsetWidth * 2), H = (hc.height = hc.offsetHeight * 2);
  const x = hc.getContext("2d");
  let max = 1;
  for (const b of bins) for (let i = 2; i < 254; i++) max = Math.max(max, b[i]);
  x.globalCompositeOperation = "lighter";
  ["rgba(255,80,80,.55)", "rgba(80,220,120,.5)", "rgba(80,140,255,.6)"].forEach((col, c) => {
    x.fillStyle = col;
    x.beginPath();
    x.moveTo(0, H);
    for (let i = 0; i < 256; i++) x.lineTo((i / 255) * W, H - Math.min(1, Math.sqrt(bins[c][i] / max)) * (H - 4));
    x.lineTo(W, H);
    x.fill();
  });
}
/** A gentle one-click correction from the picture's own tones. */
function autoAdjust() {
  const g = ed.geo?.canvas;
  if (!g) return;
  const k = Math.min(1, 320 / Math.max(g.width, g.height));
  const t = document.createElement("canvas");
  t.width = Math.max(1, Math.round(g.width * k));
  t.height = Math.max(1, Math.round(g.height * k));
  t.getContext("2d").drawImage(g, 0, 0, t.width, t.height);
  const d = t.getContext("2d", { willReadFrequently: true }).getImageData(0, 0, t.width, t.height).data;
  const lum = [], chroma = [];
  for (let i = 0; i < d.length; i += 4) {
    if (d[i + 3] < 8) continue;
    const [r, gg, b] = [d[i] / 255, d[i + 1] / 255, d[i + 2] / 255];
    lum.push(0.2126 * r + 0.7152 * gg + 0.0722 * b);
    chroma.push(Math.max(r, gg, b) - Math.min(r, gg, b));
  }
  if (!lum.length) return;
  lum.sort((a, b) => a - b);
  const q = (p) => lum[Math.min(lum.length - 1, Math.floor(p * lum.length))];
  const [lo, mid, hi] = [q(0.01), q(0.5), q(0.99)];
  const sat = chroma.reduce((a, b) => a + b, 0) / chroma.length;
  const clamp = (v, a, b) => Math.round(Math.max(a, Math.min(b, v)));
  const a = {};
  a.exposure = clamp((Math.log2(toLin(0.46) / Math.max(0.005, toLin(mid))) / 2) * 100 * 0.7, -45, 45);
  a.contrast = clamp((0.85 - (hi - lo)) * 70, -10, 30);
  a.shadows = lo < 0.04 ? clamp((0.04 - lo) * 500, 0, 25) : 0;
  a.highlights = hi > 0.97 ? -clamp((hi - 0.97) * 900, 0, 30) : 0;
  a.saturation = sat < 0.18 ? clamp((0.18 - sat) * 120, 0, 15) : 0;
  a.warmth = 0;
  for (const [key, v] of Object.entries(a)) if (v) ed.st.adj[key] = v; else delete ed.st.adj[key];
  commit();
  renderTab();
  render();
  toast("Auto adjusted. Fine-tune with the sliders, or ⌘Z to undo.");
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
function slider(label, value, lo, hi, onInput, onDone, fmt = (x) => (x > 0 ? "+" + x : String(x)), icon = "", rest = lo < 0 ? 0 : lo) {
  const row = el("label", "ed-slider" + (lo < 0 ? " bipolar" : ""));
  const out = el("output", "", fmt(value));
  const r = Object.assign(document.createElement("input"), { type: "range", min: lo, max: hi, step: 1, value });
  const paint = () => {
    const v = Number(r.value);
    const pos = (x) => ((x - lo) / (hi - lo)) * 100 + "%";
    const [a, b] = v < rest ? [pos(v), pos(rest)] : [pos(rest), pos(v)];
    r.style.setProperty("--a", a);
    r.style.setProperty("--b", b);
    row.classList.toggle("changed", v !== rest);
  };
  r.oninput = () => {
    out.textContent = fmt(Number(r.value));
    paint();
    onInput(Number(r.value));
  };
  r.onchange = onDone;
  // Double-click a slider to reset it.
  row.ondblclick = () => {
    r.value = rest;
    r.oninput();
    onDone();
  };
  row.title = "Double-click to reset";
  row.append(icon ? eicon(icon) : el("span"), el("span", "lbl", label), out, r);
  paint();
  return row;
}
function edTile(label, icon, on, fn) {
  const b = el("button", "ed-tile" + (on ? " on" : ""));
  b.type = "button";
  b.append(typeof icon === "string" ? eicon(icon) : icon, el("span", "", label));
  b.onclick = fn;
  return b;
}
function pill(label, icon, fn, cls = "") {
  const b = el("button", "ed-pill " + cls);
  b.type = "button";
  if (icon) b.append(eicon(icon));
  b.append(el("span", "", label));
  b.onclick = fn;
  return b;
}
const TAB_NAMES = { adjust: "Adjust", filters: "Filters", crop: "Crop & rotate", markup: "Markup", ai: "AI tools" };
function renderTab() {
  document.querySelectorAll("#edTabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === ed.tab));
  const body = $("edBody");
  const st = ed.st;
  body.replaceChildren();
  $("edNote").textContent = "";
  $("edPanelTitle").textContent = TAB_NAMES[ed.tab];
  const act = $("edPanelAct");
  act.replaceChildren();
  $("edWrap").classList.toggle("marking", ed.tab === "markup");
  $("edZoomBar").hidden = ed.tab === "crop";
  const redraw = () => {
    commit();
    renderTab();
    render();
  };
  if (ed.tab === "adjust") {
    act.append(pill("Auto", "auto", autoAdjust, "accent"));
    const hist = el("div", "ed-hist");
    const hc = document.createElement("canvas");
    hc.id = "edHist";
    hist.append(hc);
    body.append(hist);
    for (const [g, gname] of Object.entries(GROUPS)) {
      const box = el("div", "ed-group");
      const head = el("div", "ed-group-head");
      head.append(el("h4", "", gname));
      const keys = ADJUST.filter((x) => x[4] === g).map((x) => x[0]);
      if (keys.some((k) => st.adj[k])) {
        const r = el("button", "ed-link", "Reset");
        r.type = "button";
        r.onclick = () => {
          keys.forEach((k) => delete st.adj[k]);
          redraw();
        };
        head.append(r);
      }
      box.append(head);
      for (const [k, label, lo, hi] of ADJUST.filter((x) => x[4] === g)) {
        box.append(
          slider(label, st.adj[k] || 0, lo, hi, (x) => {
            st.adj[k] = x;
            render();
          }, commit, undefined, k),
        );
      }
      body.append(box);
    }
    requestAnimationFrame(histogram);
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
        redraw();
      };
      grid.append(b);
    }
    body.append(grid);
    $("edNote").textContent = "Filters add to your adjustments.";
  } else if (ed.tab === "crop") {
    act.append(pill("Reset", "reset", () => {
      Object.assign(st, { rot: 0, flipX: false, flipY: false, angle: 0, crop: { x: 0, y: 0, w: 1, h: 1 } });
      ed.aspect = 0;
      ed.geo = null;
      redraw();
    }));
    const ratioIcon = (r) => {
      const i = el("i", "ed-ratio");
      const [w, h] = r > 0 ? (r >= 1 ? [18, 18 / r] : [18 * r, 18]) : [18, 13];
      Object.assign(i.style, { width: w + "px", height: h + "px", borderStyle: r === 0 ? "dashed" : "solid" });
      return i;
    };
    const ratios = [["Free", 0], ["Original", -1], ["Square", 1], ["4:5", 4 / 5], ["3:2", 3 / 2], ["16:9", 16 / 9], ["9:16", 9 / 16], ["5:4", 5 / 4]];
    const grid = el("div", "ed-tiles");
    for (const [name, r] of ratios) {
      const ir = r === -1 ? ed.bases[st.base].w / ed.bases[st.base].h : r;
      grid.append(edTile(name, ratioIcon(ir), ed.aspect === r, () => {
        ed.aspect = r;
        if (r) fitAspect();
        redraw();
      }));
    }
    body.append(el("h4", "", "Aspect ratio"), grid);
    const turns = el("div", "ed-tiles");
    const act2 = (label, icon, fn) => edTile(label, icon, false, () => {
      fn();
      ed.geo = null;
      redraw();
    });
    turns.append(
      act2("Left", "rotl", () => turn(-1)),
      act2("Right", "rotr", () => turn(1)),
      act2("Flip", "flipx", () => (st.flipX = !st.flipX)),
      act2("Flip ↕", "flipy", () => (st.flipY = !st.flipY)),
    );
    body.append(el("h4", "", "Rotate & flip"), turns);
    body.append(
      slider("Straighten", st.angle, -45, 45, (x) => {
        st.angle = x;
        render();
      }, commit, (x) => `${x > 0 ? "+" : ""}${x}°`, "straighten"),
    );
    $("edNote").textContent = "Drag the frame or its corners. Straightening zooms in just enough to keep the corners filled.";
  } else if (ed.tab === "markup") {
    if (st.marks.length) act.append(pill(`Clear (${st.marks.length})`, "reset", () => {
      st.marks = [];
      redraw();
    }));
    const tools = el("div", "ed-tiles");
    for (const [id, name, icon] of [["pen", "Pen", "pen"], ["rect", "Box", "rect"], ["arrow", "Arrow", "arrow"], ["blur", "Hide", "hide"]]) {
      tools.append(edTile(name, icon, ed.tool === id, () => {
        ed.tool = id;
        renderTab();
      }));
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
      body.append(slider("Thickness", ed.width, 1, 30, (x) => (ed.width = x), () => {}, String, "thickness", 5));
    }
    $("edNote").textContent = ed.tool === "blur" ? "Drag over faces, plates or text to pixelate them." : "Draw on the picture.";
  } else if (ed.tab === "ai") {
    renderAi(body);
  }
}
/* ---------- AI tab ---------- */
const AI_SIZES = [[1, "Same size"], [2, "×2"], [4, "×4"]];
function renderAi(body) {
  const have = ed.tools || {};
  const st = ed.st;
  const [w, h] = outputSize(st);
  const card = (icon, title, sub) => {
    const c = el("div", "ed-card");
    const head = el("div", "ed-card-head");
    const t = el("div");
    t.append(el("b", "", title), el("span", "", sub));
    head.append(eicon(icon), t);
    c.append(head);
    return c;
  };
  // Enhance
  const en = card("enhance", "Enhance", "Cleans up noise and blur and restores edges and lettering, with Real-ESRGAN. Best on soft, small or noisy pictures; on sharp photos it can smooth fine texture, so use Strength.");
  const fits = (sc) => w * sc * h * sc <= 64e6;
  if (!fits(ed.aiScale ?? 1)) ed.aiScale = 1;
  const seg = el("div", "ed-seg");
  for (const [sc, name] of AI_SIZES) {
    const b = el("button", (ed.aiScale ?? 1) === sc ? "on" : "", name);
    b.type = "button";
    b.disabled = !fits(sc);
    // The size is already written under the buttons; only explain a size that can't be made.
    if (!fits(sc)) b.title = "Over 64 MP: crop first";
    b.onclick = () => {
      ed.aiScale = sc;
      renderTab();
    };
    seg.append(b);
  }
  const sc = ed.aiScale ?? 1;
  const est = el("span", "ed-est", `${(w * sc).toLocaleString()} × ${(h * sc).toLocaleString()}`);
  api("edit/estimate?" + new URLSearchParams({ w, h, scale: sc }))
    .then((r) => r.ok && (est.textContent = `${(w * sc).toLocaleString()} × ${(h * sc).toLocaleString()} · about ${dur(r.seconds)}`))
    .catch(() => {});
  const go = el("button", "primary ed-go", "Enhance");
  go.type = "button";
  go.disabled = !have.enhance || !fits(sc);
  go.onclick = guard(() => runAi("enhance", sc));
  en.append(seg, est, go);
  const b = ed.bases[st.base];
  if (b?.src && b.kind === "enhance") {
    en.append(slider("Strength", Math.round((st.mix ?? 1) * 100), 0, 100, (x) => {
      st.mix = x / 100;
      render();
    }, commit, (x) => x + "%", "strength", 100));
  }
  body.append(en);
  // Remove background
  const cut = card("cutout", "Remove background", "Keeps the main subject on a transparent background, with BiRefNet-lite. Saves as PNG.");
  const mb = Math.round((have.cutout_download || 0) / 1048576);
  const ce = el("span", "ed-est", mb ? `The first time, Tags downloads this tool's model (${mb} MB) from Hugging Face. After that it runs offline, in about 10 s.` : L("About 10 s on this Mac"));
  const go2 = el("button", "primary ed-go", "Remove background");
  go2.type = "button";
  go2.disabled = !have.cutout;
  go2.onclick = guard(() => runAi("cutout"));
  cut.append(ce, go2);
  body.append(cut);
  $("edNote").textContent = have.enhance || have.cutout
    ? L("Runs on this Mac only, nothing is uploaded. You can stop it at any time, and ⌘Z undoes it.")
    : "The AI models aren't installed. Run scripts/setup.sh to add them.";
}
const dur = (s) => (s < 60 ? `${Math.max(1, Math.round(s))} s` : `${Math.floor(s / 60)} min ${Math.round(s % 60)} s`);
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
function busy(text, opts = {}) {
  $("edBusy").hidden = !text;
  $("edBusyText").textContent = text || "";
  $("edBusySub").textContent = opts.sub || "";
  $("edStop").hidden = !opts.stoppable;
  $("edStop").disabled = false;
  $("edStop").textContent = "Stop";
  $("edProg").hidden = !opts.progress;
  $("edProg").classList.toggle("indeterminate", opts.progress === "indeterminate");
  $("edProgBar").style.width = "0";
  for (const b of document.querySelectorAll("#editor button, #editor select")) if (b.id !== "edStop") b.disabled = !!text;
  if (!text) {
    syncBar();
    if (ed.open && ed.tab === "ai") renderTab();
  }
}
/** Follow the running AI job until it ends. */
function watchJob(kind, expect) {
  let t0 = performance.now();
  let alive = true;
  let dl = false;
  const tick = async () => {
    if (!alive) return;
    const p = await api("edit/progress").catch(() => null);
    if (!alive) return;
    // After a model download the tool itself starts: time it from there.
    if (dl && p?.running && p.kind !== "download") {
      dl = false;
      t0 = performance.now();
      $("edBusyText").textContent = kind === "cutout" ? "Removing the background" : "Enhancing";
      $("edProg").classList.toggle("indeterminate", kind === "cutout");
      $("edProgBar").style.width = "0";
    }
    const secs = (performance.now() - t0) / 1000;
    if (p?.running && p.kind === "download") {
      $("edProg").classList.remove("indeterminate");
      $("edBusyText").textContent = "Downloading the model, once";
      $("edProgBar").style.width = ((p.done / Math.max(1, p.total)) * 100).toFixed(1) + "%";
      $("edBusySub").textContent = p.stopping ? "Stopping…" : `${p.done} of ${p.total} MB`;
      dl = true;
    } else if (p?.running && p.total > 1) {
      const f = p.done / p.total;
      $("edProgBar").style.width = (f * 100).toFixed(1) + "%";
      const left = f > 0.03 ? (secs / f) * (1 - f) : expect - secs;
      $("edBusySub").textContent = p.stopping ? "Stopping…" : `${Math.round(f * 100)}% · ${dur(secs)} so far · about ${dur(Math.max(1, left))} left`;
    } else {
      $("edBusySub").textContent = p?.stopping ? "Stopping…" : `${dur(secs)} so far${expect ? ` · usually about ${dur(expect)}` : ""}`;
    }
    setTimeout(tick, 400);
  };
  tick();
  return () => (alive = false);
}
async function runAi(kind, scale = 1) {
  const [w, h] = outputSize(ed.st);
  const est = kind === "enhance" ? await api("edit/estimate?" + new URLSearchParams({ w, h, scale })).catch(() => ({})) : { seconds: 10 };
  busy(kind === "cutout" ? "Removing the background" : scale === 1 ? "Enhancing" : `Enhancing to ×${scale}`, {
    stoppable: true,
    progress: kind === "enhance" ? "bar" : "indeterminate",
    sub: "Preparing…",
  });
  const t0 = performance.now();
  const stopWatch = watchJob(kind, est.seconds || 0);
  try {
    const srcCanvas = renderFull(false);
    const src = await blobOf(srcCanvas, "image/png");
    const r = await fetch(`/api/edit/${kind}?` + new URLSearchParams({ scale }), { method: "POST", body: await src.arrayBuffer() });
    if (!r.ok) {
      const msg = (await r.json().catch(() => ({}))).error || "That didn't work.";
      if (msg === "Stopped") return toast("Stopped. Nothing was changed.");
      throw Error(msg);
    }
    const img = await createImageBitmap(await r.blob());
    const alpha = kind === "cutout" || ed.bases[ed.st.base].alpha;
    ed.bases.push({ img, w: img.width, h: img.height, alpha, kind, src: kind === "enhance" ? srcCanvas : null });
    // The geometry is now part of the picture; adjustments and markup carry over.
    Object.assign(ed.st, { base: ed.bases.length - 1, mix: 1, rot: 0, flipX: false, flipY: false, angle: 0, crop: { x: 0, y: 0, w: 1, h: 1 } });
    ed.geo = null;
    if (alpha) $("edFormat").value = "png";
    commit();
    toast(`${kind === "cutout" ? "Background removed" : `Enhanced, ${img.width.toLocaleString()} × ${img.height.toLocaleString()}`} in ${dur((performance.now() - t0) / 1000)}.${kind === "enhance" ? " Lower Strength to keep more of the original texture." : ""}`);
  } finally {
    stopWatch();
    busy("");
    renderTab();
    render();
  }
}
/** Save the edited picture: next to the original, or (`as`) where the user picks. */
async function saveEdit(as = false) {
  const fmt = $("edFormat").value;
  const png = fmt === "png";
  if (as) {
    if (!hasNative) return toast("Save as… needs the Tags app window.");
    const name = (filename(ed.path).replace(/\.[^.]+$/, "") || "Picture") + " (edited)." + (png ? "png" : "jpg");
    const dir = ed.path.replace(/[\\/][^\\/]*$/, "");
    if (!(await native("pick-save", { title: "Save a copy", name, ext: png ? "png" : "jpg", dir }))) return;
  }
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
    const q = { hash: ed.hash, ext: png ? "png" : "jpg", suffix: "edited" };
    if (as) q.to = "chosen";
    const r = await fetch("/api/edit/save?" + new URLSearchParams(q), { method: "POST", body: await blob.arrayBuffer() });
    const v = await r.json().catch(() => ({}));
    if (!r.ok) throw Error(v.error || "Couldn't save.");
    ed.dirty = false;
    closeEditor(true);
    toast(`Saved “${v.name}”${as ? "" : v.indexed ? " next to the original" : " in Pictures › Tags edits"}`, {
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
  Object.assign(ed, { open: true, hash: item.hash, path: item.path || "", bases: [], st: FRESH(), hist: [], fut: [], tab: "adjust", aspect: 0, geo: null, dirty: false, drawing: null, comparing: false });
  edZoom.attach($("edWrap"));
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
  // Undone back to the start counts as no edits.
  const changed = ed.dirty && ed.hist.length > 1 && ed.hist[ed.hist.length - 1] !== ed.hist[0];
  if (!force && changed && performance.now() - ed.escAt > 2500) {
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
  if (e.key === "\\" && !e.repeat && !/input|select|textarea/i.test(e.target.tagName)) {
    ed.comparing = true;
    render();
    addEventListener("keyup", function up(k) {
      if (k.key !== "\\") return;
      removeEventListener("keyup", up);
      ed.comparing = false;
      render();
    });
    return true;
  }
  if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    guard(() => saveEdit(e.shiftKey))();
    return true;
  }
  const typing = /input|select|textarea/i.test(e.target.tagName);
  if (mod && e.key.toLowerCase() === "c" && !typing && !String(getSelection())) {
    e.preventDefault();
    guard(copyEdited)();
    return true;
  }
  if (mod && (e.key === "=" || e.key === "+")) return e.preventDefault(), zoomEditor(1.5), true;
  if (mod && (e.key === "-" || e.key === "_")) return e.preventDefault(), zoomEditor(1 / 1.5), true;
  if (mod && e.key === "0") return e.preventDefault(), edZoom.reset(), true;
  return ["ArrowLeft", "ArrowRight"].includes(e.key) || mod;
}

$("edTabs").onclick = (e) => {
  const t = e.target.closest("button")?.dataset.tab;
  if (!t || t === ed.tab) return;
  ed.tab = t;
  // The crop frame works on the whole picture.
  if (t === "crop") edZoom.reset(0);
  ed.geo = null;
  renderTab();
  render();
};
$("edUndo").onclick = editorUndo;
$("edRedo").onclick = editorRedo;
$("edReset").onclick = () => {
  // Back to the original picture: every adjustment, crop, markup and AI step (⌘Z brings them back).
  ed.st = FRESH();
  ed.aspect = 0;
  commit();
  afterJump();
};
$("edSave").onclick = guard(() => saveEdit(false));
$("edStop").onclick = async () => {
  $("edStop").disabled = true;
  $("edStop").textContent = "Stopping…";
  await fetch("/api/edit/stop", { method: "POST", body: new ArrayBuffer(0) }).catch(() => {});
};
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
new ResizeObserver(() => {
  if (!ed.open) return;
  render();
  requestAnimationFrame(() => edZoom.refit());
}).observe($("edStage"));

/* ---------- zoom, copy and the right-click menu ---------- */
let sharpTimer = 0;
const edZoom = new SmoothZoom(() => $("edStage"), {
  max: 16,
  onApply(z) {
    const t = z.target;
    $("edZoomPct").textContent = t === 1 ? "Fit" : `${Math.round(t * 100)}%`;
    $("edZoomOut").disabled = t <= 1;
    $("edStage").classList.toggle("zoomed", t > 1);
    // Once the zoom settles, redraw with enough pixels for it.
    clearTimeout(sharpTimer);
    if (!z.anim && Math.abs(t - (ed.drawnZoom || 1)) > 0.05) sharpTimer = setTimeout(() => ed.open && render(), 90);
  },
});
function zoomEditor(f, cx, cy) {
  if (ed.tab === "crop" || ed.comparing) return;
  edZoom.by(f, cx, cy);
}
$("edZoomIn").onclick = () => zoomEditor(1.5);
$("edZoomOut").onclick = () => zoomEditor(1 / 1.5);
$("edZoomPct").onclick = () => edZoom.reset();
$("edStage").addEventListener(
  "wheel",
  (e) => {
    if (!ed.open || !$("edBusy").hidden || e.target.closest(".ed-zoom")) return;
    e.preventDefault();
    if (ed.tab === "crop" || ed.comparing) return;
    edZoom.wheel(e);
  },
  { passive: false },
);
// Pan a zoomed picture: drag it (except while drawing), drag with the middle button, or hold
// Space and drag.
let edPan = null, spaceDown = false;
addEventListener("keydown", (e) => {
  if (ed.open && e.code === "Space" && !/input|select|textarea|button/i.test(e.target.tagName)) {
    spaceDown = true;
    $("edStage").classList.add("can-pan");
    e.preventDefault();
  }
});
addEventListener("keyup", (e) => {
  if (e.code === "Space") {
    spaceDown = false;
    $("edStage").classList.remove("can-pan");
  }
});
$("edStage").addEventListener(
  "pointerdown",
  (e) => {
    if (edZoom.target <= 1 || e.target.closest(".ed-zoom, .ed-crop, .ed-busy")) return;
    const drawing = ed.tab === "markup" && e.button === 0 && !spaceDown;
    if (!(e.button === 1 || (e.button === 0 && !drawing))) return;
    e.preventDefault();
    e.stopPropagation();
    edPan = { x: e.clientX, y: e.clientY, id: e.pointerId };
    $("edStage").setPointerCapture(e.pointerId);
    $("edStage").classList.add("panning");
  },
  true,
);
$("edStage").addEventListener("pointermove", (e) => {
  if (!edPan || e.pointerId !== edPan.id) return;
  edZoom.pan(e.clientX - edPan.x, e.clientY - edPan.y);
  edPan.x = e.clientX;
  edPan.y = e.clientY;
});
for (const ev of ["pointerup", "pointercancel"])
  $("edStage").addEventListener(ev, () => {
    edPan = null;
    $("edStage").classList.remove("panning");
  });
$("edCanvas").addEventListener("dblclick", (e) => {
  if (ed.tab === "markup" || ed.tab === "crop") return;
  if (edZoom.target > 1) edZoom.reset();
  else edZoom.to(2, e.clientX, e.clientY, 280);
});
/** The edited picture, full size, on the clipboard. */
async function copyEdited() {
  if (!ed.bases.length) return;
  busy("Copying…");
  try {
    const blob = await blobOf(renderFull(true), "image/png");
    await copyPicture({ png: await blob.arrayBuffer() });
  } finally {
    busy("");
  }
}
function geoEdit(fn) {
  fn();
  ed.geo = null;
  commit();
  renderTab();
  render();
}
$("edStage").addEventListener("contextmenu", (e) => {
  if (!ed.open || !ed.bases.length || !$("edBusy").hidden) return e.preventDefault();
  const mac = /Mac/.test(navigator.platform);
  const crop = ed.tab === "crop";
  const tools = ed.tools || {};
  contextMenu(e, [
    { label: "Copy picture", icon: MI.copy, key: "⌘C", run: copyEdited },
    { label: "Save copy", icon: MI.save, key: "⌘S", run: () => saveEdit(false) },
    { label: "Save as…", icon: MI.saveas, key: "⇧⌘S", hidden: !hasNative, run: () => saveEdit(true) },
    "-",
    { label: "Undo", icon: MI.undo, key: "⌘Z", disabled: ed.hist.length < 2, run: editorUndo },
    { label: "Redo", icon: MI.redo, key: "⇧⌘Z", disabled: !ed.fut.length, run: editorRedo },
    { label: ed.comparing ? "Back to the edit" : "Show the original", icon: MI.compare, key: "\\", run: () => ((ed.comparing = !ed.comparing), render()) },
    "-",
    { label: "Zoom in", icon: MI.zin, key: "⌘+", hidden: crop, run: () => zoomEditor(1.5, e.clientX, e.clientY) },
    { label: "Zoom out", icon: MI.zout, key: "⌘−", hidden: crop, disabled: edZoom.target <= 1, run: () => zoomEditor(1 / 1.5) },
    { label: "Fit", icon: MI.fit, key: "⌘0", hidden: crop, disabled: edZoom.target <= 1, run: () => edZoom.reset() },
    "-",
    { label: "Rotate left", icon: MI.rotl, run: () => geoEdit(() => turn(-1)) },
    { label: "Rotate right", icon: MI.rotr, run: () => geoEdit(() => turn(1)) },
    { label: "Flip horizontally", icon: MI.flip, run: () => geoEdit(() => (ed.st.flipX = !ed.st.flipX)) },
    { label: "Auto adjust", icon: MI.auto, run: () => (render(), requestAnimationFrame(autoAdjust)) },
    "-",
    {
      label: "Enhance…", icon: MI.enhance, disabled: !tools.enhance, run: () => {
        ed.tab = "ai";
        renderTab();
        render();
      },
    },
    { label: "Remove background", icon: MI.cutout, disabled: !tools.cutout, run: () => runAi("cutout") },
    "-",
    { label: mac ? "Show original in Finder" : "Show original in folder", icon: MI.finder, hidden: !ed.path, run: () => api("reveal", { path: ed.path }) },
    { label: "Undo every edit", icon: MI.reset, danger: true, disabled: ed.hist.length < 2, run: () => $("edReset").click() },
  ]);
});
