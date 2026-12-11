"""B7v2: the model names only the solution family and writes two extra examples; the system enumerates the
parameters of that family's template (scheme_synth.py) and keeps the first candidate that matches the statement's
example AND the model's examples. Hidden tests decide solved / overfit / nofind. All 40 tasks of suite 40.

  py -3.12 benchmarks/developer/scheme_synth_v2.py prompt            # lab/runs/b7v2/prompt.txt
  py -3.12 benchmarks/developer/scheme_synth_v2.py eval <answer.txt> # benchmarks/results/b7v2_scheme_synth.json
"""
import concurrent.futures as cf
import json
import os
import re
import sys
import tempfile
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import scheme_synth as ss  # noqa: E402

ROOT = ss.ROOT
V2 = os.path.join(ROOT, "lab", "runs", "b7v2")
FAMILIES = [
    ("A", "APPLY", "apply one or two standard functions to the numbers or the line (sum, max, median, mode, digits, base conversion, gcd...) and print one value or a short list of values"),
    ("B", "YN", "answer yes or no by checking one property"),
    ("C", "MAPWORDS", "transform each word (or reorder the words) and join them back into one line"),
    ("D", "SCAN", "a running or cumulative computation over the numbers (each step uses the previous result)"),
    ("E", "ITER", "repeat one step on a number until a condition holds and print how many steps"),
    ("F", "HEAD", "the first number is a parameter and the rest is a list (rotate, search, sliding windows)"),
    ("G", "COUNT", "count the items by some key and print key:count lines in sorted order"),
    ("H", None, "none of these"),
]
FAM = {l: f for l, f, _ in FAMILIES}


def prompt():
    os.makedirs(V2, exist_ok=True)
    head = ("For each task below do two things.\n"
            "1) Choose the ONE solution family (letter) that fits the task:\n"
            + "\n".join(f"{l}) {d}" for l, _, d in FAMILIES) + "\n"
            "2) Invent TWO new test inputs that differ from the example and from each other (cover an edge case) "
            "and give the exact expected output for each.\n"
            "ANSWER FORMAT, nothing else, no explanations. For every task:\n"
            "=== task_id ===\n<letter>\nIN: <input line>\nOUT: <expected output; several output lines may be written on one line separated by spaces>\n"
            "IN: ...\nOUT: ...\n\nTASKS:\n\n")
    body = []
    for tid, t in ss.TASKS.items():
        out0 = " ".join(ss.expected(tid, t["inputs"][0]).split())
        body.append(f"=== {tid} ===\n{t['statement']}\nExample input: {t['inputs'][0]}\nExpected output: {out0}\n")
    p = os.path.join(V2, "prompt.txt")
    open(p, "w", encoding="utf-8").write(head + "\n".join(body))
    print("wrote", p, len(ss.TASKS), "tasks")


def parse(text):
    out, cur = {}, None
    for line in text.splitlines():
        line = line.strip()
        m = re.match(r"^===\s*(\S+)\s*===$", line)
        if m:
            cur = out.setdefault(m.group(1), {"fam": None, "ex": []})
            continue
        if cur is None or not line:
            continue
        if line.startswith("IN:"):
            cur["ex"].append([line[3:].strip(), None])
        elif line.startswith("OUT:") and cur["ex"]:
            cur["ex"][-1][1] = line[4:].strip()
        elif cur["fam"] is None and len(line) == 1:
            cur["fam"] = line.upper()
    return out


def solve(tid, fam, exs, use_examples):
    t = ss.TASKS[tid]
    fname = FAM.get(fam)
    if not fname:
        return {"verdict": "nofamily"}
    cands = list(dict.fromkeys(ss.SCHEME_GEN[fname]()))
    d = tempfile.mkdtemp(prefix="v2_", dir=V2)
    checks = [(t["inputs"][0], ss.norm(ss.expected(tid, t["inputs"][0])))]
    good_ex = sum(1 for i, o in exs if i and o is not None and ss.norm(o) == ss.norm(ss.expected(tid, i)))
    if use_examples:
        checks += [(i, ss.norm(o)) for i, o in exs if i and o is not None]

    def one(k):
        p = os.path.join(d, f"c{k}.deem")
        open(p, "w", encoding="utf-8", newline="\n").write(cands[k])
        return k, all(ss.norm(ss.runp(p, i)) == o for i, o in checks)

    with cf.ThreadPoolExecutor(8) as ex:
        ok = sorted(k for k, g in ex.map(one, range(len(cands))) if g)
    r = {"candidates": len(cands), "pass": len(ok), "model_examples_correct": good_ex}
    if not ok:
        r["verdict"] = "nofind"
        return r
    p = os.path.join(d, f"c{ok[0]}.deem")
    r["first"] = cands[ok[0]]
    r["verdict"] = "solved" if all(ss.norm(ss.runp(p, i)) == ss.norm(ss.expected(tid, i)) for i in t["inputs"]) else "overfit"
    return r


def evaluate(answer):
    ans = parse(open(answer, encoding="utf-8").read())
    rows = []
    for tid in ss.TASKS:
        a = ans.get(tid, {"fam": None, "ex": []})
        r1 = solve(tid, a["fam"], a["ex"], False)
        r2 = solve(tid, a["fam"], a["ex"], True)
        row = {"task": tid, "family": FAM.get(a["fam"]), "hand_family": ss.TASK_TEMPLATE.get(tid),
               "one_example": r1["verdict"], "with_model_examples": r2["verdict"],
               "model_examples": len(a["ex"]), "model_examples_correct": r2.get("model_examples_correct", 0),
               "first": r2.get("first")}
        rows.append(row)
        print(tid, row["family"], row["hand_family"], row["one_example"], row["with_model_examples"], row["model_examples_correct"], flush=True)
    summ = {"tasks": len(rows),
            "one_example": dict(Counter(r["one_example"] for r in rows)),
            "with_model_examples": dict(Counter(r["with_model_examples"] for r in rows)),
            "family_matches_hand": f"{sum(1 for r in rows if r['hand_family'] and r['family'] == r['hand_family'])}/{sum(1 for r in rows if r['hand_family'])}",
            "model_examples_correct": f"{sum(r['model_examples_correct'] for r in rows)}/{sum(r['model_examples'] for r in rows)}"}
    print(json.dumps(summ, ensure_ascii=False))
    json.dump({"summary": summ, "rows": rows}, open(os.path.join(ROOT, "benchmarks", "results", "b7v2_scheme_synth.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    if sys.argv[1] == "prompt":
        prompt()
    else:
        evaluate(sys.argv[2])
