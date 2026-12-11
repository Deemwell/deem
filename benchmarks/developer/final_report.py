"""Final comparative run: one table of every metric for every (model, suite, arm).

Arms: deem (step 9 prompt), python (plain), pystyle (plain + the Deem style rules), pymax (library +
examples + style), rust (plain), rsstyle (plain + style). Reads the batch results
benchmarks/results/developer_<suite>_final_<model>[_<arm>]_batch_<lang>.json, the model wall times of the
first round (durations.json written while the agents ran), and measures for every final
program its build time (rustc -O / deem check / none for Python) and its run time over all
hidden tests. Writes benchmarks/results/final_run.json and final_run.md.

  py -3.12 benchmarks/developer/final_report.py --durations DIR/durations.json [--no-timing]
"""
import legacy
import argparse
import glob
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
RES = os.path.join(ROOT, "benchmarks", "results")
Deem = os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")
RUSTC = shutil.which("rustc") or os.path.join(os.path.expanduser("~"), ".cargo", "bin", "rustc.exe" if os.name == "nt" else "rustc")
sys.path.insert(0, HERE)
SUITES = {}
for mod, key in (("tasks40", "40"), ("tasks_fresh", "fresh"), ("tasks_indep", "indep")):
    SUITES[key] = {t["id"]: t for t in __import__(mod).T}
MODELS = ["haiku", "sonnet", "opus"]
ARMS = [("deem", "deem", ""), ("python", "python", ""), ("pystyle", "python", "_pystyle"), ("pymax", "python", "_pymax"), ("rust", "rust", ""), ("rsstyle", "rust", "_rsstyle")]
ARM_NAMES = {"deem": "Deem", "python": "Python", "pystyle": "Python + style", "pymax": "Python + library + style", "rust": "Rust", "rsstyle": "Rust + style"}
REF = {}


def ntok(s):
    import tiktoken
    return len(tiktoken.get_encoding("o200k_base").encode(s))


def expected(suite, tid, inp):
    k = (suite, tid, inp)
    if k not in REF:
        REF[k] = subprocess.run([sys.executable, "-c", SUITES[suite][tid]["ref"]], input=inp + "\n", capture_output=True, text=True).stdout
    return REF[k]


def timing(lang, code, suite, tid):
    """(build seconds, run seconds over all hidden tests) of a final program; None if it fails."""
    d = tempfile.mkdtemp(prefix="final_")
    try:
        if lang == "python":
            p = os.path.join(d, "p.py")
            open(p, "w", encoding="utf-8", newline="\n").write(code)
            shutil.copy(os.path.join(HERE, "pylib.py"), os.path.join(d, "pylib.py"))
            build, cmd = 0.0, [sys.executable, p]
        elif lang == "rust":
            p = os.path.join(d, "p.rs")
            exe = os.path.join(d, "p.exe")
            open(p, "w", encoding="utf-8", newline="\n").write(code)
            t = time.perf_counter()
            r = subprocess.run([RUSTC, "-O", "-o", exe, p], capture_output=True)
            build = time.perf_counter() - t
            if r.returncode != 0:
                return None
            cmd = [exe]
        else:
            p = os.path.join(d, "p.deem")
            open(p, "w", encoding="utf-8", newline="\n").write(code)
            t = time.perf_counter()
            r = subprocess.run([Deem, "check", p], capture_output=True)
            build = time.perf_counter() - t
            if r.returncode != 0:
                return None
            cmd = [Deem, "run", "--jit", p]
        run = 0.0
        for inp in SUITES[suite][tid]["inputs"]:
            t = time.perf_counter()
            subprocess.run(cmd, input=inp + "\n", capture_output=True, text=True, timeout=60, cwd=d)
            run += time.perf_counter() - t
        return build, run
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--durations", required=True)
    ap.add_argument("--no-timing", action="store_true")
    a = ap.parse_args()
    dur = json.load(open(a.durations))
    rows = []
    for m in MODELS:
        for s in ("40", "fresh", "indep"):
            for arm, lang, suf in ARMS:
                f = legacy.rp(os.path.join(RES, f"developer_{s}_final_{m}{suf}_batch_{lang}.json"))
                if not os.path.exists(f):
                    print("missing", os.path.basename(f))
                    continue
                d = json.load(open(f, encoding="utf-8"))
                rs = d["results"]
                n = len(rs)
                row = {
                    "model": m, "suite": s, "arm": arm, "tasks": n,
                    "first_try": sum(1 for r in rs if r["success"] and r["attempts"] == 1),
                    "solved": sum(1 for r in rs if r["success"]),
                    "mean_attempts": round(statistics.mean(r["attempts"] for r in rs), 2),
                    "first_attempt_code_tokens": sum(ntok(r["codes"][0]) for r in rs if r["codes"]),
                    "output_tokens_all_attempts": d["summary"]["completion_tokens_est"],
                    "input_tokens_est": d["summary"]["prompt_tokens_est"],
                    "model_seconds_round1": round(dur.get(f"{m}_{s}_{arm}", 0) / 1000, 1),
                }
                if not a.no_timing:
                    bt, rt, k = 0.0, 0.0, 0
                    for r in rs:
                        if r["success"]:
                            x = timing(lang, r["codes"][-1], s, r["task"])
                            if x:
                                bt += x[0]
                                rt += x[1]
                                k += 1
                    row.update({"build_seconds_total": round(bt, 2), "run_seconds_total": round(rt, 2), "timed_programs": k})
                rows.append(row)
                print(m, s, arm, row["first_try"], row["solved"], row["first_attempt_code_tokens"], flush=True)
    json.dump(rows, open(os.path.join(RES, "final_run.json"), "w"), indent=1)
    write_md(rows)


