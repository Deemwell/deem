"""Deem benchmark runner.

usage:  py -3.12 benchmarks/run.py [execution|steady|generation|all] [--repeat N] [--only task,task] [--scale small|large --no-build  (steady only)]

execution  — Benchmark B: run time, peak RAM, CPU utilisation, compile time,
             cold vs warm start for Python / Deem (-O0, -O2, JIT, AOT) / Rust.
steady     — fair comparison with Rust: every task at small (original) and large inputs
             (Rust >= ~200 ms), variants Python / Deem JIT / Deem prebuilt AOT / Deem prebuilt LLVM / Rust;
             large inputs are generated deterministically into benchmarks/execution/large/.
             Writes benchmarks/results/steady.json + steady.md. Deem build times are reported separately.
generation — Benchmark A: tokens and characters of equivalent programs
             (see benchmarks/generation/count_tokens.py).

All results are written as JSON (machine readable) + Markdown + SVG to benchmarks/results/.
Every variant's output is compared with the Python reference; mismatches are reported.
"""
import ctypes
import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import time
from ctypes import wintypes

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "benchmarks")
TASKS = os.path.join(BENCH, "execution", "tasks")
BIN = os.path.join(BENCH, "execution", "bin")
RESULTS = os.path.join(BENCH, "results")
Deem = os.environ.get("DEEM_BIN") or os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")
PY = sys.executable

ORDER = ["fib", "sort", "matmul", "primes", "json", "array", "file", "strings", "montecarlo", "parallel"]
TITLES = {
    "fib": "Fibonacci (recursive, n=32)",
    "sort": "Sorting 300k ints (builtin sort)",
    "matmul": "Matrix multiplication 120x120 (loops)",
    "primes": "Primes < 3M (sieve)",
    "json": "JSON build+parse 30k objects",
    "array": "Array processing 2M (filter/map/sum)",
    "file": "File processing 200k lines",
    "string": "String processing",
    "strings": "String processing (split/upper/count)",
    "montecarlo": "Monte Carlo pi, 5M samples",
    "parallel": "Parallel data processing (1000 x 20k)",
}


