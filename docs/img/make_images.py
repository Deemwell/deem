#!/usr/bin/env python3
"""Generate the README images (docs/img/*-dark.svg, *-light.svg) with the standard library only.

Run:  python docs/img/make_images.py
All numbers are copied from files in this repository; the source is named in each caption.
"""
import os
from xml.sax.saxutils import escape

OUT = os.path.dirname(os.path.abspath(__file__))
SANS = "Inter, 'Segoe UI', Helvetica, Arial, sans-serif"
MONO = "'JetBrains Mono', Consolas, 'Courier New', monospace"

THEMES = {
    "dark": dict(surface="#0d1117", card="#161b22", border="#30363d", text="#e6edf3",
                 muted="#9198a1", grid="#21262d", accent="#338ced",
                 g1="#9a9a9a", g2="#7a7a7a", g3="#5f5f5f"),
    "light": dict(surface="#ffffff", card="#f6f8fa", border="#d1d9e0", text="#1f2328",
                  muted="#59636e", grid="#eaeef2", accent="#257de0",
                  g1="#5c5c5c", g2="#858585", g3="#adadad"),
}


def t(x, y, s, size=13, fill="#000", weight=400, anchor="start", mono=False, extra=""):
    fam = MONO if mono else SANS
    if isinstance(x, float):
        x = round(x, 1)
    return (f'<text x="{x}" y="{round(y, 1)}" font-family="{fam}" font-size="{size}" font-weight="{weight}" '
            f'fill="{fill}" text-anchor="{anchor}" {extra}>{escape(s)}</text>')


def bar(x, y, w, h, color, r=4):
    """Horizontal bar starting at x, flat at the base, rounded (r px) at the data end."""
    r = min(r, w / 2, h / 2)
    x, y, w, h = round(x, 1), round(y, 1), round(w, 1), round(h, 1)
    return (f'<path d="M{x},{y} H{x + w - r} Q{x + w},{y} {x + w},{y + r} V{y + h - r} '
            f'Q{x + w},{y + h} {x + w - r},{y + h} H{x} Z" fill="{color}"/>')


def svg(w, h, body, title, desc, th):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}" '
            f'role="img" aria-labelledby="t d"><title id="t">{escape(title)}</title>'
            f'<desc id="d">{escape(desc)}</desc>'
            f'<rect width="{w}" height="{h}" rx="12" fill="{th["surface"]}"/>{body}</svg>\n')


def write(name, mode, content):
    with open(os.path.join(OUT, f"{name}-{mode}.svg"), "w", encoding="utf-8", newline="\n") as f:
        f.write(content)


# ---------------------------------------------------------------- 1. hero
DEEM = ["p=primes(nums[0])",
        "print(len(p),p[-3:],len(pairs(p)|?_[1]-_[0]==2))"]
PY = ["n = int(input())",
      "sieve = [True] * n",
      "sieve[:2] = [False, False]",
      "for i in range(2, int(n ** 0.5) + 1):",
      "    if sieve[i]:",
      "        for j in range(i * i, n, i):",
      "            sieve[j] = False",
      "p = [i for i in range(n) if sieve[i]]",
      "print(len(p), p[-3:], sum(1 for a, b in zip(p, p[1:]) if b - a == 2))"]


def hero(mode):
    th = THEMES[mode]
    W, H = 1080, 540
    b = []
    b.append(t(56, 118, "Deem", 76, th["text"], 700, extra='letter-spacing="-2"'))
    b.append(f'<rect x="58" y="136" width="56" height="4" rx="2" fill="{th["accent"]}"/>')
    b.append(t(56, 182, "Short like Python. Fast like Rust.", 26, th["text"], 600))
    b.append(t(56, 216, "Designed for code written by AI models.", 26, th["muted"], 400))
    b.append(t(W - 56, 70, "v0.1.0  ·  open source  ·  MIT / Apache-2.0", 14, th["muted"], 400, "end"))
    cx, cy, cw, ch = 56, 250, W - 112, 244
    b.append(f'<rect x="{cx}" y="{cy}" width="{cw}" height="{ch}" rx="10" fill="{th["card"]}" stroke="{th["border"]}"/>')
    dx = cx + 28
    px = cx + 452
    div = px - 28
    b.append(f'<line x1="{div}" y1="{cy + 16}" x2="{div}" y2="{cy + ch - 16}" stroke="{th["border"]}"/>')
    b.append(t(dx, cy + 38, "Deem", 14, th["text"], 600))
    b.append(t(dx + 56, cy + 38, "30 tokens", 14, th["accent"], 600))
    b.append(t(px, cy + 38, "Python", 14, th["text"], 600))
    b.append(t(px + 62, cy + 38, "115 tokens", 14, th["muted"], 600))
    for i, line in enumerate(DEEM):
        b.append(t(dx, cy + 78 + i * 20, line, 12, th["text"], mono=True))
    b.append(t(dx, cy + 78 + 3 * 20, "primes below n: count, last three,", 12, th["muted"], mono=True))
    b.append(t(dx, cy + 78 + 4 * 20, "twin pairs. Same output as Python.", 12, th["muted"], mono=True))
    for i, line in enumerate(PY):
        b.append(t(px, cy + 78 + i * 18, line, 12, th["text"], mono=True, extra='xml:space="preserve"'))
    b.append(t(56, 522, "Hand-written example (examples/showcase/primes), o200k tokens. "
               "Across 8 programs Deem is 23% shorter; in 2 of 8 Python is shorter.", 12.5, th["muted"]))
    return svg(W, H, "".join(b), "Deem: Short like Python. Fast like Rust. Designed for code written by AI models.",
               "Wordmark and tagline, with the primes program in Deem (30 tokens) next to Python (115 tokens).", th)


