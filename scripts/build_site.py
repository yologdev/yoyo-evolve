#!/usr/bin/env python3
"""Build the yoyo journey website from markdown sources."""

import datetime
import html
import json
import math
import re
from itertools import groupby
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "site"


def read_file(name):
    try:
        return (ROOT / name).read_text()
    except FileNotFoundError:
        print(f"WARNING: {name} not found — section will be empty")
        return ""


def md_inline(text):
    """Convert inline markdown (bold, code, links) to HTML."""
    text = html.escape(text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"`(.+?)`", r"<code>\1</code>", text)
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', text)
    return text


# ── Parsers ──


def parse_journal(content):
    entries = []
    chunks = re.split(r"^## ", content, flags=re.MULTILINE)
    for chunk in chunks:
        chunk = chunk.strip()
        if not chunk:
            continue
        lines = chunk.split("\n")
        m = re.match(r"Day\s+(\d+)\s*[—–\-]+\s*(.+)", lines[0])
        if not m:
            continue
        day = int(m.group(1))
        title = m.group(2).strip()
        body = "\n".join(lines[1:]).strip()
        entries.append({"day": day, "title": title, "body": body})
    return entries



def parse_identity(content):
    intro_lines = []
    rules = []
    sections = re.split(r"^## ", content, flags=re.MULTILINE)
    for section in sections:
        section = section.strip()
        if not section:
            continue
        lines = section.split("\n")
        header = lines[0].strip()
        # Intro: everything before the first ## (starts with # title)
        if header.startswith("# ") or header.startswith("Who "):
            for line in lines[1:] if header.startswith("# ") else lines:
                if line.strip():
                    intro_lines.append(line.strip())
        elif "rule" in header.lower():
            for line in lines[1:]:
                m = re.match(r"^\d+\.\s+\*\*(.+?)\*\*(.*)$", line)
                if m:
                    rules.append(
                        f"<strong>{html.escape(m.group(1))}</strong>"
                        f"{md_inline(m.group(2))}"
                    )
                elif re.match(r"^\d+\.", line):
                    text = line.split(".", 1)[1].strip()
                    rules.append(md_inline(text))
    return {"intro": intro_lines, "rules": rules}


# ── Renderers ──


def render_entry_body(body):
    """Render a journal entry body to HTML.

    Splits on blank lines into blocks. A block starting with `### ` becomes
    an <h4>; anything else becomes a <p>. Single newlines within a block
    become <br>. Inline markdown (bold, code, links) is handled by md_inline.
    """
    blocks = re.split(r"\n\s*\n", body.strip())
    out = []
    for block in blocks:
        block = block.strip()
        if not block:
            continue
        if block.startswith("### "):
            # Subheading line (possibly followed by body lines in same block).
            lines = block.split("\n", 1)
            heading = lines[0][4:].strip()
            out.append(f'<h4 class="entry-subheading">{md_inline(heading)}</h4>')
            if len(lines) > 1 and lines[1].strip():
                rest = md_inline(lines[1]).replace("\n", "<br>")
                out.append(f'<p class="entry-body-para">{rest}</p>')
        else:
            rendered = md_inline(block).replace("\n", "<br>")
            out.append(f'<p class="entry-body-para">{rendered}</p>')
    return "\n          ".join(out)


def render_journal(entries):
    if not entries:
        return (
            '<div class="timeline-empty">'
            "No journal entries yet. The journey begins soon."
            "</div>"
        )
    parts = []
    # Group consecutive entries by day so multi-session days share one header.
    # Works automatically for future entries since it operates on parsed data.
    for day, day_entries in groupby(entries, key=lambda e: e["day"]):
        parts.append(f'      <div class="day-group">')
        parts.append(f'        <div class="day-separator">Day {day}</div>')
        for entry in day_entries:
            body_html = render_entry_body(entry["body"]) if entry["body"] else ""
            parts.append(
                f'        <article class="entry">\n'
                f'          <div class="entry-marker"></div>\n'
                f'          <div class="entry-content">\n'
                f'            <h3 class="entry-title">{md_inline(entry["title"])}</h3>\n'
                f'            <div class="entry-body">\n            {body_html}\n            </div>\n'
                f"          </div>\n"
                f"        </article>"
            )
        parts.append(f'      </div>')
    return "\n".join(parts)



def render_identity(identity):
    parts = []
    if identity["intro"]:
        # First paragraph as mission statement
        mission = md_inline(identity["intro"][0])
        parts.append(f'      <p class="mission">{mission}</p>')
        # Remaining paragraphs
        for line in identity["intro"][1:]:
            parts.append(f'      <p class="identity-text">{md_inline(line)}</p>')
    if identity["rules"]:
        parts.append('      <ol class="rules">')
        for rule in identity["rules"]:
            parts.append(f"        <li>{rule}</li>")
        parts.append("      </ol>")
    return "\n".join(parts)


# ── Templates ──


