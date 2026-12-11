"""B7: parameter synthesis for schemes. The "model" names only the scheme (from lab/runs/0a/schemes.json,
mapped by hand below to a template with holes); the system enumerates the holes from the scheme-word vocabulary
(std/concepts.deem) and keeps the first candidate that matches the ONE example from the statement.
Then the candidate is run on the hidden tests: solved / overfit (example ok, hidden fail) / nofind.
Uses a private copy of the binary: lab/runs/b7/deem.exe."""
import concurrent.futures as cf, itertools, json, os, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
Deem = os.path.join(ROOT, "lab", "runs", "b7", "deem.exe")
sys.path.insert(0, HERE)
TASKS = {t["id"]: t for t in __import__("tasks40").T}
SCHEMES = {x["id"]: x["scheme"] for x in json.load(open(os.path.join(ROOT, "lab/runs/0a/schemes.json"), encoding="utf-8"))}

# ---- scheme templates: generators of candidate sources, simplest first ----
SRC = ["nums", "nums[0]", "nums[1..]", "line", "ws"]
UN = ["sum", "max", "min", "len", "median", "mode", "maxsub", "fib", "isqrt", "uniq", "sort", "rev", "isprime", "ispal", "digits"]
INNER = ["", "digits", "sort", "unique", "prefix", "rev"]


def s_apply():            # F2(F1(SRC)) and tuples [F(nums),G(nums),H(nums)], F(SRC,C)
    for f2 in UN:
        for f1 in INNER:
            for s in SRC:
                yield f"{f2}({f1}({s}))" if f1 else f"{f2}({s})"
    for f in ["base", "rotate"]:
        for c in range(2, 17):
            for s in SRC:
                yield f"{f}({s},{c})"
    for fs in itertools.product(["min", "max", "sum", "len"], repeat=3):
        yield "[" + ",".join(f"{f}(nums)" for f in fs) + "]"
    for fs in itertools.product(["gcd", "lcm", "max", "min"], repeat=2):
        yield "[" + ",".join(f"{f}(nums[0],nums[1])" for f in fs) + "]"


def s_yn():               # yn(P)
    X = ["nums[0]", "line", "lower(line)", "lower(ws[0])", "ws[0]"]
    for p in ["isprime", "ispal", "isqrt"]:
        for x in X:
            yield f"yn({p}({x}))"
    for g in ["akey", "sort", "len"]:
        for t in ["", "lower"]:
            a, b = (f"{t}(ws[0])", f"{t}(ws[1])") if t else ("ws[0]", "ws[1]")
            yield f"yn({g}({a})=={g}({b}))"


def s_mapwords():         # join(SEQ|:F(_),SEP)
    for seq in ["ws", "rev(ws)", "sort(ws)", "unique(ws)"]:
        for f in ["_", "upper(_[0])+_[1..]", "join(rev(chars(_)),\"\")", "lower(_)", "upper(_)", "title(_)"]:
            for sep in ['" "', '""']:
                yield f'join({seq}|:{f},{sep})'


def s_scan():             # scan/fold with init and operator
    ops = ["a+b", "a*b", "max(a,b)", "min(a,b)", "a-b", "a+b*b", "b-a", "a*10+b"]
    for kind in ["scan", "fold"]:
        for ini in ["0", "1", "nums[0]"]:
            for op in ops:
                for s in ["nums", "nums[1..]"]:
                    yield f"{kind}({s},{ini},\\a,b.{op})"


def s_iter():             # steps(n,\x.COND,\x.x%M==0?x/D:A*x+B), iter
    for cond in ["x>1", "x!=1", "x>0", "x>2"]:
        for m, d in [(2, 2), (3, 3), (2, 3), (3, 2)]:
            for a in [3, 1, 2, 5]:
                for b in [1, 0, 2]:
                    yield f"steps(nums[0],\\x.{cond},\\x.x%{m}==0?x/{d}:{a}*x+{b})"


def s_head():             # t=nums[0], L=nums[1..], then a word on (L,t)
    for w in ["rotate(L,t)", "rotate(L,-t)", "bsearch(L,t)", "pairsum(L,t)", "index(L,t)"]:
        yield "t=nums[0] L=nums[1..] " + w
    for agg in ["sum", "max", "min"]:
        for div in ["t", "1", "2", "len(L)"]:
            for sh in ["t", "t-1", "t+1"]:
                yield f"t=nums[0] L=nums[1..] window(L,{sh})|:{agg}(_)/{div}"