def pct(x, base):
    return f"{(x / base - 1) * 100:+.0f}%" if base else "—"


def write_md(rows):
    by = {(r["model"], r["suite"], r["arm"]): r for r in rows}
    L = ["# Final comparative run (Haiku, Sonnet, Opus)", "",
         "Protocol: closed book (the model reads one file with the language rules and all task statements), hidden tests, up to 3 attempts with the error shown; the same statements, tests and feedback for every arm. "
         "One run per cell. Token counts: o200k tokenizer. Model time: wall time of the first round (all tasks of the suite in one answer).", "",
         "Arms: **Deem** (step 9 prompt: language + library + style rules, 1466 tokens); **Python** / **Rust** (one-line system text); "
         "**+ style** (the same brevity rules as Deem); **Python + library + style** (pylib.py with the same functions as the Deem library, the same examples and style rules).", ""]
    for s, title in (("40", "Suite 40 (dev/test halves)"), ("fresh", "Held-out suite (20, written after the library catalog)"), ("indep", "Independent suite (20 Rosetta Code tasks by a fixed rule)")):
        L += [f"## {title}", "", "| model | arm | first try | solved | code tokens, 1st attempt | vs Python | output tokens, all attempts | input tokens | model time, s | build, s | run, s |", "|---|---|---|---|---|---|---|---|---|---|---|"]
        for m in MODELS:
            base = by.get((m, s, "python"))
            for arm, _, _ in ARMS:
                r = by.get((m, s, arm))
                if not r:
                    continue
                L.append(f"| {m} | {ARM_NAMES[arm]} | {r['first_try']}/{r['tasks']} | {r['solved']}/{r['tasks']} | {r['first_attempt_code_tokens']} | {pct(r['first_attempt_code_tokens'], base['first_attempt_code_tokens']) if base else '—'} | "
                         f"{r['output_tokens_all_attempts']} | {r['input_tokens_est']} | {r['model_seconds_round1']} | {r.get('build_seconds_total', '—')} | {r.get('run_seconds_total', '—')} |")
        L.append("")
    # totals over the three suites
    L += ["## All three suites together (80 tasks per model)", "", "| model | arm | first try | solved | code tokens, 1st attempt | vs Python | vs best Python | model time, s |", "|---|---|---|---|---|---|---|---|"]
    for m in MODELS:
        tot = {}
        for arm, _, _ in ARMS:
            rs = [by[(m, s, arm)] for s in ("40", "fresh", "indep") if (m, s, arm) in by]
            if len(rs) == 3:
                tot[arm] = {k: sum(r[k] for r in rs) for k in ("first_try", "solved", "tasks", "first_attempt_code_tokens", "model_seconds_round1")}
        if "python" not in tot:
            continue
        best_py = min((tot[a]["first_attempt_code_tokens"] for a in ("python", "pystyle", "pymax") if a in tot))
        for arm, _, _ in ARMS:
            if arm in tot:
                t = tot[arm]
                L.append(f"| {m} | {ARM_NAMES[arm]} | {t['first_try']}/{t['tasks']} | {t['solved']}/{t['tasks']} | {t['first_attempt_code_tokens']} | {pct(t['first_attempt_code_tokens'], tot['python']['first_attempt_code_tokens'])} | {pct(t['first_attempt_code_tokens'], best_py)} | {round(t['model_seconds_round1'], 1)} |")
    L += ["", "Build: rustc -O per program, `deem check` for Deem, none for Python. Run: all hidden tests of the solved programs, `deem run --jit` (includes Deem compile), the Rust executable, CPython 3.12 — process start included; the machine was under antivirus load, so compare within a row group, not across runs."]
    open(os.path.join(RES, "final_run.md"), "w", encoding="utf-8").write("\n".join(L) + "\n")
    print("wrote", os.path.join(RES, "final_run.md"))


if __name__ == "__main__":
    main()