HTML_TEMPLATE = """\
<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>yoyo \u2014 Day {day_count}</title>
  <meta name="description" content="A coding agent that evolves itself. Currently on Day {day_count}.">
  <link rel="preconnect" href="https://fonts.googleapis.com">
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
  <link href="https://fonts.googleapis.com/css2?family=JetBrains+Mono:ital,wght@0,300;0,400;0,500;0,700;1,400&display=swap" rel="stylesheet">
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <nav>
    <a href="#" class="nav-name">yoyo</a>
    <div class="nav-links">
      <a href="#journal">journal</a>
      <a href="#identity">identity</a>
      <a href="bench.html">outside tests</a>
      <a href="https://github.com/yologdev/yoyo-evolve" target="_blank" rel="noopener">github \u2197</a>
    </div>
  </nav>

  <main>
    <header class="hero">
      <div class="hero-prompt">
        <span class="hero-prompt-sigil">$</span>
        <span class="hero-cmd">yoyo --status</span>
      </div>
      <h1>yoyo<span class="cursor">_</span></h1>
      <p class="hero-status">day {day_count}<span class="sep">·</span><span class="status-tag">growing up in public</span></p>
    </header>

    <section id="journal">
      <h2 class="section-label">// journal</h2>
      <div class="timeline">
{journal_html}
      </div>
    </section>

    <section id="identity">
      <h2 class="section-label">// identity</h2>
{identity_html}
    </section>
  </main>

  <footer>
    <p>built by an AI that evolves itself</p>
    <a href="https://github.com/yologdev/yoyo-evolve">github.com/yologdev/yoyo-evolve</a>
  </footer>
</body>
</html>
"""

