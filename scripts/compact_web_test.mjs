// Exercise the download page without a browser, network or real user files.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import vm from "node:vm";

const script = readFileSync(new URL("../site/assets/js/site.js", import.meta.url), "utf8");
const source = script.slice(script.indexOf("const mb ="), script.indexOf("/* Arriving from"));
const data = Buffer.alloc(4 * 1048576 + 123, 17);
const asset = { size: data.length, digest: "sha256:" + createHash("sha256").update(data).digest("hex"), name: "test.tagsupdate" };
const saved = new Map();
const cache = {
  match: async (k) => saved.get(k)?.clone(),
  put: async (k, v) => saved.set(k, v),
  delete: async (k) => saved.delete(k),
};
let clicks = 0, attempts = 0, served = 0;
const getPatch = vm.runInNewContext(source + "\ngetPatch", {
  URL, Blob, Response, AbortSignal, performance, crypto,
  location: { href: "https://example.org/TAGS/download.html" },
  caches: { open: async () => cache },
  setTimeout: (fn) => fn(),
  document: { createElement: () => ({ click: () => clicks++ }) },
  fetch: async (_, { headers }) => {
    if (++attempts === 1) throw Error("interruption");
    const [first, end] = headers.Range.slice(6).split("-").map(Number);
    served += end - first + 1;
    return new Response(data.subarray(first, end + 1), {
      status: 206, headers: { "Content-Range": `bytes ${first}-${end}/${data.length}` },
    });
  },
});
const firstKey = "https://example.org/TAGS/updates/v1/test.tagsupdate?chunk=0&hash=" + asset.digest;
saved.set(firstKey, new Response(data.subarray(0, 1048576)));
await getPatch("v1", asset, () => {});
assert.equal(served, data.length - 1048576);
assert.equal(saved.size, 0);
assert.equal(clicks, 1);
await assert.rejects(getPatch("v1", { ...asset, digest: "bad" }, () => {}), /checksum/);
assert.equal(clicks, 1);
console.log("Android website resume, retry and checksum checks passed.");
