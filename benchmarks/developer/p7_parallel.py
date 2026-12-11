"""P7: parallel writing of large programs (wave 2).

Arm W: one model writes the whole program.
Arm S: one model writes a skeleton (all wiring + function stubs with contracts), then every stub body
is written by its own model in parallel; the script assembles the file.

  py -3.12 benchmarks/developer/p7_parallel.py prep  --dir lab/runs/p7 --tasks 03_bank_api,05_calc_api,08_log_report
  py -3.12 benchmarks/developer/p7_parallel.py split --dir lab/runs/p7        # after skeletons: body prompts
  py -3.12 benchmarks/developer/p7_parallel.py assemble --dir lab/runs/p7     # after bodies: W/ and S/ programs
  py -3.12 benchmarks/developer/p7_parallel.py report --dir lab/runs/p7 --times times.json
"""
import argparse, ast, json, re, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TASKS = ROOT / "benchmarks" / "apps" / "tasks"

LANG = "Python 3.12 (standard library only)"
W_HEAD = f"""You write programs in {LANG}. Write the complete program for the task below.
Output: only the program source code, no explanations, no markdown fences.

"""
S_HEAD = f"""You write programs in {LANG} as a team lead: you write a SKELETON that other programmers complete in parallel, each seeing only the task and your skeleton.
Write one complete Python file in which:
- all imports, global state, the server/CLI wiring and main are written in full;
- the real logic is split into 3-6 TOP-LEVEL functions whose bodies are exactly `raise NotImplementedError`;
- every such function has a full signature and a docstring contract precise enough to implement it without guessing: arguments and their types, the return value with exact shapes, status codes, error messages, output formats, and which global state it reads or changes.
After the code add one final line: `# FILL: name1, name2, ...` listing those functions.
Output: only the file, no explanations, no markdown fences.

"""
B_HEAD = f"""You write programs in {LANG}. Below are a task and a program skeleton written by your team lead. Implement exactly ONE function: `{{name}}`, following its docstring contract and the rest of the skeleton (use its globals and helpers, do not change them).
Output: only the complete definition of `{{name}}` (the `def` line, docstring optional, body), no other code, no explanations, no markdown fences. If you need extra imports, put them inside the function.

"""


def strip_fences(s):
    s = s.strip()
    m = re.match(r"^```[a-zA-Z0-9]*\n(.*?)\n```\s*$", s, re.S)
    return m.group(1) if m else s


def task_text(tid):
    return (TASKS / tid / "task.md").read_text(encoding="utf-8").strip()


def prep(a):
    d = Path(a.dir); d.mkdir(parents=True, exist_ok=True)
    tasks = a.tasks.split(",")
    (d / "tasks.json").write_text(json.dumps(tasks), encoding="utf-8")
    for t in tasks:
        (d / f"W_{t}_prompt.txt").write_text(W_HEAD + "TASK:\n" + task_text(t) + "\n", encoding="utf-8")
        (d / f"S_{t}_prompt.txt").write_text(S_HEAD + "TASK:\n" + task_text(t) + "\n", encoding="utf-8")
    print("prompts:", ", ".join(f"W_{t}, S_{t}" for t in tasks))


def fill_names(src):
    m = re.search(r"^#\s*FILL:\s*(.+)$", src, re.M)
    names = [x.strip() for x in m.group(1).split(",") if x.strip()] if m else []
    tree = ast.parse(src)
    tops = {n.name: n for n in tree.body if isinstance(n, ast.FunctionDef)}
    stub = lambda n: any(isinstance(s, ast.Raise) and "NotImplementedError" in ast.unparse(s) for s in ast.walk(n))
    names = [x for x in names if x in tops] or [k for k, n in tops.items() if stub(n)]
    return names