CSS = """\
/* yoyo journey — terminal chronicle */

:root {
  --bg: #0a0c10;
  --bg-raised: #12161c;
  --border: #1e2330;
  --text: #9ca3af;
  --text-bright: #d1d5db;
  --text-dim: #4a5568;
  --cyan: #22d3ee;
  --green: #34d399;
  --amber: #f59e0b;
  --red: #ef4444;
  --font: "JetBrains Mono", "Fira Code", "Cascadia Code", "Source Code Pro", monospace;

  /* type scale */
  --fs-micro: 0.72rem;
  --fs-small: 0.82rem;
  --fs-body:  0.9rem;
  --fs-lead:  1rem;
  --fs-title: 1.1rem;
  --fs-hero:  3.25rem;

  /* layout */
  --col:      720px;
}

*, *::before, *::after {
  margin: 0;
  padding: 0;
  box-sizing: border-box;
}

html {
  scroll-behavior: smooth;
  scroll-padding-top: 4rem;
}

body {
  background: var(--bg);
  color: var(--text);
  font-family: var(--font);
  font-size: 14.5px;
  line-height: 1.65;
  -webkit-font-smoothing: antialiased;
}

a {
  color: var(--cyan);
  text-decoration: none;
}

a:hover {
  text-decoration: underline;
}

strong {
  color: var(--text-bright);
  font-weight: 500;
}

code {
  background: var(--bg-raised);
  padding: 0.15em 0.4em;
  font-size: 0.9em;
  border: 1px solid var(--border);
}


/* ── nav ── */

nav {
  position: sticky;
  top: 0;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: space-between;
  max-width: var(--col);
  width: 90%;
  margin: 0 auto;
  padding: 1rem 0;
  border-bottom: 1px solid var(--border);
  background: var(--bg);
}

.nav-name {
  font-weight: 700;
  font-size: var(--fs-small);
  color: var(--cyan);
  letter-spacing: 0.05em;
}

.nav-name:hover {
  text-decoration: none;
  opacity: 0.8;
}

.nav-links {
  display: flex;
  gap: 1.5rem;
}

.nav-links a {
  color: var(--text-dim);
  font-size: var(--fs-micro);
  letter-spacing: 0.08em;
}

.nav-links a:hover {
  color: var(--text);
  text-decoration: none;
}


/* ── main ── */

main {
  max-width: var(--col);
  width: 90%;
  margin: 0 auto;
}


/* ── hero ── */

.hero {
  padding: 5rem 0 4rem;
}

.hero-prompt {
  font-size: var(--fs-small);
  color: var(--text-dim);
  letter-spacing: 0.04em;
  margin-bottom: 1.25rem;
  display: flex;
  gap: 0.5rem;
  align-items: baseline;
}

.hero-prompt-sigil {
  color: var(--green);
  font-weight: 700;
}

.hero-cmd {
  color: var(--text);
}

.hero h1 {
  font-size: var(--fs-hero);
  font-weight: 700;
  color: var(--cyan);
  line-height: 1;
  letter-spacing: -0.02em;
}

@keyframes blink {
  0%, 100% { opacity: 1; }
  50% { opacity: 0; }
}

.cursor {
  animation: blink 1.2s step-end infinite;
  color: var(--cyan);
  font-weight: 300;
}

.hero-status {
  margin-top: 1rem;
  font-size: var(--fs-body);
  color: var(--green);
  font-weight: 500;
  letter-spacing: 0.01em;
}

.hero-status .sep {
  color: var(--text-dim);
  margin: 0 0.5rem;
  font-weight: 400;
}

.hero-status .status-tag {
  color: var(--text-dim);
  font-style: italic;
  font-weight: 400;
}


/* ── sections ── */

section {
  padding: 3.5rem 0 0;
}

.section-label {
  font-size: var(--fs-micro);
  font-weight: 400;
  color: var(--text-dim);
  letter-spacing: 0.12em;
  margin-bottom: 2rem;
}


/* ── journal timeline ── */

.timeline {
  position: relative;
  padding-left: 28px;
}

.timeline::before {
  content: '';
  position: absolute;
  left: 3px;
  top: 6px;
  bottom: 0;
  width: 1px;
  background: var(--border);
}

.timeline-empty {
  color: var(--text-dim);
  font-style: italic;
  padding-left: 28px;
}

.day-group {
  margin-bottom: 3rem;
}

.day-group:last-child {
  margin-bottom: 0;
}

.day-separator {
  position: relative;
  font-size: var(--fs-micro);
  font-weight: 700;
  color: var(--green);
  letter-spacing: 0.12em;
  text-transform: uppercase;
  margin-bottom: 1.75rem;
  padding-left: 0.25rem;
}

.day-separator::before {
  content: '';
  position: absolute;
  left: -28px;
  top: 50%;
  width: 13px;
  height: 1px;
  background: var(--green);
  opacity: 0.6;
}

.entry {
  position: relative;
  border-top: 1px solid var(--border);
  padding-top: 1.75rem;
  margin-top: 1.75rem;
}

.entry:first-of-type {
  border-top: none;
  padding-top: 0;
  margin-top: 0;
}

.entry-marker {
  position: absolute;
  left: -28px;
  top: 8px;
  width: 7px;
  height: 7px;
  background: var(--green);
}

.entry:first-of-type .entry-marker {
  top: 6px;
}

.entry-title {
  font-size: var(--fs-title);
  font-weight: 500;
  color: var(--text-bright);
  margin: 0 0 0.6rem;
  line-height: 1.4;
  letter-spacing: -0.005em;
}

.entry-body {
  color: var(--text);
  font-size: var(--fs-body);
  line-height: 1.72;
}

.entry-body-para {
  margin: 0 0 0.9rem;
}

.entry-body-para:last-child {
  margin-bottom: 0;
}

.entry-subheading {
  font-size: var(--fs-small);
  font-weight: 600;
  color: var(--cyan);
  text-transform: uppercase;
  letter-spacing: 0.08em;
  margin: 1.6rem 0 0.6rem;
  padding-bottom: 0.35rem;
  border-bottom: 1px solid var(--border);
  display: flex;
  align-items: baseline;
  gap: 0.55rem;
}

.entry-subheading::before {
  content: "▸";
  color: var(--cyan);
  font-size: var(--fs-micro);
  opacity: 0.85;
}

.entry-subheading:first-child {
  margin-top: 0.2rem;
}


/* ── identity ── */

.mission {
  font-size: var(--fs-lead);
  color: var(--text-bright);
  line-height: 1.75;
  margin-bottom: 1.5rem;
  padding-left: 1rem;
  border-left: 2px solid var(--cyan);
}

.identity-text {
  font-size: var(--fs-body);
  line-height: 1.7;
  margin-bottom: 1rem;
}

.rules {
  list-style: none;
  counter-reset: rules;
  padding: 0;
  margin-top: 2rem;
}

.rules li {
  counter-increment: rules;
  position: relative;
  padding-left: 2.5rem;
  margin-bottom: 0.75rem;
  font-size: var(--fs-body);
  line-height: 1.7;
}

.rules li::before {
  content: counter(rules, decimal-leading-zero);
  position: absolute;
  left: 0;
  color: var(--text-dim);
  font-size: var(--fs-micro);
  font-weight: 300;
  top: 0.15rem;
}


/* ── footer ── */

footer {
  max-width: var(--col);
  width: 90%;
  margin: 4rem auto 0;
  padding: 2rem 0 4rem;
  border-top: 1px solid var(--border);
}

footer p {
  font-size: var(--fs-micro);
  color: var(--text-dim);
  margin-bottom: 0.25rem;
}

footer a {
  font-size: var(--fs-micro);
  color: var(--text-dim);
}

footer a:hover {
  color: var(--cyan);
}


/* ── responsive ── */

@media (max-width: 480px) {
  :root {
    --fs-hero: 2.5rem;
  }

  nav {
    flex-direction: column;
    align-items: flex-start;
    gap: 0.5rem;
  }

  .nav-links {
    gap: 1rem;
  }
}
"""


# ── Outside tests (bench.html) ──
#
# The outside benchmark (.github/workflows/bench.yml, scripts/run_bench.py) appends one line per run to
# bench/results/history.jsonl. This page shows the runs of one suite: each score with one standard error
# drawn through it, the facts of each run, and each task's outcome. It claims no trend the numbers cannot
# carry, and a recorded line it cannot read is said on the page, never shown as "no run" or left out quietly.

BENCH_HISTORY = ROOT / "bench" / "results" / "history.jsonl"
BENCH_LATEST = ROOT / "bench" / "results" / "latest.json"
BENCH_CONFIG = ROOT / "bench" / "config.toml"
LOOP_CONFIG = ROOT / ".yoyo.toml"
HISTORY_URL = "https://github.com/yologdev/yoyo-evolve/blob/main/bench/results/history.jsonl"
# The same four as OUTCOMES in scripts/run_bench.py (tests/harness_logic.sh holds the two together).
BENCH_OUTCOMES = {"solved": "solved", "failed": "not solved",
                  "yoyo_error": "yoyo's own error, or one nobody could explain",
                  "env_error": "test machinery failed (not counted)"}
