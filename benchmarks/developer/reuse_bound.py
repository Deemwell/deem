"""B10: upper bound of 'self-learning': which share of tasks is solved by reusing an already verified
program of a DIFFERENT task (leave-one-task-out), with literal substitution, checked on the task's tests.

  py -3.12 benchmarks/developer/reuse_bound.py [--k 10] [--workers 8]
Output: lab/runs/b10/result.json
"""
import legacy
import glob, json, os, re, subprocess, sys, itertools, argparse, threading
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
OUT = os.path.join(ROOT, "lab", "runs", "b10")
BIN = os.path.join(OUT, "deem.exe")
sys.path.insert(0, HERE)
ap = argparse.ArgumentParser()
ap.add_argument("--k", type=int, default=10)
ap.add_argument("--workers", type=int, default=8)
ap.add_argument("--cap", type=int, default=12)
ap.add_argument("--pure_scan", type=int, default=100)
A = ap.parse_args()
_argv, sys.argv = sys.argv, ["x"]
import tasks40, tasks_fresh, tasks_indep  # noqa
sys.argv = _argv
TASKS = {}
for suite, mod in (("40", tasks40), ("fresh", tasks_fresh), ("indep", tasks_indep)):
    for t in mod.T:
        TASKS[(suite, t["id"])] = t
SCH = {(s["suite"], s["id"]): s for s in json.load(open(os.path.join(ROOT, "lab/runs/0a/schemes.json"), encoding="utf-8"))}


def norm(s):
    return s.replace("\r\n", "\n").replace("'", '"').strip()


def tests_of(t):
    outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
    return [(i + "\n", o) for i, o in zip(t["inputs"], outs)]


# ---- corpus: verified Deem programs (sonnet/opus final + step1 arms; haiku excluded)
files = []
R = os.path.join(ROOT, "benchmarks/results")
for suite in ("40", "fresh", "indep"):
    files += legacy.rglob(os.path.join(R, f"developer_{suite}_final_sonnet_batch_deem.json"))
    files += legacy.rglob(os.path.join(R, f"developer_{suite}_final_opus_batch_deem.json"))
    files += legacy.rglob(os.path.join(R, f"developer_{suite}_step1_*_batch_deem.json"))
files += legacy.rglob(os.path.join(R, "developer_40_sonnet_batch_deem_step1.json"))
corpus = {}
for f in sorted(set(files)):
    d = json.load(open(f, encoding="utf-8"))
    suite = d.get("suite", "40")
    for r in d["results"]:
        if r.get("success") and r.get("codes"):
            corpus.setdefault((suite, r["task"]), set()).add(r["codes"][-1].strip() + "\n")
print("files", len(set(files)), "tasks with programs", len(corpus), "programs", sum(len(v) for v in corpus.values()), flush=True)

LIT = re.compile(r'"(?:[^"\\]|\\.)*"|\b\d+\b')


def prog_lits(code):
    return [(m.start(), m.end(), m.group()) for m in LIT.finditer(code)]


def stmt_lits(st):
    strs = set()
    for m in re.finditer(r"'([^']{1,40})'|\"([^\"]{1,40})\"|`([^`]{1,40})`", st):
        strs.add(next(g for g in m.groups() if g is not None))
    nums = set(re.findall(r"\b\d+\b", st))
    return strs, nums


def variants(code, st):
    strs, nums = stmt_lits(st)
    lits = prog_lits(code)
    opts = []
    for s, e, txt in lits:
        if txt.startswith('"'):
            opts.append([('"' + x.replace("\\", "\\\\").replace('"', '\\"') + '"') for x in strs if '"' + x + '"' != txt])
        else:
            opts.append([x for x in nums if x != txt])
    out = [code]
    idx = [i for i, o in enumerate(opts) if o]
    for n in (1, 2):
        for comb in itertools.combinations(idx, n):
            for rep in itertools.product(*[opts[i] for i in comb]):
                c, off = code, 0
                for i, r in zip(comb, rep):
                    s, e, _ = lits[i]
                    c = c[:s + off] + r + c[e + off:]
                    off += len(r) - (e - s)
                out.append(c)
                if len(out) >= A.cap:
                    return out
    return out


