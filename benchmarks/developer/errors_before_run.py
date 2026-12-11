"""Goal 11: how many typical bugs does each language catch BEFORE the program runs?

No model runs. Take the programs Sonnet solved in the final run (suite 40, plain groups deem/python/rust), inject
typical bugs one at a time (mutants) and classify each mutant:
  before   - rejected by the compiler / checker (deem check, rustc, python py_compile)
  runtime  - starts but stops with an error on a hidden test
  silent   - runs and prints a wrong answer (the worst case)
  same     - still passes every test (equivalent mutant, excluded from the shares)
Mutations (seeded, same rules for every language):
  typo     - one use of an identifier gets an extra letter
  swapvar  - one use of an identifier is replaced by another identifier of the program
  strlit   - one integer literal becomes a string literal ("1" instead of 1)
  droparg  - one argument of a call with >= 2 arguments is removed

  py -3.12 benchmarks/developer/errors_before_run.py [--per 6] [--seed 1]
Result: benchmarks/results/errors_before_run.json
"""
import legacy
import argparse, json, os, random, re, subprocess, sys, tempfile
from collections import Counter, defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
_argv, sys.argv = sys.argv, ["x"]
import llm_bench as lb  # noqa: E402
sys.argv = _argv
from tasks40 import T  # noqa: E402

TASKS = {t["id"]: t for t in T}
KW = {
    "python": set("False None True and as assert break class continue def del elif else except finally for from global if import in is "
                  "lambda nonlocal not or pass raise return try while with yield print input int str len range map list sorted sum min max "
                  "split join self".split()),
    "rust": set("as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self "
                "static struct super trait true type unsafe use where while std io Vec String println print main i64 usize u64 i32 f64 "
                "collections HashMap BTreeMap unwrap stdin read_line new push len iter collect map".split()),
    "deem": set("line nums ws if else while for in true false".split()),
}


def tests_of(t):
    outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
    return [(i + "\n", o) for i, o in zip(t["inputs"], outs)]


def strip_strings(code):
    """Spans of string literals and comments, so mutations never touch them."""
    spans = []
    for m in re.finditer(r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|//[^\n]*|#[^\n]*', code):
        spans.append((m.start(), m.end()))
    return spans


def inside(pos, spans):
    return any(a <= pos < b for a, b in spans)


def mutants(code, lang, rng, per):
    spans = strip_strings(code) if lang != "rust" else [(m.start(), m.end()) for m in re.finditer(r'"(?:\\.|[^"\\])*"|//[^\n]*', code)]
    if lang == "deem":  # in Deem '#' is not a comment and "'" is rare: keep only double-quoted strings and // comments
        spans = [(m.start(), m.end()) for m in re.finditer(r'"(?:\\.|[^"\\])*"|//[^\n]*', code)]
    ids = [m for m in re.finditer(r"\b[A-Za-z_][A-Za-z_0-9]*\b", code) if not inside(m.start(), spans) and m.group() not in KW[lang]]
    names = sorted({m.group() for m in ids})
    out = []
    # typo / swapvar: pick uses that are not the first occurrence (the first is usually the definition)
    first = {}
    for m in ids:
        first.setdefault(m.group(), m.start())
    uses = [m for m in ids if first[m.group()] != m.start()]
    for kind in ("typo", "swapvar", "strlit", "droparg"):
        cands = []
        if kind == "typo":
            cands = [(m.start(), m.end(), m.group() + "q") for m in uses]
        elif kind == "swapvar":
            for m in uses:
                others = [n for n in names if n != m.group()]
                if others:
                    cands.append((m.start(), m.end(), rng.choice(others)))
        elif kind == "strlit":
            cands = [(m.start(), m.end(), f'"{m.group()}"') for m in re.finditer(r"(?<![\w.])\d+(?![\w.])", code) if not inside(m.start(), spans)]
        elif kind == "droparg":
            for m in re.finditer(r"\b[A-Za-z_]\w*\(([^()]*,[^()]*)\)", code):
                if inside(m.start(), spans):
                    continue
                args = m.group(1)
                parts = args.split(",")
                k = rng.randrange(len(parts))
                new = ",".join(p for i, p in enumerate(parts) if i != k)
                a = m.start(1)
                cands.append((a, a + len(args), new))
        rng.shuffle(cands)
        for a, b, rep in cands[:per]:
            mut = code[:a] + rep + code[b:]
            if mut != code:
                out.append((kind, mut))
    return out


def classify(lang, code, tests, d):
    if lang == "python":
        p = os.path.join(d, "prog.py")
        open(p, "w", encoding="utf-8", newline="\n").write(code)
        r = subprocess.run([sys.executable, "-m", "py_compile", p], capture_output=True, text=True)
        if r.returncode != 0:
            return "before"
    cmd, err = lb.build(lang, code, d, "human")
    if err:
        return "before"
    e = lb.test_all(cmd, d, tests)
    if e is None:
        return "same"
    return "silent" if ("The program printed" in e or "ran but printed" in e) else "runtime"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--per", type=int, default=4, help="mutants per kind per program")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--langs", default="deem,python,rust")
    ap.add_argument("--dump", default="", help="directory: save the silent-wrong mutants (for analysis)")
    ap.add_argument("--out", default="errors_before_run.json")
    a = ap.parse_args()
    rng = random.Random(a.seed)
    rows = []
    stats = defaultdict(Counter)
    kinds = defaultdict(Counter)
    for lang in ["deem" if x == "aix" else x for x in a.langs.split(",")]:
        f = legacy.rp(os.path.join(ROOT, "benchmarks", "results", f"developer_40_final_sonnet_batch_{lang}.json"))
        res = json.load(open(f, encoding="utf-8"))["results"]
        for r in res:
            if not r.get("success") or r["task"] not in TASKS:
                continue
            code = r["codes"][-1]
            tests = tests_of(TASKS[r["task"]])
            d = tempfile.mkdtemp(prefix="ebr_")
            for kind, mut in mutants(code, lang, rng, a.per):
                v = classify(lang, mut, tests, d)
                stats[lang][v] += 1
                kinds[(lang, kind)][v] += 1
                rows.append({"lang": lang, "task": r["task"], "kind": kind, "verdict": v})
                if a.dump and v == "silent":
                    os.makedirs(a.dump, exist_ok=True)
                    n = len(os.listdir(a.dump))
                    open(os.path.join(a.dump, f"{lang}_{r['task']}_{kind}_{n}.mut"), "w", encoding="utf-8", newline="\n").write(mut)
                    open(os.path.join(a.dump, f"{lang}_{r['task']}_{kind}_{n}.orig"), "w", encoding="utf-8", newline="\n").write(code)
            print(lang, r["task"], dict(stats[lang]), flush=True)
    summ = {}
    for lang, c in stats.items():
        bugs = c["before"] + c["runtime"] + c["silent"]
        summ[lang] = {"mutants": sum(c.values()), "bugs": bugs, "equivalent": c["same"],
                      "before_run": round(c["before"] / bugs * 100, 1) if bugs else None,
                      "runtime": round(c["runtime"] / bugs * 100, 1) if bugs else None,
                      "silent_wrong": round(c["silent"] / bugs * 100, 1) if bugs else None}
    by_kind = {f"{l}:{k}": dict(c) for (l, k), c in kinds.items()}
    print(json.dumps(summ, ensure_ascii=False, indent=1))
    json.dump({"summary": summ, "by_kind": by_kind, "rows": rows}, open(os.path.join(ROOT, "benchmarks", "results", a.out), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