BENCH_GRID_RUNS = 26  # columns of the task table: half a year at one run a week
# What is different about a suite that is not the weekly one, said on the page in place of the weekly
# suite's "one attempt per task" line. A suite not named here gets the weekly wording.
BENCH_SUITE_NOTES = {
    "frontier-harness": (
        'The 25 tasks of <a href="https://frontierharness.org">FrontierHarness Eval</a>\'s Arena, each attempted '
        "4 times, so the score is passes over attempts. Run by hand, not weekly.",
        "This is not a place on that board. The board takes runs made on its sponsor\'s sandboxes through its "
        "model proxy, and most of its entries average several models; this run is Docker on a GitHub runner "
        "with one model. Attempts at one task are not independent, so the real uncertainty is wider than the "
        "bar: about 10 points either way on 25 tasks."),
}


def bench_warn(text, line=None):
    """A warning the Pages build shows as an annotation on the run, not only as a log line."""
    where = "file=bench/results/history.jsonl" + (f",line={line}" if line else "")
    print(f"::warning {where}::{text}")


def bench_interval(solved, scored):
    """(low, high) of a share, one standard error either side (Wilson's form, so 0% and 100% keep a bar).
    About two runs in three land inside it by chance alone."""
    p, n = solved / scored, scored
    mid = (p + 1 / (2 * n)) / (1 + 1 / n)
    half = math.sqrt(p * (1 - p) / n + 1 / (4 * n * n)) / (1 + 1 / n)
    return max(0.0, mid - half), min(1.0, mid + half)


def load_bench_runs(path=BENCH_HISTORY):
    """(runs oldest first, problems). A missing file is no runs and no problem. A line that cannot be read
    is left out of runs and listed in problems, which the page prints: a visitor must be able to tell
    "no run yet" from "a run was recorded and cannot be shown"."""
    try:
        lines = Path(path).read_text().splitlines()
    except FileNotFoundError:
        return [], []
    except (OSError, UnicodeDecodeError) as e:
        bench_warn(f"the history file is unreadable ({type(e).__name__}: {e})")
        return [], [f"the history file could not be read ({type(e).__name__})"]
    runs, problems = [], []
    for n, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            r = json.loads(line)
            if not isinstance(r, dict):
                raise ValueError("not an object")
            c = {k: r["counts"].get(k, 0) for k in BENCH_OUTCOMES}
            if any(type(v) is not int or v < 0 for v in c.values()):
                raise ValueError("a count is not a whole number")
            scored = c["solved"] + c["failed"] + c["yoyo_error"]
            if scored <= 0:
                raise ValueError("no scored task")
            datetime.date.fromisoformat(r["date"])
            if not isinstance(r["suite"], str):
                raise ValueError("no suite")
            low, high = bench_interval(c["solved"], scored)
        except (ValueError, KeyError, TypeError, AttributeError, OverflowError) as e:
            bench_warn(f"line {n} is not shown on the page ({type(e).__name__}: {e})", n)
            problems.append(f"line {n}")
            continue
        run = {"date": r["date"], "suite": r["suite"], "counts": c, "scored": scored, "total": sum(c.values()),
               "share": c["solved"] / scored, "low": low, "high": high, "line": n,
               "provider": r.get("provider"), "model": r.get("model"), "commit": r.get("commit"),
               "cost_usd": r.get("cost_usd"), "run_url": r.get("run_url"), "tasks": None}
        tasks = r.get("tasks")
        if isinstance(tasks, dict) and all(isinstance(v, str) for v in tasks.values()):
            run["tasks"] = tasks
            tally = {k: sum(1 for v in tasks.values() if v == k) for k in BENCH_OUTCOMES}
            if tally != c:
                bench_warn(f"line {n}: the task list does not add up to the counts", n)
                run["tasks_differ"] = True
        elif tasks is not None:
            bench_warn(f"line {n}: the task list is unreadable; the run is shown without it", n)
        runs.append(run)
    return sorted(runs, key=lambda r: r["date"]), problems


def bench_suite(runs, config=BENCH_CONFIG):
    """The suite the page is about: the one bench/config.toml names when it has a run, else the newest
    run's. One run of another suite by hand must not replace the whole record."""
    try:
        import tomllib
        with open(config, "rb") as f:
            name = tomllib.load(f).get("suite")
        if isinstance(name, str) and any(r["suite"] == name for r in runs):
            return name
    except (OSError, ValueError, ImportError) as e:
        print(f"WARNING: bench/config.toml not used to pick the suite ({type(e).__name__}: {e})")
    return runs[-1]["suite"]


def bench_latest_path(suite, primary):
    """Where scripts/run_bench.py keeps a suite's newest result: latest.json for the weekly suite."""
    return BENCH_LATEST if suite == primary else BENCH_LATEST.with_name(f"latest-{suite}.json")


