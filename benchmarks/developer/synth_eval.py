"""Item D: can the system repair model-written Deem programs by search, with no model tokens?

For every saved Deem attempt that failed (final failures, and failed first attempts), run
`deem synth` with only the example the model saw (input 0 and its expected output), then check
the repaired program on all hidden tests. "fixed" = passes every hidden test; "overfit" =
passes the example only. Writes benchmarks/results/synth_eval.json and prints a table.
"""
import legacy
import concurrent.futures as cf
import glob
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
Deem = os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")
sys.path.insert(0, HERE)
TASKS = {}
for mod in ("tasks40", "tasks_long", "tasks_fresh", "tasks_indep"):
    for t in __import__(mod).T:
        TASKS[t["id"]] = t
REF = {}


def expected(tid, inp):
    k = (tid, inp)
    if k not in REF:
        REF[k] = subprocess.run([sys.executable, "-c", TASKS[tid]["ref"]], input=inp + "\n", capture_output=True, text=True).stdout
    return REF[k]


def norm(s):
    return s.replace("\r\n", "\n").replace("'", '"').strip()


def job(item):
    tid, code = item
    t = TASKS[tid]
    d = tempfile.mkdtemp(prefix="synth_")
    p = os.path.join(d, "p.deem")
    open(p, "w", encoding="utf-8", newline="\n").write(code)
    ex = os.path.join(d, "ex.json")
    json.dump([[t["inputs"][0] + "\n", expected(tid, t["inputs"][0])]], open(ex, "w"))
    try:
        r = subprocess.run([Deem, "synth", p, "--examples=" + ex, "--budget=15000"], capture_output=True, text=True, timeout=60)
        out = json.loads(r.stdout.strip().splitlines()[-1])
    except Exception as e:
        return {"task": tid, "ok": False, "why": str(e)[:100]}
    res = {"task": tid, "ok": out["ok"], "edits": out["edits"], "tried": out["tried"], "ms": out["ms"]}
    if out["ok"] and out["edits"]:
        open(p, "w", encoding="utf-8", newline="\n").write(out["program"])
        hidden = all(
            norm(subprocess.run([Deem, "run", p], input=i + "\n", capture_output=True, text=True, timeout=60).stdout) == norm(expected(tid, i))
            for i in t["inputs"]
        )
        res["hidden"] = hidden
    return res


def main():
    items = {"final": [], "first": []}
    sources = {}
    for f in sorted(glob.glob(os.path.join(ROOT, "benchmarks", "results", "*.json"))):
        try:
            d = json.load(open(f, encoding="utf-8"))
        except Exception:
            continue
        if not isinstance(d, dict) or "results" not in d:
            continue
        for r in d["results"]:
            if not legacy.is_deem(r.get("lang")) or r.get("task") not in TASKS or not r.get("codes"):
                continue
            name = os.path.basename(f)
            if not r["success"]:
                items["final"].append((name, (r["task"], r["codes"][-1])))
            if not (r["success"] and r["attempts"] == 1):
                items["first"].append((name, (r["task"], r["codes"][0])))
    out = {}
    for kind in ("final", "first"):
        uniq = {}
        for name, it in items[kind]:
            uniq.setdefault(it, name)
        with cf.ThreadPoolExecutor(6) as ex:
            res = list(ex.map(job, list(uniq)))
        rows = [dict(r, source=uniq[it]) for it, r in zip(uniq, res)]
        out[kind] = rows
        n = len(rows)
        found = sum(1 for r in rows if r.get("ok") and r.get("edits"))
        fixed = sum(1 for r in rows if r.get("hidden"))
        print(f"{kind}: failed programs {n}; search found a program passing the example {found}; passes all hidden tests {fixed}; overfit {found - fixed}")
    json.dump(out, open(os.path.join(ROOT, "benchmarks", "results", "synth_eval.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