class PMC(ctypes.Structure):
    _fields_ = [
        ("cb", wintypes.DWORD),
        ("PageFaultCount", wintypes.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
    ]


def measure(cmd, cwd):
    """Run cmd; return (wall_s, cpu_s, peak_rss_mb, stdout, returncode)."""
    t0 = time.perf_counter()
    p = subprocess.Popen(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    out, err = p.communicate()
    wall = time.perf_counter() - t0
    cpu = rss = None
    if os.name == "nt":
        h = int(p._handle)
        pmc = PMC()
        pmc.cb = ctypes.sizeof(PMC)
        if ctypes.windll.psapi.GetProcessMemoryInfo(h, ctypes.byref(pmc), pmc.cb):
            rss = pmc.PeakWorkingSetSize / 2**20
        c, e, k, u = (wintypes.FILETIME() for _ in range(4))
        if ctypes.windll.kernel32.GetProcessTimes(h, ctypes.byref(c), ctypes.byref(e), ctypes.byref(k), ctypes.byref(u)):
            ft = lambda f: (f.dwHighDateTime << 32 | f.dwLowDateTime) / 1e7
            cpu = ft(k) + ft(u)
    return wall, cpu, rss, out.decode("utf-8", "replace").replace("\r\n", "\n"), p.returncode, err.decode("utf-8", "replace")


def variants(task, tasks_dir=TASKS, bin_dir=BIN):
    d = os.path.join(tasks_dir, task)
    deem = os.path.join(d, "prog.deem")
    v = [("Python 3.12", [PY, os.path.join(d, "prog.py")])]
    v.append(("Deem interp -O0", [Deem, "run", "-O0", deem]))
    v.append(("Deem interp -O2", [Deem, "run", "-O2", deem]))
    if task == "parallel":
        v.append(("Deem interp -O2 --no-par", [Deem, "run", "-O2", "--no-par", deem]))
    v.append(("Deem JIT", [Deem, "run", "--jit", deem]))
    exe = os.path.join(bin_dir, f"{task}_deem.exe")
    if os.path.exists(exe):
        v.append(("Deem AOT", [exe]))
    llvm = os.path.join(bin_dir, f"{task}_deem_llvm.exe")
    if os.path.exists(llvm):
        v.append(("Deem LLVM", [llvm]))
    rs = os.path.join(bin_dir, f"{task}.exe")
    if os.path.exists(rs):
        v.append(("Rust (rustc -O)", [rs]))
    return v


def prepare(tasks, tasks_dir=TASKS, bin_dir=BIN, jit_info=True):
    """Compile Rust references and Deem AOT executables; record compile times."""
    os.makedirs(bin_dir, exist_ok=True)
    ct = {}
    for t in tasks:
        d = os.path.join(tasks_dir, t)
        ct[t] = {}
        rs = os.path.join(d, "prog.rs")
        if os.path.exists(rs) and shutil.which("rustc"):
            t0 = time.perf_counter()
            r = subprocess.run(["rustc", "-O", "-o", os.path.join(bin_dir, f"{t}.exe"), rs], capture_output=True)
            ct[t]["rust_compile_s"] = round(time.perf_counter() - t0, 3) if r.returncode == 0 else None
        t0 = time.perf_counter()
        r = subprocess.run([Deem, "build", os.path.join(d, "prog.deem"), "-o", os.path.join(bin_dir, f"{t}_deem.exe")], capture_output=True, text=True)
        ct[t]["deem_aot_build_s"] = round(time.perf_counter() - t0, 3) if r.returncode == 0 else None
        if r.returncode != 0:
            ct[t]["deem_aot_note"] = "not in native subset (uses arrays/strings/maps)"
            p = os.path.join(bin_dir, f"{t}_deem.exe")
            if os.path.exists(p):
                os.remove(p)
        # the LLVM path: the program as Rust source compiled by rustc -O (same native subset)
        t0 = time.perf_counter()
        r = subprocess.run([Deem, "build", "--llvm", os.path.join(d, "prog.deem"), "-o", os.path.join(bin_dir, f"{t}_deem_llvm.exe")], capture_output=True, text=True)
        ct[t]["deem_llvm_build_s"] = round(time.perf_counter() - t0, 3) if r.returncode == 0 else None
        if r.returncode != 0:
            p = os.path.join(bin_dir, f"{t}_deem_llvm.exe")
            if os.path.exists(p):
                os.remove(p)
        if not jit_info:
            continue
        r = subprocess.run([Deem, "run", "--time", "--jit", os.path.join(d, "prog.deem")], capture_output=True, text=True, cwd=d)
        m = re.search(r"compile ([\d.]+) ms", r.stderr)
        ct[t]["deem_compile_ms"] = float(m.group(1)) if m else None
        m = re.search(r"jit: (\d+) of (\d+) functions native \(([\d.]+) ms\)", r.stderr)
        if m:
            ct[t]["deem_jit_native_funcs"] = f"{m.group(1)}/{m.group(2)}"
            ct[t]["deem_jit_ms"] = float(m.group(3))
    return ct


def run_execution(tasks, repeat):
    ct = prepare(tasks)
    results = []
    for t in tasks:
        d = os.path.join(TASKS, t)
        ref = None
        for name, cmd in variants(t):
            cold = measure(cmd, d)
            if ref is None:
                ref = cold[3]
            runs = [measure(cmd, d) for _ in range(repeat)]
            walls = [r[0] for r in runs]
            med = statistics.median(walls)
            cpu = statistics.median([r[1] for r in runs if r[1] is not None]) if runs[0][1] is not None else None
            rss = max(r[2] for r in runs if r[2] is not None) if runs[0][2] is not None else None
            ok = all(r[3] == ref and r[4] == 0 for r in runs + [cold])
            rec = {
                "task": t,
                "variant": name,
                "wall_median_s": round(med, 4),
                "wall_min_s": round(min(walls), 4),
                "cold_start_s": round(cold[0], 4),
                "cpu_s": round(cpu, 4) if cpu is not None else None,
                "cpu_utilisation": round(cpu / med, 2) if cpu else None,
                "peak_rss_mb": round(rss, 1) if rss else None,
                "output_matches_python": ok,
            }
            if not ok:
                rec["output_sample"] = runs[0][3][:200]
                rec["stderr_sample"] = runs[0][5][:300]
            results.append(rec)
            print(f"{t:<11} {name:<26} {med:8.3f}s  cpu={rec['cpu_utilisation']}  rss={rec['peak_rss_mb']}MB  {'ok' if ok else 'MISMATCH'}", flush=True)
        for f in os.listdir(d):
            if f.endswith(".tmp"):
                os.remove(os.path.join(d, f))
    env = {
        "date": time.strftime("%Y-%m-%d %H:%M"),
        "os": platform.platform(),
        "cpu": platform.processor(),
        "logical_cpus": os.cpu_count(),
        "python": platform.python_version(),
        "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout.strip() if shutil.which("rustc") else None,
        "deem": subprocess.run([Deem, "version"], capture_output=True, text=True).stdout.strip(),
        "repeat": repeat,
        "method": "median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set",
    }
    os.makedirs(RESULTS, exist_ok=True)
    data = {"env": env, "compile": ct, "results": results}
    with open(os.path.join(RESULTS, "execution.json"), "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)
    write_execution_report(data)


def write_execution_report(data):
    res = data["results"]
    tasks = [t for t in ORDER if any(r["task"] == t for r in res)]
    vnames = []
    for r in res:
        if r["variant"] not in vnames:
            vnames.append(r["variant"])
    lines = ["# Benchmark B — Execution performance", "", f"Environment: {data['env']['os']}, {data['env']['logical_cpus']} logical CPUs, Python {data['env']['python']}, {data['env']['rustc']}, {data['env']['deem']}.", f"Method: {data['env']['method']} (N={data['env']['repeat']}).", "", "Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).", ""]
    lines.append("| task | " + " | ".join(vnames) + " |")
    lines.append("|---|" + "---|" * len(vnames))
    for t in tasks:
        row = [TITLES.get(t, t)]
        py = next((r for r in res if r["task"] == t and r["variant"].startswith("Python")), None)
        for v in vnames:
            r = next((r for r in res if r["task"] == t and r["variant"] == v), None)
            if r is None:
                row.append("—")
                continue
            sp = py["wall_median_s"] / r["wall_median_s"] if py else 0
            cell = f"{r['wall_median_s']:.3f} ({sp:.2f}x)"
            if not r["output_matches_python"]:
                cell += " ⚠ wrong output"
            row.append(cell)
        lines.append("| " + " | ".join(row) + " |")
    lines += ["", "Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):", ""]
    lines.append("| task | " + " | ".join(vnames) + " |")
    lines.append("|---|" + "---|" * len(vnames))
    for t in tasks:
        row = [t]
        for v in vnames:
            r = next((r for r in res if r["task"] == t and r["variant"] == v), None)
            row.append("—" if r is None else f"{r['peak_rss_mb']} / {r['cpu_utilisation']}")
        lines.append("| " + " | ".join(row) + " |")
    lines += ["", "Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:", ""]
    lines.append("| task | " + " | ".join(vnames) + " |")
    lines.append("|---|" + "---|" * len(vnames))
    for t in tasks:
        row = [t]
        for v in vnames:
            r = next((r for r in res if r["task"] == t and r["variant"] == v), None)
            row.append("—" if r is None else f"{r['cold_start_s']:.3f}")
        lines.append("| " + " | ".join(row) + " |")
    lines += ["", "Compilation:", "", "| task | Deem compile (ms) | Deem JIT codegen (ms) | native funcs | Deem AOT build (s) | Deem LLVM build (s) | rustc -O (s) |", "|---|---|---|---|---|---|---|"]
    for t in tasks:
        c = data["compile"].get(t, {})
        lines.append(f"| {t} | {c.get('deem_compile_ms')} | {c.get('deem_jit_ms', '—')} | {c.get('deem_jit_native_funcs', '—')} | {c.get('deem_aot_build_s') or '— (' + c.get('deem_aot_note', '') + ')'} | {c.get('deem_llvm_build_s') or '—'} | {c.get('rust_compile_s')} |")
    lines += ["", "C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).", ""]
    with open(os.path.join(RESULTS, "execution.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    write_svg(res, tasks, vnames)
    print("wrote", os.path.join(RESULTS, "execution.md"))


def write_svg(res, tasks, vnames):
    """Grouped bar chart of speed-up vs Python (log scale)."""
    import math
    colors = ["#7f7f7f", "#c6dbef", "#6baed6", "#9ecae1", "#2171b5", "#08306b", "#e6550d"]
    W, H, left, top, bottom = 980, 460, 70, 40, 120
    gw = (W - left - 20) / len(tasks)
    bw = gw / (len(vnames) + 1)
    lo, hi = math.log10(0.05), math.log10(500)
    y = lambda v: top + (H - top - bottom) * (1 - (math.log10(max(min(v, 500), 0.05)) - lo) / (hi - lo))
    s = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" font-family="sans-serif" font-size="11">', f'<text x="{left}" y="20" font-size="14">Speed-up vs Python (log scale, higher is better)</text>']
    for v in [0.1, 1, 10, 100]:
        yy = y(v)
        s.append(f'<line x1="{left}" x2="{W-20}" y1="{yy:.1f}" y2="{yy:.1f}" stroke="#ddd"/><text x="{left-8}" y="{yy+4:.1f}" text-anchor="end">{v}x</text>')
    for ti, t in enumerate(tasks):
        py = next(r for r in res if r["task"] == t and r["variant"].startswith("Python"))
        for vi, v in enumerate(vnames):
            r = next((r for r in res if r["task"] == t and r["variant"] == v), None)
            if not r:
                continue
            sp = py["wall_median_s"] / r["wall_median_s"]
            x = left + ti * gw + (vi + 0.5) * bw
            y0, y1 = y(1), y(sp)
            s.append(f'<rect x="{x:.1f}" y="{min(y0,y1):.1f}" width="{bw*0.9:.1f}" height="{abs(y1-y0):.1f}" fill="{colors[vi % len(colors)]}"><title>{t} {v}: {sp:.2f}x</title></rect>')
        s.append(f'<text x="{left + ti*gw + gw/2:.1f}" y="{H-bottom+16}" text-anchor="middle">{t}</text>')
    for vi, v in enumerate(vnames):
        s.append(f'<rect x="{left + vi*130}" y="{H-60}" width="12" height="12" fill="{colors[vi % len(colors)]}"/><text x="{left + vi*130 + 16}" y="{H-50}">{v}</text>')
    s.append("</svg>")
    with open(os.path.join(RESULTS, "execution.svg"), "w", encoding="utf-8") as f:
        f.write("\n".join(s))


# ---- steady: fair comparison (prebuilt binaries, small and large inputs) ----
LARGE = os.path.join(BENCH, "execution", "large")
LARGE_BIN = os.path.join(LARGE, "bin")
# regex -> replacement, applied to prog.deem / prog.py / prog.rs of the task (every pattern must match in each file that has it)
SCALES = {
    "fib": [(r"fib\(32\)", "fib(40)")],
    "sort": [(r"300000", "3000000")],
    "matmul": [(r"\b120", "400")],
    "primes": [(r"3000000", "60000000")],
    "json": [(r"30000", "600000")],
    "array": [(r"2000000", "40000000")],
    "file": [(r"200000", "4000000")],
    "strings": [(r"200000", "4000000")],
    "montecarlo": [(r"5000000", "200000000")],
    "parallel": [(r"20000", "400000")],
}


def make_large(tasks):
    """Generate scaled copies of the task sources (deterministic: pure text substitution of the size constants)."""
    for t in tasks:
        os.makedirs(os.path.join(LARGE, t), exist_ok=True)
        for fn in ("prog.deem", "prog.py", "prog.rs"):
            src = os.path.join(TASKS, t, fn)
            if not os.path.exists(src):
                continue
            with open(src, encoding="utf-8", newline="") as f:
                txt = f.read()
            for pat, rep in SCALES[t]:
                txt, n = re.subn(pat, rep, txt)
                if n == 0:
                    sys.exit(f"scale pattern {pat!r} not found in {src}")
            with open(os.path.join(LARGE, t, fn), "w", encoding="utf-8", newline="") as f:
                f.write(txt)


def steady_variants(task, tasks_dir, bin_dir):
    keep = ("Python 3.12", "Deem JIT", "Deem AOT", "Deem LLVM", "Rust (rustc -O)")
    return [v for v in variants(task, tasks_dir, bin_dir) if v[0] in keep]


def run_steady(tasks, repeat, only_scale=None, no_build=False):
    """only_scale / --no-build: re-measure one scale with existing binaries; results and build times are merged into steady.json."""
    make_large(tasks)
    scales = [x for x in (("small", TASKS, BIN), ("large", LARGE, LARGE_BIN)) if only_scale in (None, x[0])]
    prev = {}
    if only_scale or no_build:
        pj = os.path.join(RESULTS, "steady.json")
        if os.path.exists(pj):
            with open(pj, encoding="utf-8") as f:
                prev = json.load(f)
    build = dict(prev.get("build", {}))
    for sc, td, bd in scales:
        if no_build:
            continue
        print(f"-- building {sc} ({td})", flush=True)
        build[sc] = prepare(tasks, td, bd, jit_info=False)
    results = []
    for sc, td, bd in scales:
        for t in tasks:
            d = os.path.join(td, t)
            ref = None
            for name, cmd in steady_variants(t, td, bd):
                slow = name.startswith("Python") and sc == "large"
                n = 1 if slow else repeat  # large Python runs take minutes: one run, no cold run
                cold = None if slow else measure(cmd, d)
                runs = [measure(cmd, d) for _ in range(n)]
                if ref is None:
                    ref = runs[0][3]
                walls = [r[0] for r in runs]
                ok = all(r[3] == ref and r[4] == 0 for r in runs + ([cold] if cold else []))
                rec = {"scale": sc, "task": t, "variant": name, "wall_median_s": round(statistics.median(walls), 4),
                       "wall_min_s": round(min(walls), 4), "runs": n, "output_matches_python": ok}
                if not ok:
                    rec["output_sample"] = runs[0][3][:200]
                    rec["stderr_sample"] = runs[0][5][:300]
                results.append(rec)
                print(f"{sc:<6} {t:<11} {name:<18} {rec['wall_median_s']:8.3f}s  {'ok' if ok else 'MISMATCH'}", flush=True)
            for dd in (d,):
                for f in os.listdir(dd):
                    if f.endswith(".tmp"):
                        os.remove(os.path.join(dd, f))
    env = {"date": time.strftime("%Y-%m-%d %H:%M"), "os": platform.platform(), "logical_cpus": os.cpu_count(), "python": platform.python_version(),
           "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True).stdout.strip() if shutil.which("rustc") else None,
           "deem": subprocess.run([Deem, "version"], capture_output=True, text=True).stdout.strip(), "repeat": repeat,
           "method": "median of N runs after 1 cold run (large Python: 1 run); wall-clock incl. process start; Deem AOT/LLVM = prebuilt exe, Deem JIT = `deem run --jit` (compile+JIT every run)"}
    os.makedirs(RESULTS, exist_ok=True)
    kept = [r for r in prev.get("results", []) if r["scale"] not in [x[0] for x in scales]]
    data = {"env": env, "build": build, "results": kept + results}
    with open(os.path.join(RESULTS, "steady.json"), "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)
    write_steady_report(data, [t for t in ORDER if any(r['task'] == t for r in data['results'])])


def write_steady_report(data, tasks):
    res = data["results"]
    g = lambda sc, t, v: next((r for r in res if r["scale"] == sc and r["task"] == t and r["variant"] == v), None)
    vn = ["Python 3.12", "Deem JIT", "Deem AOT", "Deem LLVM", "Rust (rustc -O)"]
    lines = ["# Benchmark B - steady (fair comparison with Rust)", "", f"Environment: {data['env']['os']}, {data['env']['logical_cpus']} CPUs, {data['env']['rustc']}, {data['env']['deem']}.",
             f"Method: {data['env']['method']} (N={data['env']['repeat']}).", ""]
    for sc in ("small", "large"):
        lines += [f"## {sc} inputs - wall time, s (ratio to Rust in brackets)", "", "| task | " + " | ".join(vn) + " |", "|---|" + "---|" * len(vn)]
        for t in tasks:
            rs = g(sc, t, "Rust (rustc -O)")
            row = [t]
            for v in vn:
                r = g(sc, t, v)
                if r is None:
                    row.append("-")
                    continue
                c = f"{r['wall_median_s']:.3f}"
                if rs and v != "Rust (rustc -O)":
                    c += f" ({r['wall_median_s'] / rs['wall_median_s']:.2f}x)"
                if not r["output_matches_python"]:
                    c += " WRONG OUTPUT"
                row.append(c)
            lines.append("| " + " | ".join(row) + " |")
        lines.append("")
    lines += ["## Build times, s", "", "| task | scale | Deem AOT | Deem LLVM | rustc -O |", "|---|---|---|---|---|"]
    for sc in ("small", "large"):
        for t in tasks:
            c = data["build"][sc].get(t, {})
            lines.append(f"| {t} | {sc} | {c.get('deem_aot_build_s') or '-'} | {c.get('deem_llvm_build_s') or '-'} | {c.get('rust_compile_s') or '-'} |")
    with open(os.path.join(RESULTS, "steady.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print("wrote", os.path.join(RESULTS, "steady.md"))


def main():
    args = sys.argv[1:]
    suite = args[0] if args and not args[0].startswith("-") else "all"
    repeat = int(args[args.index("--repeat") + 1]) if "--repeat" in args else 5
    only = args[args.index("--only") + 1].split(",") if "--only" in args else ORDER
    if not os.path.exists(Deem):
        sys.exit(f"build Deem first: cargo build --release  ({Deem} not found)")
    if suite in ("generation", "all"):
        subprocess.run([PY, os.path.join(BENCH, "generation", "count_tokens.py")], check=False)
    if suite in ("execution", "all"):
        run_execution([t for t in ORDER if t in only], repeat)
    if suite == "steady":
        run_steady([t for t in ORDER if t in only], repeat, args[args.index("--scale") + 1] if "--scale" in args else None, "--no-build" in args)


if __name__ == "__main__":
    main()