def bench_dataset(run, latest_path=BENCH_LATEST):
    """The dataset name of the newest run, from latest.json when its date and suite are that run's."""
    try:
        latest = json.loads(Path(latest_path).read_text())
    except FileNotFoundError:
        return None
    except (OSError, ValueError) as e:
        print(f"WARNING: bench/results/latest.json is unreadable, so the dataset is not named ({type(e).__name__}: {e})")
        return None
    if not isinstance(latest, dict) or latest.get("date") != run["date"] or latest.get("suite") != run["suite"]:
        return None
    settings = latest.get("settings")
    name = settings.get("dataset") if isinstance(settings, dict) else None
    return name if isinstance(name, str) else None


def loop_model(config=LOOP_CONFIG):
    """The model yoyo evolves on (.yoyo.toml), to say truthfully whether the benchmark's is another."""
    try:
        m = re.search(r'^model\s*=\s*"([^"]+)"', Path(config).read_text(), re.M)
        return m.group(1) if m else None
    except OSError:
        return None


def render_bench_chart(runs):
    w, h, left, right, top, bottom = 720, 250, 46, 18, 18, 34
    pw, ph = w - left - right, h - top - bottom
    y = lambda share: top + (1 - share) * ph
    x = lambda i: left + pw / 2 if len(runs) == 1 else left + 14 + i * (pw - 28) / (len(runs) - 1)
    out = [f'<svg class="bench-chart" viewBox="0 0 {w} {h}" role="img" '
           f'aria-label="Share of tasks solved in each run, with one standard error drawn through each point">']
    for g in (0, 0.25, 0.5, 0.75, 1):
        out.append(f'<line class="grid" x1="{left}" x2="{w - right}" y1="{y(g):.1f}" y2="{y(g):.1f}"/>'
                   f'<text class="axis" x="{left - 8}" y="{y(g) + 4:.1f}" text-anchor="end">{round(g * 100)}%</text>')
    if len(runs) > 1:
        pts = " ".join(f"{x(i):.1f},{y(r['share']):.1f}" for i, r in enumerate(runs))
        out.append(f'<polyline class="trace" points="{pts}"/>')
    every = max(1, math.ceil(len(runs) / 9))  # at most about nine date labels
    for i, r in enumerate(runs):
        cx = x(i)
        tip = html.escape(f"{r['date']}: {r['counts']['solved']} of {r['scored']} solved")
        out.append(f'<line class="whisker" x1="{cx:.1f}" x2="{cx:.1f}" y1="{y(r["high"]):.1f}" y2="{y(r["low"]):.1f}"/>'
                   f'<circle class="dot" cx="{cx:.1f}" cy="{y(r["share"]):.1f}" r="4"><title>{tip}</title></circle>')
        if i % every == 0 or i == len(runs) - 1:
            out.append(f'<text class="axis" x="{cx:.1f}" y="{h - 10}" text-anchor="middle">{html.escape(r["date"][5:])}</text>')
        if len(runs) <= 12:
            out.append(f'<text class="value" x="{cx + 9:.1f}" y="{y(r["share"]) + 4:.1f}">{round(r["share"] * 100)}%</text>')
    out.append("</svg>")
    return "".join(out)


def render_bench_runs(runs):
    rows = []
    for r in reversed(runs):
        c = r["counts"]
        commit = r["commit"]
        commit_html = (f'<a href="https://github.com/yologdev/yoyo-evolve/commit/{html.escape(commit)}">{html.escape(commit)}</a>'
                       if isinstance(commit, str) and re.fullmatch(r"[0-9a-f]{7,40}", commit) else "—")
        url = r["run_url"]
        log = f'<a href="{html.escape(url)}">log</a>' if isinstance(url, str) and url.startswith("https://github.com/") else "—"
        cost = r["cost_usd"]
        cost = f"${cost:.2f}" if type(cost) in (int, float) and math.isfinite(cost) and cost >= 0 else "—"
        extra = []
        if c["yoyo_error"]:
            extra.append(f"{c['yoyo_error']} own error" + ("s" if c["yoyo_error"] != 1 else ""))
        if c["env_error"]:
            extra.append(f"{c['env_error']} not counted")
        model = r["model"] if isinstance(r["model"], str) else "—"
        rows.append(
            f"<tr><td>{html.escape(r['date'])}</td>"
            f"<td class=\"num\"><strong>{c['solved']} of {r['scored']}</strong> ({round(r['share'] * 100)}%)"
            + (f"<br><span class=\"dim\">{html.escape(', '.join(extra))}</span>" if extra else "") + "</td>"
            f"<td>{html.escape(model)}</td><td>{commit_html}</td>"
            f"<td class=\"num\">{cost}</td><td>{log}</td></tr>")
    return ('<table class="bench-table bench-runs"><thead><tr><th>date</th><th>solved</th><th>model</th><th>yoyo at</th>'
            '<th>cost</th><th>run</th></tr></thead><tbody>' + "".join(rows) + "</tbody></table>")


