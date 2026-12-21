#!/usr/bin/env python3
"""Make site/changelog.html from CHANGELOG.md.

Only released versions are shown: a heading that says "unreleased" is left out, so work in
progress on main never reaches the website. The page borrows its header and footer from
site/download.html, so the navigation stays the same everywhere. The Website workflow runs
this before it publishes; run it by hand to preview:

    python3 scripts/build_changelog.py
"""
import html
import re
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "CHANGELOG.md"
SITE = ROOT / "site"
OUT = SITE / "changelog.html"


def inline(s: str) -> str:
    """Markdown inline syntax (code, bold, italics, links) to HTML, escaping everything else."""
    codes: list[str] = []

    def keep(m: re.Match) -> str:
        codes.append(f"<code>{html.escape(m.group(1))}</code>")
        return f"\x00{len(codes) - 1}\x00"

    s = re.sub(r"`([^`]+)`", keep, s)
    s = html.escape(s, quote=False)
    s = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: f'<a href="{html.escape(m.group(2))}">{m.group(1)}</a>', s)
    s = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", s)
    s = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<i>\1</i>", s)
    return re.sub(r"\x00(\d+)\x00", lambda m: codes[int(m.group(1))], s)


def blocks(lines: list[str]) -> str:
    """The body of one release: headings, paragraphs, nested lists and tables."""
    out: list[str] = []
    i = 0
    while i < len(lines):
        line = lines[i]
        if not line.strip():
            i += 1
        elif line.startswith("### "):
            out.append(f"<h3>{inline(line[4:].strip())}</h3>")
            i += 1
        elif line.startswith("|"):
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                cells = [c.strip() for c in lines[i].strip().strip("|").split("|")]
                if not all(re.fullmatch(r":?-+:?", c) for c in cells):
                    rows.append(cells)
                i += 1
            head, *body = rows
            t = "<thead><tr>" + "".join(f"<th>{inline(c)}</th>" for c in head) + "</tr></thead><tbody>"
            t += "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in r) + "</tr>" for r in body)
            out.append(f'<div class="cl-table"><table>{t}</tbody></table></div>')
        elif re.match(r"\s*- ", line):
            # Items, each with its continuation lines; deeper indentation nests.
            items: list[tuple[int, str]] = []
            while i < len(lines) and lines[i].strip() and not lines[i].startswith(("### ", "|")):
                m = re.match(r"(\s*)- (.*)", lines[i])
                if m:
                    items.append((len(m.group(1)), m.group(2).strip()))
                elif items:
                    d, t = items[-1]
                    items[-1] = (d, f"{t} {lines[i].strip()}")
                i += 1
            out.append(nest(items))
        else:
            para = []
            while i < len(lines) and lines[i].strip() and not re.match(r"(\s*- |### |\|)", lines[i]):
                para.append(lines[i].strip())
                i += 1
            out.append(f"<p>{inline(' '.join(para))}</p>")
    return "\n".join(out)


def nest(items: list[tuple[int, str]]) -> str:
    out, depth = ["<ul>"], [items[0][0]]
    for n, (d, text) in enumerate(items):
        if n:
            if d > depth[-1]:
                out[-1] = out[-1].removesuffix("</li>")
                out.append("<ul>")
                depth.append(d)
            else:
                while len(depth) > 1 and d < depth[-1]:
                    out.append("</ul></li>")
                    depth.pop()
        out.append(f"<li>{inline(text)}</li>")
    while len(depth) > 1:
        out.append("</ul></li>")
        depth.pop()
    out.append("</ul>")
    return "".join(out)


def releases(md: str) -> list[dict]:
    out = []
    parts = re.split(r"^## ", md, flags=re.M)[1:]
    for part in parts:
        head, _, body = part.partition("\n")
        if "unreleased" in head.lower():
            continue
        m = re.match(r"(\S+)\s*\((?:released\s+)?(\d{4}-\d{2}-\d{2})\)", head.strip())
        if not m:
            continue
        version, day = m.groups()
        out.append({"version": version, "date": date.fromisoformat(day), "html": blocks(body.splitlines())})
    return out


def nice(d: date) -> str:
    return f"{d.strftime('%B')} {d.day}, {d.year}"


def page(rels: list[dict]) -> str:
    shell = (SITE / "download.html").read_text()
    top, rest = shell.split('<main id="main">', 1)
    bottom = rest.split("</main>", 1)[1]
    desc = "What changed in each version of Tags, the private photo library for macOS, Windows, Linux and Android."
    top = re.sub(r"<title>.*?</title>", "<title>Changelog · Tags</title>", top)
    top = re.sub(r'(<meta name="description" content=")[^"]*', rf"\g<1>{desc}", top)
    top = re.sub(r'(<meta property="og:title" content=")[^"]*', r"\g<1>Changelog · Tags", top)
    top = re.sub(r'(<meta property="og:description" content=")[^"]*', rf"\g<1>{desc}", top)
    top = top.replace("TAGS/download.html", "TAGS/changelog.html")
    top = top.replace(' aria-current="page"', "")
    top = top.replace('<a href="changelog.html">', '<a href="changelog.html" aria-current="page">')
    latest = rels[0]["version"]
    side = "".join(
        f'<a href="#v{r["version"]}"{" class=on" if not n else ""}><b>{r["version"]}</b><span>{nice(r["date"])}</span></a>'
        for n, r in enumerate(rels)
    )
    arts = "\n".join(
        f'''<article class="cl-rel reveal" id="v{r["version"]}">
  <header class="cl-head"><h2><a href="#v{r["version"]}">Tags {r["version"]}</a></h2>{'<span class="cl-latest">Latest</span>' if not n else ""}<time datetime="{r["date"].isoformat()}">{nice(r["date"])}</time></header>
  <div class="cl-body">
{r["html"]}
  </div>
</article>'''
        for n, r in enumerate(rels)
    )
    main = f'''<main id="main">
    <section class="section page-top cl">
      <div class="wrap">
        <div class="section-head reveal">
          <h1 class="h2">Changelog</h1>
          <p class="lede">Everything that changed in each version of Tags. From 0.0.3 on, Tags installed from the Mac disk image, the Windows installer or the .tar.gz installs new versions by itself. The AppImage and the .deb tell you when one is out; on Android, you download it and install it over the old one.</p>
          <div class="cl-cta"><a class="btn primary small" href="download.html">Download Tags {latest}</a><a class="btn small" href="https://github.com/s41r4j/TAGS/releases" rel="noopener">Releases on GitHub</a></div>
        </div>
        <div class="cl-grid">
          <nav class="cl-side" aria-label="Versions">{side}</nav>
          <div class="cl-list">
{arts}
          </div>
        </div>
      </div>
    </section>
  </main>'''
    note = "<!-- Made by scripts/build_changelog.py from CHANGELOG.md; edit that, not this. -->\n"
    return top.replace("<!doctype html>\n", "<!doctype html>\n" + note, 1) + main + bottom


def main() -> int:
    rels = releases(SRC.read_text())
    if not rels:
        print("No released versions in CHANGELOG.md", file=sys.stderr)
        return 1
    OUT.write_text(page(rels))
    print(f"{OUT.relative_to(ROOT)}: {len(rels)} releases, latest {rels[0]['version']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
