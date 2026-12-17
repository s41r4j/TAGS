#!/usr/bin/env python3
"""Summarises a hidden-content evaluation run (the JSON lines from
`cargo run -p tags-stego --release --example eval -- photos/test-set/stego`) as Markdown:
detection rate per method and payload, false alarms on the clean files, payload-estimate
error, and each statistic's spread on clean files (what the thresholds are set from).

    python3 scripts/stego_report.py results.jsonl
"""
import json, statistics, sys
from collections import defaultdict

rows = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
clean = [r for r in rows if not r["hidden"]]
stego = [r for r in rows if r["hidden"]]


def flagged(r):
    return r["likelihood"] >= 0.5


def measure(r, path):
    v = r["measures"]
    for k in path.split("."):
        if not isinstance(v, dict) or k not in v or v[k] is None:
            return None
        v = v[k]
    return v


def pct(a, n):
    return f"{100 * a / n:.0f}%" if n else "–"


print("### Detection (verdict “worth a look” or stronger)\n")
by = defaultdict(list)
for r in stego:
    by[(r["group"], r["method"])].append(r)
pays = sorted({r["payload"] for r in stego if r["group"] in ("png", "jpeg") and not r["method"].startswith("message")})
print("| Kind | Method | " + " | ".join(f"{p}" for p in pays) + " |")
print("|---|---|" + "---|" * len(pays))
for (g, m), rs in sorted(by.items()):
    if g not in ("png", "jpeg") or m.startswith("message"):
        continue
    cells = []
    for p in pays:
        sub = [r for r in rs if r["payload"] == p]
        cells.append(f"{pct(sum(map(flagged, sub)), len(sub))} of {len(sub)}" if sub else "–")
    print(f"| {g.upper()} | {m} | " + " | ".join(cells) + " |")
print()
other = [(g, m, rs) for (g, m), rs in sorted(by.items()) if g not in ("png", "jpeg") or m.startswith("message")]
if other:
    print("| Kind | Hidden by | Found |\n|---|---|---|")
    for g, m, rs in other:
        print(f"| {g} | {m} | {sum(map(flagged, rs))} of {len(rs)} |")
    print()

print("### False alarms on clean files\n")
cg = defaultdict(list)
for r in clean:
    note = r["file"].split("/")[0]
    kind = "screenshots and graphics" if "shot" in r["file"] else ("re-saved JPEGs" if "resaved" in r["file"] else ("rewritten JPEGs" if "rewritten" in r["file"] else note))
    cg[kind].append(r)
print("| Clean files | Count | Flagged | Any notice |\n|---|---|---|---|")
for k, rs in sorted(cg.items()):
    notice = sum(1 for r in rs if r["likelihood"] >= 0.2)
    print(f"| {k} | {len(rs)} | {sum(map(flagged, rs))} ({pct(sum(map(flagged, rs)), len(rs))}) | {notice} |")
fp = [r for r in clean if flagged(r)]
if fp:
    print("\nFlagged clean files:\n")
    for r in fp:
        print(f"- `{r['file']}`: " + "; ".join(f"{f['title']}" for f in r["found"][:3]))
print()

print("### Payload estimates (LSB replacement at random places)\n")
print("| Payload | RS | SPA | WS |\n|---|---|---|---|")
for p in pays:
    sub = [r for r in stego if r["method"] == "lsb_rand" and r["payload"] == p]
    if not sub:
        continue
    cells = []
    for k in ("rs", "spa", "ws"):
        v = [measure(r, f"pixels.{k}") for r in sub]
        v = [x for x in v if x is not None]
        cells.append(f"{statistics.mean(v):.3f} ± {statistics.pstdev(v):.3f}" if v else "–")
    print(f"| {p} | " + " | ".join(cells) + " |")
print()

print("### Statistics on clean files (max and 99th percentile)\n")
print("| Statistic | Files | Median | 99th pct | Max |\n|---|---|---|---|---|")
for name, path, kind in [
    ("min(RS, SPA, WS)", None, "png"),
    ("WS", "pixels.ws", "png"),
    ("chi-square (sequential)", "pixels.chi", "png"),
    ("WS on the chi-square prefix", "pixels.chi_ws", "png"),
    ("HCF ratio", "pixels.hcf", "png"),
    ("JSteg rate", "jpeg.jsteg_rate", "jpeg"),
    ("JSteg chi-square", "jpeg.jsteg_chi", "jpeg"),
    ("F5 β", "jpeg.f5_beta", "jpeg"),
    ("calibration distance", "jpeg.calib_dist", "jpeg"),
]:
    vals = []
    for r in clean:
        if not r["file"].startswith(kind):
            continue
        if path is None:
            v = [measure(r, f"pixels.{k}") for k in ("rs", "spa", "ws")]
            v = min(v) if None not in v else None
        else:
            v = measure(r, path)
        if v is not None:
            vals.append(v)
    if vals:
        vals.sort()
        p99 = vals[min(len(vals) - 1, int(0.99 * len(vals)))]
        print(f"| {name} | {len(vals)} | {statistics.median(vals):.4f} | {p99:.4f} | {vals[-1]:.4f} |")
print()
total = len(rows)
ms = [r["ms"] for r in rows]
print(f"{total} files, {len(stego)} with hidden data; median {statistics.median(ms):.0f} ms per file, slowest {max(ms)} ms.")