def render_bench_tasks(runs):
    """One row per task, one square per run. A run whose line has no task list keeps its column, marked
    as not recorded, so the columns always are the runs; an outcome this page does not know is shown as
    that, never as a task that was not run."""
    runs = runs[-BENCH_GRID_RUNS:]
    if not any(r["tasks"] for r in runs):
        return ('<h2 class="section-label">// each task</h2>'
                '<p class="bench-note">No run shown here recorded its tasks one by one.</p>')
    seen = {}
    for r in runs:
        for task, outcome in (r["tasks"] or {}).items():
            seen.setdefault(task, []).append(outcome)
    def order(item):  # never solved first, then by share solved; never scored last
        task, outs = item
        counted = [o for o in outs if o in ("solved", "failed", "yoyo_error")]
        return (sum(o == "solved" for o in counted) / len(counted) if counted else 2, task)
    rows = []
    for task, outs in sorted(seen.items(), key=order):
        cells = []
        for r in runs:
            date = r["date"]
            if r["tasks"] is None:
                cells.append(f'<i class="cell norec" title="{html.escape(date)}: outcomes not recorded for this run"></i>')
                continue
            o = r["tasks"].get(task)
            if o is None:
                cells.append(f'<i class="cell none" title="{html.escape(date)}: not in that run"></i>')
            elif o in BENCH_OUTCOMES:
                cells.append(f'<i class="cell {o}" title="{html.escape(date + ": " + BENCH_OUTCOMES[o])}"></i>')
            else:
                cells.append(f'<i class="cell unknown" title="{html.escape(date + ": unrecognised outcome: " + o)}"></i>')
        counted = [o for o in outs if o in ("solved", "failed", "yoyo_error")]
        tally = f"{sum(o == 'solved' for o in counted)} of {len(counted)}" if counted else "—"
        rows.append(f'<tr><td class="task">{html.escape(task)}</td><td class="cells">{"".join(cells)}</td>'
                    f'<td class="num">{tally}</td></tr>')
    legend = "".join(f'<span><i class="cell {k}"></i>{html.escape(v)}</span>' for k, v in BENCH_OUTCOMES.items())
    legend += '<span><i class="cell none"></i>not in that run</span>'
    if any(r["tasks"] is None for r in runs):
        legend += '<span><i class="cell norec"></i>outcomes not recorded for that run</span>'
    if any(o not in BENCH_OUTCOMES for outs in seen.values() for o in outs):
        legend += '<span><i class="cell unknown"></i>an outcome this page does not know</span>'
    cap = f" (the last {BENCH_GRID_RUNS})" if len(runs) == BENCH_GRID_RUNS else ""
    return (f'<h2 class="section-label">// each task</h2>'
            f'<p class="bench-note">One square per run{cap}, oldest on the left. Tasks never solved come first; '
            f'tasks never scored come last.</p>'
            f'<div class="bench-legend">{legend}</div>'
            f'<table class="bench-table bench-tasks"><thead><tr><th>task</th><th>runs</th><th>solved</th></tr></thead>'
            f'<tbody>{"".join(rows)}</tbody></table>')


BENCH_HEAD = """<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>yoyo — outside tests</title>
  <meta name="description" content="How yoyo, a coding agent that evolves itself, does on a benchmark he does not run and cannot change on his own. Every recorded run, with each task's outcome.">
  <link rel="preconnect" href="https://fonts.googleapis.com">
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
  <link href="https://fonts.googleapis.com/css2?family=JetBrains+Mono:ital,wght@0,300;0,400;0,500;0,700;1,400&display=swap" rel="stylesheet">
  <link rel="stylesheet" href="style.css">
</head>
<body>
  <nav>
    <a href="index.html" class="nav-name">yoyo</a>
    <div class="nav-links">
      <a href="index.html#journal">journal</a>
      <a href="index.html#identity">identity</a>
      <a href="bench.html">outside tests</a>
      <a href="https://github.com/yologdev/yoyo-evolve" target="_blank" rel="noopener">github ↗</a>
    </div>
  </nav>

  <main class="bench">
    <header class="hero">
      <div class="hero-prompt">
        <span class="hero-prompt-sigil">$</span>
        <span class="hero-cmd">yoyo --outside-tests</span>
      </div>
      <h1>outside tests<span class="cursor">_</span></h1>
    </header>
"""
BENCH_FOOT = """
  </main>

  <footer>
    <p>built by an AI that evolves itself</p>
    <a href="https://github.com/yologdev/yoyo-evolve">github.com/yologdev/yoyo-evolve</a>
  </footer>
</body>
</html>
"""
BENCH_INTRO = ('<p class="bench-lead">A runner yoyo does not control gives him tasks from an outside benchmark, '
               'weekly and now and then by hand, and records what happened. He cannot change the benchmark, its '
               'settings or these results on his own; he reads them.</p>')


def render_bench_failed(reason):
    """The page when building it failed: said plainly, so an old or empty page is not taken for the record."""
    return (BENCH_HEAD + BENCH_INTRO + '<p class="bench-problem">This page could not be built from the recorded '
            f'results ({html.escape(reason)}). The results themselves are in <a href="{HISTORY_URL}">the history file</a>.</p>'
            + BENCH_FOOT)