# ---------------------------------------------------------------- 2. tokens
TOK = [("Haiku", 4180, 3816, 7836, 18047, "−47%"),
       ("Sonnet", 3390, 3550, 7315, 15552, "−54%"),
       ("Opus", 3476, 3783, 8221, 20206, "−58%")]


def tokens(mode):
    th = THEMES[mode]
    W = 880
    left, scale_w = 120, 520
    mx = 20206.0
    series = [("Deem", th["accent"]), ("Python, same brevity rules", th["g1"]),
              ("Python, plain", th["g2"]), ("Rust", th["g3"])]
    b = [t(40, 48, "Code tokens written by the model, first attempt", 20, th["text"], 600),
         t(40, 72, "80 tasks per model, hidden tests, o200k tokenizer. Shorter is better.", 13, th["muted"])]
    lx = 40
    for name, col in series:
        b.append(f'<rect x="{lx}" y="90" width="12" height="12" rx="3" fill="{col}"/>')
        b.append(t(lx + 18, 101, name, 12.5, th["text"]))
        lx += 18 + int(len(name) * 7.0) + 26
    top = 128
    bh, gap, grp = 11, 2, 26
    gh = 4 * bh + 3 * gap
    total_h = 3 * gh + 2 * grp
    for v in [0, 5000, 10000, 15000, 20000]:
        x = left + v / mx * scale_w
        b.append(f'<line x1="{x:.1f}" y1="{top - 8}" x2="{x:.1f}" y2="{top + total_h + 4}" stroke="{th["grid"]}"/>')
        b.append(t(x, top + total_h + 22, f"{v:,}", 11.5, th["muted"], anchor="middle"))
    y = top
    for model, d, pr, pp, rs, pct in TOK:
        b.append(t(left - 14, y + gh / 2 + 5, model, 14, th["text"], 600, "end"))
        for i, (v, si) in enumerate([(d, 0), (pr, 1), (pp, 2), (rs, 3)]):
            yy = y + i * (bh + gap)
            w = v / mx * scale_w
            b.append(bar(left, yy, w, bh, series[si][1]))
            label = f"{v:,}"
            if si == 0:
                label += f"  ({pct} vs plain Python)"
            b.append(t(left + w + 8, yy + 9.5, label, 12, th["text"], 600 if si == 0 else 400))
        y += gh + grp
    ytxt = top + total_h + 54
    cap = ["Most of the gap against plain Python comes from the prompt and the library, not the syntax:",
           "Python given the same brevity rules lands within 10% of Deem (Deem is +10% to −8% against it).",
           "Source: benchmarks/results/final_run.md (\"All three suites together\"); docs/COMPARISON.md, section 1."]
    for i, s in enumerate(cap):
        b.append(t(40, ytxt + i * 19, s, 12.5, th["muted"]))
    H = ytxt + 3 * 19 + 10
    return svg(W, H, "".join(b), "Code tokens written by models, first attempt, 80 tasks",
               "Horizontal bars per model (Haiku, Sonnet, Opus) for Deem, Python with the same brevity rules, plain Python and Rust. "
               "Haiku 4180, 3816, 7836, 18047; Sonnet 3390, 3550, 7315, 15552; Opus 3476, 3783, 8221, 20206.", th)


# ---------------------------------------------------------------- 3. speed
SPEED = [("fib*", 0.56), ("Monte Carlo", 1.04), ("array 2M", 1.00), ("sort 300k", 1.35),
         ("parallel", 1.16), ("file 200k lines", 0.64), ("strings", 0.55), ("sieve 3M", 1.04),
         ("matmul 120x120", 1.10)]


