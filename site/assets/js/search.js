/* Tags search, ported from the app (src/db.rs fts_query, src/scene.rs synonyms) so the website
   answers the way Tags does: every word must match, each as a prefix ("wed" finds wedding); a
   word also matches its singular ("beaches" finds beach) and the tags it means ("outside" finds
   outdoors). The data is what Tags itself found in these photos: tags, scene, colours and the
   words it read in them. */
(function () {
  const SYN = {
    outside: ["outdoors"], outdoor: ["outdoors"], exterior: ["outdoors"], outdoors: ["outdoors"],
    inside: ["indoors"], indoor: ["indoors"], interior: ["indoors"], indoors: ["indoors"],
    scenery: ["place"], scenic: ["place"], location: ["place"], locations: ["place"],
    thing: ["object"], things: ["object"], product: ["object"], products: ["object"], item: ["object"], items: ["object"],
    person: ["people", "person"], persons: ["people", "person"], human: ["people", "person"], humans: ["people", "person"],
    portrait: ["people", "portrait"], portraits: ["people", "portrait"],
    pets: ["pet"], night: ["night"], nighttime: ["night"],
  };
  const words = (s) => (s || "").toLowerCase().normalize("NFKD").replace(/[̀-ͯ]/g, "").match(/[\p{L}\p{N}]+/gu) || [];

  function alternatives(w) {
    const a = [w];
    if (w.length > 4 && w.endsWith("es") && !w.endsWith("ses")) a.push(w.slice(0, -2));
    if (w.length > 3 && w.endsWith("s") && !w.endsWith("ss")) a.push(w.slice(0, -1));
    for (const s of SYN[w] || []) a.push(s);
    return [...new Set(a)];
  }

  class Library {
    constructor(data, names = {}) {
      this.items = data.items;
      this.people = data.people;
      this.byId = new Map(this.items.map((it) => [it.id, it]));
      this.names = names; // person id → name, given in the demo
      this.index();
    }
    allTags(it) {
      const t = it.tags;
      return [...t.ai, ...t.detail, ...t.scene].map((x) => x[0]);
    }
    index() {
      for (const it of this.items) {
        const names = it.faces.map((f) => this.names[f.person]).filter(Boolean);
        it._tokens = {
          tag: new Set(words([this.allTags(it).join(" "), it.colors.join(" ")].join(" "))),
          text: new Set(words(it.text)),
          name: new Set(words(names.join(" "))),
          file: new Set(words(it.file + " " + it.author)),
        };
      }
      const count = new Map();
      for (const it of this.items) for (const t of this.allTags(it)) count.set(t, (count.get(t) || 0) + 1);
      this.tagCounts = [...count].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
    }
    setName(person, name) {
      if (name) this.names[person] = name; else delete this.names[person];
      this.index();
    }
    /* Returns the matching items, best first, each with the fields that matched. */
    search(q) {
      const ws = words(q).slice(0, 20);
      if (!ws.length) return [];
      const out = [];
      for (const it of this.items) {
        let score = 0;
        const why = new Set();
        let ok = true;
        for (const w of ws) {
          let best = 0;
          for (const alt of alternatives(w)) {
            for (const [field, set] of Object.entries(it._tokens)) {
              for (const tok of set) {
                if (!tok.startsWith(alt)) continue;
                const exact = tok === alt ? 1 : 0.6;
                const weight = { name: 3, tag: 2, text: 1.6, file: 0.5 }[field];
                if (exact * weight > best) best = exact * weight;
                why.add(field);
              }
            }
          }
          if (!best) { ok = false; break; }
          score += best;
        }
        if (ok) out.push({ it, score, why });
      }
      return out.sort((a, b) => b.score - a.score || (a.it.id < b.it.id ? -1 : 1));
    }
    /* Instant-search suggestions: people, tags and photos, like the app's palette. */
    suggest(q) {
      const ws = words(q);
      const last = ws[ws.length - 1] || "";
      const tags = this.tagCounts
        .filter(([t]) => ws.length && words(t).some((x) => alternatives(last).some((a) => x.startsWith(a))))
        .slice(0, 6);
      const people = this.people
        .filter((p) => this.names[p.id] && ws.every((w) => words(this.names[p.id]).some((x) => x.startsWith(w))))
        .slice(0, 4);
      const hits = this.search(q);
      const text = hits.filter((h) => h.why.has("text") && !h.why.has("tag")).slice(0, 4);
      return { tags, people, photos: hits.slice(0, 8), text, total: hits.length };
    }
  }

  window.TagsSearch = { Library, words };
})();