TESTS = {k: tests_of(t) for k, t in TASKS.items()}
cache = {}


def run_one(code, key):
    ck = (code, key)
    if ck in cache:
        return cache[ck]
    ok = True
    d = os.path.join(OUT, "tmp")
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, f"p{threading.get_ident()}.deem")
    open(p, "w", encoding="utf-8", newline="\n").write(code)
    for stdin, exp in TESTS[key]:
        try:
            r = subprocess.run([BIN, "run", "--jit", "--untrusted", "--allow=input", "--timeout=10", p], capture_output=True, text=True, timeout=30, input=stdin)
        except Exception:
            ok = False
            break
        if r.returncode != 0 or norm(r.stdout) != norm(exp):
            ok = False
            break
    cache[ck] = ok
    return ok


def words(s):
    return set(re.findall(r"[a-z]+", s.lower()))


def jac(a, b):
    return len(a & b) / max(1, len(a | b))


def score(tk, ok_):
    a, b = SCH.get(tk, {}), SCH.get(ok_, {})
    return ((a.get("scheme") == b.get("scheme")) * 2.0 + jac(words(a.get("params", "")), words(b.get("params", "")))
            + jac(words(TASKS[tk]["statement"]), words(TASKS[ok_]["statement"])) + 0.3 * (a.get("cat") == b.get("cat")))


plist = [(k, c) for k, v in corpus.items() for c in sorted(v)]


def solve(tk):
    others = [(ok_, c) for ok_, c in plist if ok_ != tk]
    st = TASKS[tk]["statement"]
    res = {"task": tk[1], "suite": tk[0], "scheme": SCH.get(tk, {}).get("scheme"), "split": TASKS[tk]["split"]}
    ranked = sorted(others, key=lambda x: -score(tk, x[0]))
    order = []
    for ok_, c in ranked:
        if ok_ not in order:
            order.append(ok_)
    rank_of = {t: i + 1 for i, t in enumerate(order)}
    res["pure_any"], res["pure_rank"], res["pure_src"] = False, None, None
    for ok_, c in ranked[:A.pure_scan]:
        if run_one(c, tk):
            res.update(pure_any=True, pure_rank=rank_of[ok_], pure_src=ok_[1])
            break
    res["sub_any"], res["sub_rank"], res["sub_src"] = False, None, None
    for nt in order[:A.k]:
        hit = False
        for c in [c for ok_, c in ranked if ok_ == nt]:
            for v in variants(c, st):
                if run_one(v, tk):
                    res.update(sub_any=True, sub_rank=rank_of[nt], sub_src=nt[1], sub_prog=v, changed=(v != c))
                    hit = True
                    break
            if hit:
                break
        if hit:
            break
    print(tk, res["pure_any"], res["pure_rank"], res["sub_any"], res["sub_rank"], res["sub_src"], flush=True)
    return res


with ThreadPoolExecutor(A.workers) as ex:
    results = list(ex.map(solve, [k for k in TASKS if k in corpus]))
n = len(results)
M = {"n_tasks": n, "programs": len(plist)}
M["pure_any"] = sum(r["pure_any"] for r in results)
for K in (1, 3, 5, 10):
    M[f"pure_top{K}"] = sum(1 for r in results if r["pure_rank"] and r["pure_rank"] <= K)
    M[f"sub_top{K}"] = sum(1 for r in results if r["sub_rank"] and r["sub_rank"] <= K)
M["sub_any"] = sum(r["sub_any"] for r in results)
M["sub_changed"] = sum(1 for r in results if r["sub_any"] and r.get("changed"))
M["by_scheme"] = {}
for r in results:
    b = M["by_scheme"].setdefault(r["scheme"], [0, 0, 0])
    b[0] += 1
    b[1] += r["pure_any"]
    b[2] += r["sub_any"]
M["by_split"] = {s: [sum(1 for r in results if r["split"] == s), sum(r["sub_any"] for r in results if r["split"] == s)] for s in ("dev", "test")}
json.dump({"metrics": M, "results": results}, open(os.path.join(OUT, "result.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)
print(json.dumps(M, ensure_ascii=False))