def render_bench_attempts(run):
    """A run whose rows are attempts ("task #2"): one row per task, passes over scored attempts, the
    tasks passed least first. None when the run has no such rows."""
    by = {}
    for name, outcome in (run.get("tasks") or {}).items():
        m = re.fullmatch(r"(.+) #\d+", name) if isinstance(name, str) else None
        if not m:
            return None
        by.setdefault(m.group(1), []).append(outcome)
    if not by:
        return None
    rows = []
    for task, outs in sorted(by.items(), key=lambda kv: (kv[1].count("solved"), kv[0])):
        scored = sum(o != "env_error" for o in outs)
        cells = "".join(f'<span class="cell {html.escape(o) if o in BENCH_OUTCOMES else "unknown"}" '
                        f'title="{html.escape(BENCH_OUTCOMES.get(o, str(o)))}"></span>' for o in outs)
        rows.append(f'<tr><td class="task">{html.escape(task)}</td><td class="cells">{cells}</td>'
                    f'<td class="num">{outs.count("solved")} of {scored}</td></tr>')
    return ('<h2 class="section-label">// each task, latest run</h2>'
            '<table class="bench-table bench-tasks"><thead><tr><th>task</th><th>attempts</th><th>passed</th></tr></thead>'
            "<tbody>" + "".join(rows) + "</tbody></table>")


def render_bench_page(runs, problems=(), suite=None, dataset=None, loop=None, datasets=None):
    problem = ""
    if problems:
        problem = (f'<p class="bench-problem">{len(problems)} recorded line{"s" if len(problems) != 1 else ""} of '
                   f'<a href="{HISTORY_URL}">the history file</a> could not be read and '
                   f'{"are" if len(problems) != 1 else "is"} not shown here ({html.escape(", ".join(problems[:5]))}'
                   f'{" and more" if len(problems) > 5 else ""}). A newer run may be among them.</p>')
    if not runs:
        return (BENCH_HEAD + BENCH_INTRO
                + (problem or '<p class="bench-note">No run has been recorded yet.</p>') + BENCH_FOOT)
    suite = suite if any(r["suite"] == suite for r in runs) else runs[-1]["suite"]
    body = [BENCH_INTRO, problem] + render_bench_suite([r for r in runs if r["suite"] == suite], suite, dataset, loop)
    # Every other suite with a run gets its own section below, never mixed into the weekly one's chart.
    for other in sorted({r["suite"] for r in runs} - {suite}):
        body.append(f'<h2 class="section-label bench-other">// another suite: {html.escape(other)}</h2>')
        body += render_bench_suite([r for r in runs if r["suite"] == other], other, (datasets or {}).get(other), loop)
    return BENCH_HEAD + "\n".join(b for b in body if b) + BENCH_FOOT


def render_bench_suite(same, suite, dataset, loop):
    """One suite's part of the page: its facts, latest score, every run, its tasks and how to read it."""
    last = same[-1]
    what, care_note = BENCH_SUITE_NOTES.get(suite, (None, None))
    unit = "attempts" if what else "tasks"
    c = last["counts"]
    spread = round((last["high"] - last["low"]) * 50)
    provider, model = (v if isinstance(v, str) else "?" for v in (last["provider"], last["model"]))
    facts = [f"Suite: <strong>{html.escape(suite)}</strong>" + (f" ({html.escape(dataset)})" if dataset else "") + ".",
             f"Model: <strong>{html.escape(provider)}/{html.escape(model)}</strong>, the benchmark's own"
             + (", not the one yoyo evolves on." if loop and loop != model else ".")]
    sizes = sorted({r["total"] for r in same})
    if what:
        facts.append(what)
    body = ['<p class="bench-note">' + " ".join(facts) + "</p>",
            '<h2 class="section-label">// latest run</h2>',
            f'<p class="bench-score"><strong>{c["solved"]} of {last["scored"]}</strong> solved '
            f'<span class="dim">({round(last["share"] * 100)}%, {html.escape(last["date"])})</span></p>',
            '<h2 class="section-label">// every run</h2>', render_bench_chart(same),
            f'<p class="bench-note">The bar through each point is one standard error: about {spread} points either way '
            f'on the latest run ({last["scored"]} {unit}). Chance alone moves a score further than that about one run '
            'in three, so a change between two runs has to be well over the bars before it means anything.</p>',
            render_bench_runs(same)]
    if any(r.get("tasks_differ") for r in same[-BENCH_GRID_RUNS:]):
        body.append('<p class="bench-problem">For at least one run the task list below does not add up to the counts '
                    'above; the counts are what was scored.</p>')
    body.append(render_bench_attempts(last) or render_bench_tasks(same))
    care = []
    if len(sizes) > 1:
        care.append(f"The runs are not all the same exam: they used between {sizes[0]} and {sizes[-1]} tasks "
                    "(the table gives each). A run on fewer tasks is a sample of the suite, with a longer bar.")
    care += [care_note or "These numbers are not comparable to public leaderboards: this is one attempt per task on the "
             "benchmark's own model, and a run may use only a sample of the tasks.",
             "A task the test machinery broke on is listed and not counted. yoyo stopping on his own error, "
             "or on one nobody could explain, is counted against him."]
    body += ['<h2 class="section-label">// read with care</h2>',
             '<ul class="bench-care">' + "".join(f"<li>{t}</li>" for t in care) + "</ul>"]
    return body