def speed(mode):
    th = THEMES[mode]
    W = 880
    left, scale_w, mx = 170, 520, 1.5
    top = 120
    row = 30
    bh = 12
    b = [t(40, 48, "Run time of Deem relative to Rust", 20, th["text"], 600),
         t(40, 72, "Best Deem variant divided by Rust -O, median of 11 warm runs. Below 1.0, Deem is faster.", 13, th["muted"])]
    plot_h = len(SPEED) * row
    for v in [0, 0.5, 1.0, 1.5]:
        x = left + v / mx * scale_w
        if v != 1.0:
            b.append(f'<line x1="{x:.1f}" y1="{top - 8}" x2="{x:.1f}" y2="{top + plot_h}" stroke="{th["grid"]}"/>')
        b.append(t(x, top + plot_h + 20, f"{v:.1f}", 11.5, th["muted"], anchor="middle"))
    for i, (name, v) in enumerate(SPEED):
        y = top + i * row + (row - bh) / 2
        b.append(t(left - 14, y + 10.5, name, 13, th["text"], anchor="end"))
        w = v / mx * scale_w
        b.append(bar(left, y, w, bh, th["accent"]))
        b.append(t(left + w + 8, y + 10.5, f"{v:.2f}", 12, th["text"], 600))
    x1 = left + 1.0 / mx * scale_w
    b.append(f'<line x1="{x1:.1f}" y1="{top - 12}" x2="{x1:.1f}" y2="{top + plot_h}" stroke="{th["text"]}" '
             f'stroke-width="1.5" stroke-dasharray="4 3"/>')
    b.append(t(x1, top - 18, "Rust = 1.0", 12, th["text"], 600, "middle"))
    ytxt = top + plot_h + 50
    lines = ["Rust references are idiomatic rustc -O code with bounds checks and the default allocator. Deem removes",
             "provable checks and ships its own allocator; hand-tuned Rust would close the gap. Deem's fast path",
             "compiles through LLVM, so its ceiling is well-written Rust.",
             "* fib is not comparable: Deem memoises pure recursive functions, so it runs a different algorithm.",
             "Source: benchmarks/results/execution.md; docs/SPEED_D10.md; docs/SPEED_FAIR.md. One Windows laptop, ±5–10% noise."]
    for i, s in enumerate(lines):
        b.append(t(40, ytxt + i * 19, s, 12.5, th["muted"]))
    H = ytxt + len(lines) * 19 + 8
    return svg(W, H, "".join(b), "Deem run time relative to Rust, per benchmark task",
               "Horizontal bars of the Deem to Rust time ratio: fib 0.56, Monte Carlo 1.04, array 1.00, sort 1.35, parallel 1.16, "
               "file 0.64, strings 0.55, sieve 1.04, matmul 1.10. Reference line at 1.0 is Rust.", th)


# ---------------------------------------------------------------- 4. tiles
TILES = [("−7% to −18%", "cost per request",
          ["vs the best Python setup,", "with the prompt cached."],
          "Without the cache Deem is not cheaper.", "docs/COST.md"),
         ("77–79 / 80", "correct on the first try",
          ["Python: 79–80 / 80. All arms", "solve 80/80 in 3 attempts."],
          "Deem needs slightly more retries.", "final_run.md"),
         ("95.9%", "injected bugs caught before run",
          ["Python: 0%. Rust: 96.1%. Silently", "wrong: Deem 2.5%, Python 17.6%."],
          "Sonnet programs, suite 40.", "docs/SILENT_WRONG.md")]


def tiles(mode):
    th = THEMES[mode]
    W, H = 880, 250
    b = []
    tw, gap = 270, 15
    for i, (big, label, lines, note, src) in enumerate(TILES):
        x = 20 + i * (tw + gap)
        y = 20
        b.append(f'<rect x="{x}" y="{y}" width="{tw}" height="{H - 40}" rx="10" fill="{th["card"]}" stroke="{th["border"]}"/>')
        b.append(f'<rect x="{x + 20}" y="{y + 20}" width="28" height="4" rx="2" fill="{th["accent"]}"/>')
        b.append(t(x + 20, y + 72, big, 34, th["text"], 700, extra='letter-spacing="-0.5"'))
        b.append(t(x + 20, y + 98, label, 14, th["text"], 600))
        for j, s in enumerate(lines):
            b.append(t(x + 20, y + 126 + j * 18, s, 12.5, th["muted"]))
        b.append(t(x + 20, y + 176, note, 12, th["muted"], extra='font-style="italic"'))
        b.append(t(x + 20, y + 200, "Source: " + src, 11.5, th["muted"]))
    return svg(W, H, "".join(b), "Cost, first-try correctness and errors caught before run",
               "Cost per request 7 to 18 percent lower with a cached prompt; first try 77 to 79 of 80 against Python 79 to 80; "
               "95.9 percent of injected bugs rejected before running against 0 percent for Python.", th)


for mode in ("dark", "light"):
    write("hero", mode, hero(mode))
    write("tokens", mode, tokens(mode))
    write("speed", mode, speed(mode))
    write("stats", mode, tiles(mode))
print("ok")