def split(a):
    d = Path(a.dir); out = []
    for t in json.loads((d / "tasks.json").read_text(encoding="utf-8")):
        src = strip_fences((d / f"S_{t}_answer.txt").read_text(encoding="utf-8"))
        names = fill_names(src)
        for nm in names:
            p = d / f"B_{t}__{nm}_prompt.txt"
            p.write_text(B_HEAD.replace("{name}", nm) + "TASK:\n" + task_text(t) + "\n\nSKELETON:\n" + src + "\n", encoding="utf-8")
            out.append(p.name)
        print(t, "->", names)
    (d / "bodies.json").write_text(json.dumps(out), encoding="utf-8")


def assemble(a):
    d = Path(a.dir)
    (d / "W").mkdir(exist_ok=True); (d / "S").mkdir(exist_ok=True)
    for t in json.loads((d / "tasks.json").read_text(encoding="utf-8")):
        w = d / f"W_{t}_answer.txt"
        if w.exists():
            (d / "W" / f"{t}.py").write_text(strip_fences(w.read_text(encoding="utf-8")) + "\n", encoding="utf-8")
        src = strip_fences((d / f"S_{t}_answer.txt").read_text(encoding="utf-8"))
        lines = src.split("\n")
        tree = ast.parse(src)
        tops = {n.name: n for n in tree.body if isinstance(n, ast.FunctionDef)}
        # replace bottom-up so line numbers stay valid
        for nm in sorted(fill_names(src), key=lambda x: -tops[x].lineno):
            n = tops[nm]
            start = (n.decorator_list[0].lineno if n.decorator_list else n.lineno) - 1
            bf = d / f"B_{t}__{nm}_answer.txt"
            if not bf.exists():
                print("missing body", t, nm); continue
            body = strip_fences(bf.read_text(encoding="utf-8"))
            lines[start:n.end_lineno] = body.split("\n")
        (d / "S" / f"{t}.py").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print("assembled")


def ntok(s):
    try:
        import tiktoken
        return len(tiktoken.get_encoding("o200k_base").encode(s))
    except Exception:
        return len(s) // 4


def report(a):
    d = Path(a.dir)
    times = json.loads(Path(a.times).read_text(encoding="utf-8")) if a.times else {}
    tasks = json.loads((d / "tasks.json").read_text(encoding="utf-8"))
    res = {}
    for arm in ("W", "S"):
        out = d / f"run_{arm}.json"
        subprocess.run([sys.executable, str(ROOT / "benchmarks" / "apps" / "run.py"), "--dir", str(d / arm), "--json", str(out)],
                       capture_output=True, text=True)
        res[arm] = json.loads(out.read_text(encoding="utf-8"))
    rows = []
    for t in tasks:
        wt = times.get(f"W_{t}")
        st = times.get(f"S_{t}")
        bodies = {k: v for k, v in times.items() if k.startswith(f"B_{t}__")}
        s_wall = (st or 0) + (max(bodies.values()) if bodies else 0)
        s_sum = (st or 0) + sum(bodies.values())
        out_w = ntok(strip_fences((d / f"W_{t}_answer.txt").read_text(encoding="utf-8"))) if (d / f"W_{t}_answer.txt").exists() else None
        out_s = ntok(strip_fences((d / f"S_{t}_answer.txt").read_text(encoding="utf-8"))) + sum(
            ntok(strip_fences(p.read_text(encoding="utf-8"))) for p in d.glob(f"B_{t}__*_answer.txt"))
        rows.append({"task": t, "W_ms": wt, "S_wall_ms": s_wall, "S_sum_ms": s_sum, "bodies": len(bodies),
                     "W_out_tokens": out_w, "S_out_tokens": out_s,
                     "W_pass": pick(res["W"], t), "S_pass": pick(res["S"], t)})
    json.dump(rows, open(d / "report.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    for r in rows:
        print(json.dumps(r, ensure_ascii=False))


def pick(res, t):
    r = res.get(t)
    return f"{r['passed']}/{r['total']}" if r else None


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["prep", "split", "assemble", "report"])
    ap.add_argument("--dir", required=True)
    ap.add_argument("--tasks", default="03_bank_api,05_calc_api,08_log_report")
    ap.add_argument("--times")
    a = ap.parse_args()
    {"prep": prep, "split": split, "assemble": assemble, "report": report}[a.cmd](a)
