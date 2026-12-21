/* Tags website: navigation, reveals, and the hero's live search over real Tags output. */
(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

  /* ---------- Navigation ---------- */
  const nav = $("#nav");
  const onScroll = () => nav && nav.classList.toggle("scrolled", scrollY > 8);
  addEventListener("scroll", onScroll, { passive: true });
  onScroll();
  const menu = $("#menuBtn");
  if (menu) menu.addEventListener("click", () => {
    const open = nav.classList.toggle("open");
    menu.setAttribute("aria-expanded", open);
  });
  $$(".nav-links a").forEach((a) => a.addEventListener("click", () => nav.classList.remove("open")));

  /* ---------- Reveal on scroll ---------- */
  const io = new IntersectionObserver((es) => {
    for (const e of es) if (e.isIntersecting) { e.target.classList.add("in"); io.unobserve(e.target); }
  }, { rootMargin: "0px 0px -8% 0px" });
  $$(".reveal").forEach((el) => io.observe(el));

  /* Cards light up under the pointer. */
  $$(".card").forEach((c) => c.addEventListener("pointermove", (e) => {
    const r = c.getBoundingClientRect();
    c.style.setProperty("--mx", `${e.clientX - r.left}px`);
    c.style.setProperty("--my", `${e.clientY - r.top}px`);
  }));

  /* The hero window straightens as it scrolls into view. */
  const win = $("#heroWindow");
  if (win && !reduce) {
    const tilt = () => {
      const r = win.getBoundingClientRect();
      const p = Math.min(1, Math.max(0, 1 - (r.top - 80) / (innerHeight * 0.7)));
      win.style.setProperty("--tilt", `${(1 - p) * 14}deg`);
      win.style.setProperty("--scale", `${0.94 + p * 0.06}`);
    };
    addEventListener("scroll", tilt, { passive: true });
    addEventListener("resize", tilt);
    tilt();
  } else if (win) { win.style.setProperty("--tilt", "0deg"); win.style.setProperty("--scale", "1"); }

  /* Count up the measured numbers once. */
  const countIO = new IntersectionObserver((es) => {
    for (const e of es) {
      if (!e.isIntersecting) continue;
      countIO.unobserve(e.target);
      const el = e.target, to = parseFloat(el.dataset.count), dec = (el.dataset.count.split(".")[1] || "").length;
      const pre = el.dataset.prefix || "", suf = el.dataset.suffix || "";
      const sufHtml = suf ? `<small>${esc(suf)}</small>` : "";
      if (reduce) continue;
      const t0 = performance.now(), dur = 1400;
      const step = (t) => {
        const k = Math.min(1, (t - t0) / dur), v = to * (1 - Math.pow(1 - k, 3));
        el.innerHTML = `${esc(pre)}${v.toFixed(dec)}${sufHtml}`;
        if (k < 1) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    }
  }, { threshold: 0.6 });
  $$("[data-count]").forEach((el) => countIO.observe(el));

  /* Copy buttons. */
  $$(".copy").forEach((b) => b.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(b.dataset.copy); b.textContent = "Copied"; } catch { b.textContent = "Select and copy"; }
    setTimeout(() => (b.textContent = "Copy"), 1800);
  }));

  /* The film: one click plays it with sound. */
  const film = $("#filmVideo"), play = $("#filmPlay");
  if (film && play) {
    play.addEventListener("click", () => { film.controls = true; film.play(); play.style.opacity = 0; setTimeout(() => (play.hidden = true), 300); });
    film.addEventListener("ended", () => { play.hidden = false; play.style.opacity = 1; film.controls = false; });
  }

  /* ---------- Downloads: the newest installer for the visitor's system, one click away ---------- */
  const ua = navigator.userAgent, plat = navigator.platform || "";
  const os = /Android/.test(ua) ? "android" : /Win/.test(plat) || /Windows/.test(ua) ? "win" : /Mac/.test(plat) && !/iPhone|iPad/.test(ua) && !(navigator.maxTouchPoints > 1) ? "mac" : /Linux|X11/.test(plat + ua) && !/Android/.test(ua) ? "linux" : "";
  const osName = { mac: "macOS", win: "Windows", linux: "Linux", android: "Android" }[os];
  const arm = /aarch64|arm64|armv8/i.test(plat + " " + ua);
  /* releases/latest/download/<file> always gives the newest release's file. Android isn't here:
     on a phone the download page shows the Android card first instead of starting a 640 MB
     download by itself. */
  const LATEST = "https://github.com/s41r4j/TAGS/releases/latest/download/";
  const INSTALLER = {
    mac: "Tags-macos-arm64.dmg",
    win: "Tags-Setup-windows-x64.exe",
    linux: arm ? "Tags-linux-arm64.AppImage" : "Tags-linux-x64.AppImage",
  };
  if (osName) {
    $$(".dl-label").forEach((e) => (e.textContent = `Download for ${osName}`));
    const card = $(`.dl-card.os[data-os="${os}"]`);
    /* First in the list, so it appears first too (no reveal delay). */
    if (card) { card.classList.add("here"); card.removeAttribute("data-d"); card.parentElement.prepend(card); }
    if (os === "linux" && arm) {
      const a = $('.dl-card.os[data-os="linux"] [data-arch="arm64"]'), x = $('.dl-card.os[data-os="linux"] [data-arch="x64"]');
      if (a && x) { a.classList.add("primary"); x.classList.remove("primary"); a.parentElement.prepend(a); }
    }
    /* Every Download button on the site goes to the download page and starts the download there. */
    $$('a.btn[href="download.html"]:not([aria-current])').forEach((a) => (a.href = `download.html?get=${os}`));
  }
  /* The latest release, asked at most every ten minutes. null: GitHub didn't answer, so the
     default links (releases/latest/download/...) stay; {none: true}: there is no release yet. */
  const latestRelease = () => {
    try {
      const c = JSON.parse(sessionStorage.getItem("tags-release3") || "null");
      if (c && Date.now() - c.at < 600000) return Promise.resolve(c.rel);
    } catch {}
    return fetch("https://api.github.com/repos/s41r4j/TAGS/releases/latest")
      .then((r) => (r.status === 404 ? { none: true } : r.ok ? r.json() : null))
      .then((rel) => {
        if (!rel) return null;
        const keep = rel.none ? rel : { tag: rel.tag_name, assets: (rel.assets || []).map((a) => ({ name: a.name, size: a.size, digest: a.digest, url: a.browser_download_url })) };
        try { sessionStorage.setItem("tags-release3", JSON.stringify({ at: Date.now(), rel: keep })); } catch {}
        return keep;
      })
      .catch(() => null);
  };
  const mb = (n) => `${Math.round(n / 1048576)} MB`;

  // Only the compact Android files are buffered. The full APK stays with the browser.
  async function getPatch(tag, asset, report) {
    if (asset.size > 64 * 1048576) throw Error("Use direct download");
    const url = new URL(`updates/${encodeURIComponent(tag)}/${asset.name}`, location.href);
    const cache = await caches.open("tags-updates-v1").catch(() => null);
    const chunk = 1024 * 1024, count = Math.ceil(asset.size / chunk);
    const parts = [], keys = [];
    let next = 0, done = 0, received = 0, failed = false;
    const start = performance.now();
    report("Starting update download…");
    async function worker() {
      while (!failed && next < count) {
        const i = next++, first = i * chunk, end = Math.min(first + chunk, asset.size) - 1;
        const key = keys[i] = url.href + "?chunk=" + i + "&hash=" + asset.digest;
        const saved = await cache?.match(key);
        let bytes = await saved?.arrayBuffer();
        if (bytes?.byteLength !== end - first + 1) {
          for (let attempt = 0; attempt < 3; attempt++) {
            try {
              const r = await fetch(url, { headers: { Range: `bytes=${first}-${end}` }, signal: AbortSignal.timeout(45000) });
              if (r.status !== 206 || r.headers.get("Content-Range") !== `bytes ${first}-${end}/${asset.size}`) {
                await r.body?.cancel();
                failed = true;
                throw Error("Ranges unavailable");
              }
              bytes = await r.arrayBuffer();
              if (bytes.byteLength !== end - first + 1) throw Error("Incomplete range");
              break;
            } catch (e) {
              if (failed || attempt === 2) throw e;
              await new Promise((resolve) => setTimeout(resolve, 500 * (attempt + 1)));
            }
          }
          received += bytes.byteLength;
          await cache?.put(key, new Response(bytes)).catch(() => {});
        }
        parts[i] = bytes;
        done += bytes.byteLength;
        const rate = received * 1000 / Math.max(1, performance.now() - start);
        const eta = rate ? ` · ${Math.ceil(rate / 1024)} KB/s · about ${Math.ceil((asset.size - done) / rate)}s left` : "";
        report(`${mb(done)} of ${mb(asset.size)}${eta}`);
      }
    }
    try {
      await Promise.all(Array.from({ length: 3 }, worker));
    } finally {
      failed = true;
    }
    const blob = new Blob(parts, { type: "application/octet-stream" });
    const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
    await Promise.all(keys.map((k) => cache?.delete(k).catch(() => {})));
    if ("sha256:" + Array.from(hash, (b) => b.toString(16).padStart(2, "0")).join("") !== asset.digest)
      throw Error("Update checksum mismatch");
    const a = document.createElement("a");
    a.download = asset.name;
    a.href = URL.createObjectURL(blob);
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 60000);
  }

  /* Arriving from a Download button (download.html?get=mac): start the newest installer for
     that system and say how to install it. The address loses ?get, so a reload doesn't
     download again. */
  const started = $("#dlStarted");
  const want = new URLSearchParams(location.search).get("get");
  if (started && INSTALLER[want]) {
    const file = INSTALLER[want], card = $(`.dl-card.os[data-os="${want}"]`);
    $("[data-started-os]", started).textContent = { mac: "macOS", win: "Windows", linux: `Linux ${arm ? "arm64" : "x64"}` }[want];
    $("[data-started-file]", started).textContent = file;
    $("[data-started-how]", started).innerHTML = card ? $(".how", card).innerHTML : "";
    const again = $("[data-started-link]", started);
    again.href = LATEST + file;
    started.hidden = false;
    history.replaceState(null, "", location.pathname + location.hash);
    setTimeout(() => (location.href = LATEST + file), 500);
    latestRelease().then((rel) => {
      const f = rel && rel.assets && rel.assets.find((a) => a.name === file);
      if (f) $("[data-started-size]", started).textContent = ` (${mb(f.size)})`;
    });
  }

  if ($(".dl-os") || $("[data-version]")) {
    latestRelease().then((rel) => {
      if (!rel) return;
      if (rel.tag) $$("[data-version]").forEach((e) => (e.textContent = rel.tag.replace(/^v/, "")));
      const files = new Map((rel.assets || []).map((a) => [a.name, a]));
      if (rel.tag) $$("[data-patch]").forEach((link) => {
        const asset = files.get(link.dataset.patch);
        if (!asset) return;
        const box = $("#compactUpdates");
        box.hidden = link.hidden = false;
        link.href = asset.url;
        link.textContent += ` (${mb(asset.size)})`;
        if (asset.digest && window.isSecureContext) link.addEventListener("click", async (event) => {
          if (event.ctrlKey || event.metaKey || event.shiftKey) return;
          event.preventDefault();
          if (box.ariaBusy === "true") return;
          box.ariaBusy = "true";
          const status = $('[role="status"]', box);
          try {
            await getPatch(rel.tag, asset, (text) => (status.textContent = text));
            status.textContent = "Download ready. Choose the file in Tags Settings.";
          } catch {
            status.textContent = "Trying the release download directly…";
            location.href = asset.url;
          } finally {
            box.ariaBusy = "false";
          }
        });
      });
      $$("[data-file]").forEach((b) => {
        const f = files.get(b.dataset.file);
        if (f) b.href = f.url;
        else if (b.closest(".dl-also")) b.hidden = true;
        else { b.href = "https://github.com/s41r4j/TAGS/releases"; b.classList.remove("primary"); b.lastChild.textContent = b.dataset.arch ? `${b.dataset.arch}: coming soon` : "Coming soon"; }
      });
      $$(".dl-also").forEach((p) => { if (!$$("a:not([hidden])", p).length) p.hidden = true; });
      $$("[data-size]").forEach((e) => {
        const f = files.get(e.dataset.size);
        if (f) e.textContent = mb(f.size);
      });
    });
  }

  /* Changelog: the version list follows the release being read. */
  const side = $(".cl-side");
  if (side && "IntersectionObserver" in window) {
    const links = new Map($$("a", side).map((a) => [a.getAttribute("href").slice(1), a]));
    const seen = new Map();
    const io = new IntersectionObserver((entries) => {
      entries.forEach((e) => seen.set(e.target.id, e.isIntersecting ? e.boundingClientRect.top : null));
      const top = [...seen].filter(([, y]) => y !== null).sort((a, b) => a[1] - b[1])[0];
      if (top) links.forEach((a, id) => a.classList.toggle("on", id === top[0]));
    }, { rootMargin: "-90px 0px -55% 0px" });
    $$(".cl-rel").forEach((r) => io.observe(r));
  }

  /* ---------- The hero's live search, and the feature cards drawn from the same data ---------- */
  const grid = $("#heroGrid");
  const usesLib = grid || $("#marquee") || $("#paletteViz") || $("#facesViz") || $("#similarViz");
  if (!usesLib || !window.TagsSearch) return;
  const input = $("#heroInput"), chips = $("#heroChips"), meta = $("#heroMeta");
  let lib, tiles = new Map(), typing = null, userTook = false;

  fetch("demo/library.json").then((r) => r.json()).then((data) => {
    lib = new TagsSearch.Library(data);
    if (grid) build();
    extras(data);
    if (grid) { if (!reduce) autoplay(); else show(""); }
  }).catch(() => { if (meta) meta.textContent = ""; });

  const ORDER = ["237", "906", "453", "274", "1040", "431", "838", "133", "829", "1080", "419", "901", "64", "1074", "392", "845"];
  function build() {
    const first = ORDER.map((id) => lib.byId.get(id)).filter(Boolean);
    const rest = lib.items.filter((it) => !ORDER.includes(it.id));
    for (const it of [...first, ...rest]) {
      const d = document.createElement("div");
      d.className = "ph";
      d.innerHTML = `<img src="demo/thumbs/${it.id}.jpg" alt="" loading="lazy" decoding="async" /><div class="hl"></div>`;
      grid.appendChild(d);
      tiles.set(it.id, { it, el: d });
    }
    show("", true);
    addEventListener("resize", () => show(input.value, true));
  }

  /* The tag or line of text that made a photo match, shown on the photo like the app's chips. */
  function reason(it, q) {
    const ws = TagsSearch.words(q);
    if (!ws.length) return null;
    const tags = [...it.tags.ai, ...it.tags.detail, ...it.tags.scene, ...it.tags.color].map((t) => t[0]);
    const score = (t) => ws.filter((w) => TagsSearch.words(t).some((x) => x.startsWith(w))).length;
    const hit = tags.map((t) => [t, score(t)]).filter((x) => x[1]).sort((a, b) => b[1] - a[1])[0]?.[0];
    if (hit) return { kind: "tag", label: hit };
    const line = it.text.split("\n").find((l) => ws.some((w) => TagsSearch.words(l).some((x) => x.startsWith(w))));
    if (line) return { kind: "text", label: `“${line}”` };
    return null;
  }

  function justify(list, width, rowH, gap) {
    const pos = new Map();
    let row = [], rowW = 0, y = 0;
    const flush = (last) => {
      const scale = last ? Math.min(1, (width - gap * (row.length - 1)) / rowW) : (width - gap * (row.length - 1)) / rowW;
      const h = rowH * scale;
      let x = 0;
      for (const it of row) { const w = (it.w / it.h) * h; pos.set(it.id, { x, y, w, h }); x += w + gap; }
      y += h + gap; row = []; rowW = 0;
    };
    for (const it of list) {
      row.push(it); rowW += (it.w / it.h) * rowH;
      if (rowW + gap * (row.length - 1) >= width) flush(false);
    }
    if (row.length) flush(true);
    return { pos, height: y };
  }

  function show(q, instant) {
    const width = grid.clientWidth || 800;
    const hits = q.trim() ? lib.search(q).map((h) => h.it) : null;
    const order = hits || [...tiles.values()].map((t) => t.it);
    const rowH = width < 520 ? 96 : 138;
    const { pos } = justify(order, width, rowH, 8);
    const visible = new Set(order.map((it) => it.id));
    for (const { it, el } of tiles.values()) {
      const p = pos.get(it.id);
      if (instant) el.style.transition = "none";
      if (p) {
        el.classList.remove("out");
        el.style.transform = `translate(${p.x}px, ${p.y}px)`;
        el.style.width = `${p.w}px`; el.style.height = `${p.h}px`;
        const r = reason(it, q), hl = el.querySelector(".hl");
        const html = r ? `<span class="tag ${r.kind === "text" ? "text" : ""}">${esc(r.label)}</span>` : "";
        if (hl.innerHTML !== html) hl.innerHTML = html;
      } else {
        el.classList.add("out");
        el.querySelector(".hl").innerHTML = "";
      }
      if (instant) { el.offsetWidth; el.style.transition = ""; }
    }
    void visible;
    meta.textContent = hits ? `${hits.length} ${hits.length === 1 ? "photo" : "photos"}` : `${lib.items.length} photos`;
    const s = q.trim() ? lib.suggest(q) : null;
    const top = s ? s.tags.slice(0, 4) : lib.tagCounts.slice(0, 8);
    chips.innerHTML = top.map(([t, n]) => `<span class="tag dim">${esc(t)} <span class="n">${n}</span></span>`).join("")
      + (s && s.text.length ? `<span class="tag text">in text <span class="n">${s.text.length}</span></span>` : "");
  }

  if (input) {
    input.addEventListener("input", () => { stopAuto(); show(input.value); });
    input.addEventListener("focus", stopAuto);
  }
  if (input) addEventListener("keydown", (e) => {
    const k = e.key.toLowerCase();
    if ((e.metaKey || e.ctrlKey) && (k === "t" || k === "k") && !e.altKey && !e.shiftKey) {
      e.preventDefault(); input.focus(); input.select();
    }
  });

  function stopAuto() { userTook = true; clearTimeout(typing); }
  const SCRIPT = ["dog", "snowy mountains", "kodak", "vintage car", "coffee", "concert", "strawberries", "prazeres", "wildlife"];
  function autoplay() {
    let qi = 0;
    const typeOut = (q, i = 0) => {
      if (userTook) return;
      input.value = q.slice(0, i); show(input.value);
      if (i < q.length) typing = setTimeout(() => typeOut(q, i + 1), 85 + Math.random() * 60);
      else typing = setTimeout(() => erase(q, q.length), 2300);
    };
    const erase = (q, i) => {
      if (userTook) return;
      input.value = q.slice(0, i);
      if (i > 0) typing = setTimeout(() => erase(q, i - 1), 30);
      else { show(""); typing = setTimeout(() => typeOut(SCRIPT[(qi = (qi + 1) % SCRIPT.length)]), 900); }
    };
    const start = new IntersectionObserver((es) => {
      if (es[0].isIntersecting) { start.disconnect(); typing = setTimeout(() => typeOut(SCRIPT[0]), 900); }
    });
    start.observe(grid);
  }

  /* Try chips, the tag marquee, and the feature cards' visuals: all from the same data. */
  function extras(data) {
    const tryRow = $("#tryRow");
    if (tryRow) {
      tryRow.innerHTML = ["dog", "kodak", "snowy mountains", "flat white", "outside people", "night sky", "red"]
        .map((q) => `<button class="tag dim" data-q="${esc(q)}">${esc(q)}</button>`).join("");
      tryRow.addEventListener("click", (e) => {
        const b = e.target.closest("[data-q]"); if (!b) return;
        stopAuto(); input.value = b.dataset.q; show(input.value);
      });
    }
    const mq = $("#marquee");
    if (mq) {
      const t = lib.tagCounts.map(([x]) => x);
      const half = Math.ceil(t.length / 2);
      const row = (list, cls) => `<div class="marquee-row ${cls}">${[...list, ...list].map((x, i) => `<span class="tag ${i % 5 === 0 ? "" : i % 5 === 2 ? "scene" : "dim"}">${esc(x)}</span>`).join("")}</div>`;
      mq.innerHTML = row(t.slice(0, half), "") + row(t.slice(half), "rev");
    }
    const faces = $("#facesViz");
    if (faces) faces.innerHTML = data.people.slice(0, 7).map((p) => `<img src="demo/faces/${p.faces[0].face}" alt="" loading="lazy" />`).join("");
    const sim = $("#similarViz");
    if (sim) {
      const it = lib.byId.get("237");
      sim.innerHTML = [it.id, ...it.similar.slice(0, 5)].map((id) => `<img src="demo/thumbs/${id}.jpg" alt="" loading="lazy" />`).join("");
    }
    const pv = $("#paletteViz");
    if (pv) {
      const q = "mount";
      const s = lib.suggest(q);
      pv.innerHTML = `<div class="pv-input"><svg viewBox="0 0 24 24"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m20 20-4.8-4.8"/></svg><span>${q}<span class="caret"></span></span></div>
        <div class="pv-group"><h4>Tags</h4></div>
        <div class="pv-tags">${s.tags.map(([t, n]) => `<span class="tag dim">${esc(t)} <span class="n">${n}</span></span>`).join("")}</div>
        <div class="pv-group"><h4>Photos · ${s.total}</h4>
          ${s.photos.slice(0, 3).map((h, i) => `<div class="pv-row ${i === 0 ? "sel" : ""}"><img src="demo/thumbs/${h.it.id}.jpg" alt="" /><div><b>${esc(h.it.file)}</b><small>${esc([...h.it.tags.ai, ...h.it.tags.detail].slice(0, 3).map((t) => t[0]).join(" · "))}</small></div></div>`).join("")}
        </div>
        <div class="pv-foot"><span><kbd>↵</kbd> open</span><span><kbd>⇧↵</kbd> all results</span><span><kbd>esc</kbd> close</span></div>`;
    }
  }

})();