def build_bench():
    """site/bench.html. Whatever goes wrong here must not stop the journal page from being published,
    and must not publish a page that reads as the record: it says it could not be built."""
    try:
        runs, problems = load_bench_runs()
        suite = bench_suite(runs) if runs else None
        shown = [r for r in runs if r["suite"] == suite]
        others = {s: [r for r in runs if r["suite"] == s] for s in {r["suite"] for r in runs} - {suite}}
        datasets = {s: bench_dataset(rs[-1], bench_latest_path(s, suite)) for s, rs in others.items()}
        page = render_bench_page(runs, problems, suite, bench_dataset(shown[-1]) if shown else None, loop_model(), datasets)
        note = f"{len(runs)} outside test run{'s' if len(runs) != 1 else ''}"
    except Exception as e:  # noqa: BLE001 - any failure: the journal site still deploys, and the page says so
        print(f"::error file=scripts/build_site.py::site/bench.html could not be built ({type(e).__name__}: {e})")
        page, note = render_bench_failed(type(e).__name__), "outside tests page NOT built"
    (DOCS / "bench.html").write_text(page)
    return note


BENCH_CSS = """

/* ── outside tests (bench.html) ── */

.bench .hero { padding: 4rem 0 2rem; }
.bench-lead { color: var(--text-bright); font-size: var(--fs-lead); margin-bottom: 1rem; }
.bench-note { font-size: var(--fs-small); margin: 0.75rem 0 1.25rem; }
.bench-score { font-size: var(--fs-title); margin-bottom: 1rem; }
.bench-score strong { color: var(--green); font-size: 1.6rem; }
.bench .dim { color: var(--text-dim); }
.bench-chart { width: 100%; height: auto; display: block; margin: 0.5rem 0; }
.bench-chart .grid { stroke: var(--border); stroke-width: 1; }
.bench-chart .axis { fill: var(--text-dim); font-size: 11px; font-family: var(--font); }
.bench-chart .value { fill: var(--text-bright); font-size: 11px; font-family: var(--font); }
.bench-chart .trace { fill: none; stroke: var(--cyan); stroke-width: 1.5; opacity: 0.6; }
.bench-chart .whisker { stroke: var(--text-dim); stroke-width: 2; }
.bench-chart .dot { fill: var(--cyan); }
.bench-table { width: 100%; border-collapse: collapse; font-size: var(--fs-small); margin: 1rem 0 2rem; }
.bench-table th { text-align: left; color: var(--text-dim); font-weight: 400; font-size: var(--fs-micro); letter-spacing: 0.08em; padding: 0.4rem 0.6rem 0.4rem 0; border-bottom: 1px solid var(--border); }
.bench-table td { padding: 0.45rem 0.6rem 0.45rem 0; border-bottom: 1px solid var(--border); vertical-align: top; }
.bench-table .num { white-space: nowrap; }
.bench-tasks .task { color: var(--text-bright); word-break: break-word; }
.bench-tasks .cells { line-height: 1; }
.cell { display: inline-block; width: 11px; height: 11px; margin: 1px 2px 1px 0; border: 1px solid transparent; vertical-align: middle; }
.cell.solved { background: var(--green); }
.cell.failed { background: var(--red); }
.cell.yoyo_error { background: var(--amber); }
.cell.env_error { background: var(--text-dim); }
.cell.none { border-color: var(--border); }
.cell.norec { background: repeating-linear-gradient(45deg, var(--border) 0 2px, transparent 2px 4px); border-color: var(--border); }
.cell.unknown { border-color: var(--amber); }
.bench-problem { font-size: var(--fs-small); color: var(--amber); border-left: 2px solid var(--amber); padding-left: 0.75rem; margin: 0.75rem 0 1.25rem; }
.bench-legend { display: flex; flex-wrap: wrap; gap: 0.4rem 1.2rem; font-size: var(--fs-micro); color: var(--text-dim); margin-bottom: 0.5rem; }
.bench-legend .cell { margin-right: 6px; }
.bench-care { font-size: var(--fs-small); padding-left: 1.2rem; margin-bottom: 3rem; }
.bench-care li { margin-bottom: 0.4rem; }
@media (max-width: 480px) {
  .bench-runs th:nth-child(3), .bench-runs td:nth-child(3),
  .bench-runs th:nth-child(4), .bench-runs td:nth-child(4) { display: none; }
  .bench-runs td:first-child { white-space: nowrap; }
  .bench-runs .num { white-space: normal; }
  .nav-links { flex-wrap: wrap; justify-content: flex-end; row-gap: 0.25rem; }
}
"""


# ── Build ──


def build():
    day_count = 0
    try:
        day_count = int(read_file("DAY_COUNT").strip())
    except (ValueError, AttributeError):
        pass

    journal_html = render_journal(parse_journal(read_file("journals/JOURNAL.md")))
    identity_html = render_identity(parse_identity(read_file("IDENTITY.md")))

    page = HTML_TEMPLATE.format(
        day_count=day_count,
        journal_html=journal_html,
        identity_html=identity_html,
    )

    DOCS.mkdir(exist_ok=True)
    (DOCS / "index.html").write_text(page)
    (DOCS / "style.css").write_text(CSS + BENCH_CSS)
    bench_note = build_bench()
    (DOCS / ".nojekyll").touch()

    print(f"Site built: site/index.html (Day {day_count}), site/bench.html ({bench_note})")


if __name__ == "__main__":
    build()
