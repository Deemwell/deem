"""Benchmark A — generation efficiency (static part): tokens and characters
needed to express the same program in Python, Rust and Deem, measured with
real LLM tokenizers. Programs are verified to be equivalent (same output).

Writes benchmarks/results/generation.{json,md,svg}.
"""
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
RESULTS = os.path.join(ROOT, "benchmarks", "results")
Deem = os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")
EXEC_TASKS = os.path.join(ROOT, "benchmarks", "execution", "tasks")
sys.path.insert(0, HERE)
from tasks import TASKS  # noqa: E402


def load_tokenizers():
    toks = {}
    try:
        import tiktoken
        for name in ["cl100k_base", "o200k_base"]:
            enc = tiktoken.get_encoding(name)
            toks[{"cl100k_base": "GPT-4 (cl100k)", "o200k_base": "GPT-4o (o200k)"}[name]] = (lambda e: lambda s: len(e.encode(s)))(enc)
    except Exception as e:
        print("tiktoken unavailable:", e)
    try:
        from tokenizers import Tokenizer
        for label, repo in [("Qwen2.5-Coder", "Qwen/Qwen2.5-Coder-7B-Instruct"), ("DeepSeek-V3", "deepseek-ai/DeepSeek-V3"), ("Phi-3.5 (Llama-2 SP)", "microsoft/Phi-3.5-mini-instruct")]:
            try:
                t = Tokenizer.from_pretrained(repo)
                toks[label] = (lambda t: lambda s: len(t.encode(s, add_special_tokens=False).ids))(t)
            except Exception as e:
                print("skip", label, str(e)[:80])
    except Exception as e:
        print("tokenizers unavailable:", e)
    return toks


def run(cmd, cwd=None):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=120, cwd=cwd)
        return r.stdout.replace("\r\n", "\n") if r.returncode == 0 else None
    except Exception:
        return None


def norm(out):
    return None if out is None else out.replace("'", '"').strip()


def verify(name, src):
    """Run all versions; return dict lang -> bool (output equals Python's)."""
    d = tempfile.mkdtemp(prefix="deemgen_")
    res = {}
    paths = {}
    for lang, ext in [("py", "py"), ("deem", "deem"), ("rs", "rs")]:
        if src.get(lang):
            p = os.path.join(d, f"{name}.{ext}")
            with open(p, "w", encoding="utf-8", newline="\n") as f:
                f.write(src[lang])
            paths[lang] = p
    ref = norm(run([sys.executable, paths["py"]], cwd=d))
    res["py"] = ref is not None
    res["deem"] = norm(run([Deem, "run", paths["deem"]], cwd=d)) == ref
    if "rs" in paths and shutil.which("rustc"):
        exe = os.path.join(d, name + ".exe")
        if subprocess.run(["rustc", "-O", "-o", exe, paths["rs"]], capture_output=True).returncode == 0:
            res["rs"] = norm(run([exe], cwd=d)) == ref
        else:
            res["rs"] = False
    shutil.rmtree(d, ignore_errors=True)
    return res


def deem_format(src, pretty):
    with tempfile.NamedTemporaryFile("w", suffix=".deem", delete=False, encoding="utf-8") as f:
        f.write(src)
        p = f.name
    out = run([Deem, "format", p] + (["--pretty"] if pretty else []))
    os.unlink(p)
    return out.strip() + "\n" if out else src


def collect():
    tasks = dict(TASKS)
    for t in sorted(os.listdir(EXEC_TASKS)):
        d = os.path.join(EXEC_TASKS, t)
        src = {}
        for lang in ["py", "deem", "rs"]:
            p = os.path.join(d, "prog." + lang)
            if os.path.exists(p):
                src[lang] = open(p, encoding="utf-8").read()
        src.setdefault("rs", None)
        tasks["exec_" + t] = src
    return tasks


