// Runs the desktop editor's own colour and texture code (ui/editor.js) on a small test picture
// and writes what it gives to android/app/src/test/resources/editor_reference.json, which the
// Android app's unit tests (EditorTest.kt) compare with the phone's port, so an edit looks the
// same on both.
//
//     node scripts/android_editor_reference.js
const fs = require("fs");
const path = require("path");
const vm = require("vm");

const root = path.resolve(__dirname, "..");
const src = fs.readFileSync(path.join(root, "ui", "editor.js"), "utf8");
// Only the parts with no page in them: the tables, then the colour and texture functions.
const take = (from, to) => {
  const a = src.indexOf(from), b = src.indexOf(to, a);
  if (a < 0 || b < 0) throw Error(`editor.js has changed: no "${from}" … "${to}"`);
  return src.slice(a, b);
};
const code = [
  take("const ADJUST = [", "const GROUPS"),
  take("const FILTERS = {", "const MARK_COLORS"),
  take("function effective(st)", "/** Markup:"),
].join("\n");
const ctx = { Math, Uint8ClampedArray, Object };
vm.createContext(ctx);
vm.runInContext(code + "\nthis.effective = effective; this.colourPlan = colourPlan; this.develop = develop; this.FILTERS = FILTERS;", ctx);

// A 40 × 28 test picture: gradients in each channel, a dark corner and a bright patch.
const W = 40, H = 28;
const picture = () => {
  const d = new Uint8ClampedArray(W * H * 4);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const i = (y * W + x) * 4;
      d[i] = (x * 255) / (W - 1);
      d[i + 1] = (y * 255) / (H - 1);
      d[i + 2] = ((x + y) * 97) % 256;
      if (x < 6 && y < 6) d[i] = d[i + 1] = d[i + 2] = 8;
      if (x > 30 && y > 18) d[i] = d[i + 1] = d[i + 2] = 250;
      d[i + 3] = 255;
    }
  return d;
};
// A stand-in for the page's canvas: develop() only reads and writes its pixels.
const canvas = (data) => {
  const img = { data };
  return { width: W, height: H, getContext: () => ({ getImageData: () => img, putImageData: () => {} }), img };
};

const FRESH = { adj: {}, filter: "none" };
const recipes = [
  { name: "exposure +40", adj: { exposure: 40 } },
  { name: "brightness -30", adj: { brightness: -30 } },
  { name: "contrast +60 shadows +40 highlights -50", adj: { contrast: 60, shadows: 40, highlights: -50 } },
  { name: "contrast -70", adj: { contrast: -70 } },
  { name: "saturation -100", adj: { saturation: -100 } },
  { name: "saturation +80 warmth +60 tint -40", adj: { saturation: 80, warmth: 60, tint: -40 } },
  { name: "blur 40", adj: { blur: 40 } },
  { name: "sharpness 70", adj: { sharpness: 70 } },
  { name: "vignette 80", adj: { vignette: 80 } },
  ...Object.keys(ctx.FILTERS).filter((f) => f !== "none").map((f) => ({ name: "filter " + f, adj: {}, filter: f })),
  { name: "filter drama + exposure -20", adj: { exposure: -20 }, filter: "drama" },
];
const out = { width: W, height: H, picture: Array.from(picture()), cases: [] };
for (const r of recipes) {
  const st = { ...FRESH, ...r };
  const plan = ctx.colourPlan(ctx.effective(st));
  const c = canvas(picture());
  ctx.develop(c, st, 2.5);
  out.cases.push({
    name: r.name, adj: st.adj, filter: st.filter,
    luts: plan.luts.map((t) => Array.from(t)), matrix: plan.m, px: 2.5,
    pixels: Array.from(c.img.data), grain: !!(st.adj.grain || ctx.FILTERS[st.filter]?.adj?.grain),
  });
}
const dest = path.join(root, "android", "app", "src", "test", "resources", "editor_reference.json");
fs.writeFileSync(dest, JSON.stringify(out));
console.log(`${out.cases.length} cases written to ${path.relative(root, dest)}`);