def s_count():            # m=freq(SRC|:KEY), print sorted k:c
    for s in ["nums", "ws"]:
        for key in ["_", "_/10*10", "_[0]", "len(_)", "_%10", "_%2"]:
            yield "m=freq(" + s + "|:" + key + ")\n[str(k)+\":\"+str(m[k]) @k:sort(keys(m))]"


SCHEME_GEN = {"APPLY": s_apply, "YN": s_yn, "MAPWORDS": s_mapwords, "SCAN": s_scan, "ITER": s_iter, "HEAD": s_head, "COUNT": s_count}
# model's scheme label (schemes.json) -> our template family. 20 tasks of suite 40.
TASK_TEMPLATE = {
    "prefix_sums": "SCAN", "range_stats": "APPLY", "gcd_lcm": "APPLY", "median": "APPLY", "mode": "APPLY",
    "max_subarray": "APPLY", "fib_n": "APPLY", "digit_sum": "APPLY", "binary": "APPLY",
    "is_prime": "YN", "palindrome": "YN", "anagram": "YN",
    "reverse_words": "MAPWORDS", "capitalize": "MAPWORDS", "collatz_steps": "ITER",
    "rotate": "HEAD", "moving_avg": "HEAD", "binary_search": "HEAD",
    "histogram": "COUNT", "group_first_letter": "COUNT",
}

_ref = {}


def expected(tid, inp):
    k = (tid, inp)
    if k not in _ref:
        _ref[k] = subprocess.run([sys.executable, "-c", TASKS[tid]["ref"]], input=inp + "\n", capture_output=True, text=True).stdout
    return _ref[k]


def norm(s):
    return " ".join(s.replace("\r\n", "\n").replace("'", '"').split())


def runp(path, inp):
    try:
        r = subprocess.run([Deem, "run", "--jit", "--untrusted", "--allow=input", "--timeout=2", path], input=inp + "\n",
                           capture_output=True, text=True, timeout=6)
        return r.stdout
    except Exception:
        return ""


def solve(tid):
    t = TASKS[tid]
    cands = list(dict.fromkeys(SCHEME_GEN[TASK_TEMPLATE[tid]]()))
    d = tempfile.mkdtemp(prefix="b7_", dir=os.path.join(ROOT, "lab", "runs", "b7"))
    ex_in, ex_out = t["inputs"][0], norm(expected(tid, t["inputs"][0]))

    def one(i):
        p = os.path.join(d, f"c{i}.deem")
        open(p, "w", encoding="utf-8", newline="\n").write(cands[i])
        return i, norm(runp(p, ex_in)) == ex_out

    t0 = time.time()
    with cf.ThreadPoolExecutor(8) as ex:
        res = list(ex.map(one, range(len(cands))))
    ok = [i for i, g in res if g]
    out = {"task": tid, "scheme": SCHEMES.get(tid), "template": TASK_TEMPLATE[tid], "candidates": len(cands), "pass_example": len(ok), "sec": round(time.time() - t0, 1)}

    def hidden(i):
        p = os.path.join(d, f"c{i}.deem")
        return all(norm(runp(p, inp)) == norm(expected(tid, inp)) for inp in t["inputs"])

    if not ok:
        out["verdict"] = "nofind"
        return out
    first = ok[0]
    out["first"] = cands[first]
    out["verdict"] = "solved" if hidden(first) else "overfit"
    sub = ok[:30]
    out["good_among_passing"] = f"{sum(hidden(i) for i in sub)}/{len(sub)}"
    return out


def main():
    ids = [a for a in sys.argv[1:]] or list(TASK_TEMPLATE)
    results = []
    for tid in ids:
        r = solve(tid)
        results.append(r)
        print(r["task"], r["verdict"], r["candidates"], r["pass_example"], r.get("good_among_passing"), r.get("first", ""), flush=True)
    if len(ids) == len(TASK_TEMPLATE):
        from collections import Counter
        c = Counter(r["verdict"] for r in results)
        print(dict(c))
        json.dump({"results": results, "summary": dict(c)}, open(os.path.join(ROOT, "benchmarks/results/b7_scheme_synth.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)


if __name__ == "__main__":
    main()