def main():
    toks = load_tokenizers()
    tasks = collect()
    rows = []
    for name, src in tasks.items():
        ok = verify(name, src)
        variants = {
            "Python": src["py"],
            "Rust": src.get("rs"),
            "Deem compact": deem_format(src["deem"], False),
            "Deem pretty": deem_format(src["deem"], True),
        }
        row = {"task": name, "equivalent": ok, "chars": {}, "bytes": {}, "tokens": {}}
        for v, text in variants.items():
            if not text:
                continue
            row["chars"][v] = len(text)
            row["bytes"][v] = len(text.encode("utf-8"))
            row["tokens"][v] = {k: f(text) for k, f in toks.items()}
        rows.append(row)
        print(f"{name:<22} equiv={ok}  " + "  ".join(f"{v}={statistics.mean(row['tokens'][v].values()):.0f}" for v in row["tokens"]), flush=True)
    # prompt-pack cost (break-even analysis)
    pp = os.path.join(ROOT, "docs", "PROMPT_PACK.md")
    pack_tokens = None
    if os.path.exists(pp):
        text = open(pp, encoding="utf-8").read()
        m = re.search(r"<!-- SYSTEM-PROMPT-START -->(.*?)<!-- SYSTEM-PROMPT-END -->", text, re.S)
        if m:
            pack_tokens = {k: f(m.group(1)) for k, f in toks.items()}
    data = {"tokenizers": list(toks), "rows": rows, "prompt_pack_tokens": pack_tokens}
    os.makedirs(RESULTS, exist_ok=True)
    with open(os.path.join(RESULTS, "generation.json"), "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)
    report(data)


def report(data):
    rows = data["rows"]
    tk = data["tokenizers"]
    langs = ["Python", "Rust", "Deem compact", "Deem pretty"]
    L = ["# Benchmark A — Generation efficiency (tokens)", "", "Same programs written in Python, Rust and Deem; each Deem/Rust version is verified to print exactly what the Python version prints (column *eq*). Token counts are the mean over tokenizers: " + ", ".join(tk) + ".", ""]
    L.append("| task | eq (deem/rs) | Python | Rust | Deem compact | Deem pretty | Deem vs Python |")
    L.append("|---|---|---|---|---|---|---|")
    ratios = []
    ratios_rs = []
    for r in rows:
        m = {v: statistics.mean(r["tokens"][v].values()) for v in r["tokens"]}
        ratio = m["Deem compact"] / m["Python"]
        ratios.append(ratio)
        if "Rust" in m:
            ratios_rs.append(m["Deem compact"] / m["Rust"])
        eq = f"{'✓' if r['equivalent'].get('deem') else '✗'}/{'✓' if r['equivalent'].get('rs') else ('—' if 'rs' not in r['equivalent'] else '✗')}"
        L.append(f"| {r['task']} | {eq} | {m['Python']:.0f} | {m.get('Rust', float('nan')):.0f} | {m['Deem compact']:.0f} | {m['Deem pretty']:.0f} | {(ratio - 1) * 100:+.0f}% |")
    tot = {v: sum(statistics.mean(r["tokens"][v].values()) for r in rows if v in r["tokens"]) for v in langs}
    rs_rows = [r for r in rows if "Rust" in r["tokens"]]
    L += ["", f"**Totals** (all {len(rows)} tasks): Python {tot['Python']:.0f}, Deem compact {tot['Deem compact']:.0f} tokens → Deem needs **{(tot['Deem compact'] / tot['Python'] - 1) * 100:+.1f}%** tokens vs Python.",
          f"Median per-task ratio Deem/Python = {statistics.median(ratios):.2f}; Deem/Rust (tasks with a Rust version, {len(rs_rows)}) = {statistics.median(ratios_rs):.2f}.", ""]
    L += ["Per tokenizer (sum over tasks, Deem compact ÷ Python):", "", "| tokenizer | Python | Rust (subset) | Deem compact | Deem pretty | Deem/Python |", "|---|---|---|---|---|---|"]
    for t in tk:
        s = {v: sum(r["tokens"][v][t] for r in rows if v in r["tokens"]) for v in langs}
        L.append(f"| {t} | {s['Python']} | {s['Rust']} | {s['Deem compact']} | {s['Deem pretty']} | {s['Deem compact'] / s['Python']:.2f} |")
    chars = {v: sum(r["chars"].get(v, 0) for r in rows) for v in langs}
    L += ["", f"Characters: Python {chars['Python']}, Deem compact {chars['Deem compact']} ({(chars['Deem compact'] / chars['Python'] - 1) * 100:+.0f}%). Note that the character saving is larger than the token saving — tokens, not characters, are what a model pays for.", ""]
    if data.get("prompt_pack_tokens"):
        pp = statistics.mean(data["prompt_pack_tokens"].values())
        saved = (tot["Python"] - tot["Deem compact"]) / len(rows)
        frac = 1 - tot["Deem compact"] / tot["Python"]
        # prices relative to an uncached input token: cached input ~0.1, output ~4-5 (typical provider pricing)
        cached, out_price = 0.1, 4.0
        need_saved = pp * cached / out_price
        need_prog = need_saved / frac
        L += ["## Break-even with the Deem prompt pack", "",
              f"A model that has never seen Deem needs the language description in its context: the prompt pack costs **{pp:.0f} tokens** (mean). Here a program saves on average **{saved:.1f} output tokens** vs Python ({frac*100:.0f}%).",
              f"* Without prompt caching the pack is paid in full on every request and pays for itself only after ≈ **{pp / saved:.0f} programs generated per request** (input and output priced equally) — for one-off small snippets Deem is *more* expensive.",
              f"* With provider-side prompt caching (cached input ≈ {cached}× and output ≈ {out_price:.0f}× the price of fresh input) the pack costs ≈ {pp * cached:.0f} input-token-equivalents per request and an output token saved is worth {out_price:.0f}. Break-even is at ≈ {need_saved:.0f} saved output tokens, i.e. a program of ≈ **{need_prog:.0f} Python tokens**. Small snippets (median here {statistics.median([statistics.mean(r['tokens']['Python'].values()) for r in rows]):.0f} tokens) do not pay off; programs of a few hundred tokens and more do.",
              "* For a model fine-tuned on Deem (no pack in context) the saving is pure gain. Fewer output tokens also mean proportionally lower generation latency.", ""]
    with open(os.path.join(RESULTS, "generation.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(L))
    # svg: tokens per task, python vs deem
    W, H, left = 980, 420, 60
    names = [r["task"] for r in rows]
    mx = max(statistics.mean(r["tokens"][v].values()) for r in rows for v in r["tokens"])
    bw = (W - left - 20) / len(rows) / 4
    s = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" font-family="sans-serif" font-size="10">', '<text x="60" y="18" font-size="14">Tokens per program (mean over tokenizers): Python / Rust / Deem</text>']
    col = {"Python": "#3776ab", "Rust": "#b7410e", "Deem compact": "#2ca25f"}
    for i, r in enumerate(rows):
        for k, v in enumerate(["Python", "Rust", "Deem compact"]):
            if v not in r["tokens"]:
                continue
            val = statistics.mean(r["tokens"][v].values())
            h = (H - 140) * val / mx
            x = left + i * bw * 4 + k * bw
            s.append(f'<rect x="{x:.1f}" y="{H - 110 - h:.1f}" width="{bw * 0.9:.1f}" height="{h:.1f}" fill="{col[v]}"><title>{r["task"]} {v}: {val:.0f}</title></rect>')
        s.append(f'<text transform="translate({left + i * bw * 4 + bw:.1f},{H - 104}) rotate(60)">{r["task"]}</text>')
    for k, v in enumerate(col):
        s.append(f'<rect x="{left + k * 120}" y="{H - 22}" width="10" height="10" fill="{col[v]}"/><text x="{left + k * 120 + 14}" y="{H - 13}">{v}</text>')
    s.append("</svg>")
    with open(os.path.join(RESULTS, "generation.svg"), "w", encoding="utf-8") as f:
        f.write("\n".join(s))
    print("wrote", os.path.join(RESULTS, "generation.md"))


if __name__ == "__main__":
    if "--report-only" in sys.argv:
        report(json.load(open(os.path.join(RESULTS, "generation.json"), encoding="utf-8")))
    else:
        main()
