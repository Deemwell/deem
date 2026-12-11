"""Benchmark C through a chat/agent interface instead of an API (suite 40).

Used when the model can only be reached as an assistant (no API key): the model gets one
prompt with the language description and all task statements and answers with all
programs; failures are sent back with their errors, up to 3 attempts per task — the same
tasks, tests and feedback texts as llm_bench.py. Differences from the API protocol: tasks
are generated in one batch, and token counts are estimates (o200k tokenizer) of what the
per-task protocol would have cost.

  py batch_eval.py prompt --lang deem --pack spec/prompt_concepts.txt --dir DIR
  py batch_eval.py eval   --lang deem --dir DIR --model NAME
`prompt` writes DIR/<lang>_round1.txt. The model's answer goes to DIR/<lang>_answerN.txt.
`eval` checks the latest answer, updates DIR/<lang>_state.json and, if tasks still fail and
attempts remain, writes DIR/<lang>_round<N+1>.txt. When done it writes the result files.
"""
import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
_argv, sys.argv = sys.argv, ["x"]
import llm_bench as lb  # noqa: E402
sys.argv = _argv
SUITE = "long" if "--suite=long" in sys.argv else "fresh" if "--suite=fresh" in sys.argv else "indep" if "--suite=indep" in sys.argv else "40"
if SUITE == "long":
    sys.argv.remove("--suite=long")
    from tasks_long import T  # noqa: E402
elif SUITE == "fresh":
    sys.argv.remove("--suite=fresh")
    from tasks_fresh import T  # noqa: E402
elif SUITE == "indep":
    sys.argv.remove("--suite=indep")
    from tasks_indep import T  # noqa: E402
else:
    from tasks40 import T  # noqa: E402

if os.environ.get("DEEM_TASKS"):  # run only the listed task ids (step 6: first-try failures)
    T = [t for t in T if t["id"] in os.environ["DEEM_TASKS"].split(",")]

FORMAT = ("Answer with every program in this exact format and nothing else: a line `=== task_id ===` "
          "followed by the program's code, then the next task. No explanations, no markdown fences.")
EDIT_FORMAT = ("Fix them with edits, not whole programs. Answer in this exact format and nothing else: a line `=== task_id ===`, "
               "then one or more edits, each as two lines: `- ` followed by an exact piece of your last program, and `+ ` followed by "
               "what replaces it (keep pieces short but unique). No explanations, no markdown fences.")


def apply_edits(code, body):
    """`- old` / `+ new` line pairs applied to the last program; None if a piece is not found.
    An answer without edit lines is taken as a whole program."""
    lines = body.strip().splitlines()
    if not any(l.startswith("- ") or l == "-" for l in lines):
        return body
    i = 0
    while i < len(lines):
        if lines[i].startswith("- ") or lines[i] == "-":
            old = lines[i][2:]
            new = lines[i + 1][2:] if i + 1 < len(lines) and lines[i + 1].startswith("+") else ""
            if old not in code:
                return None
            code = code.replace(old, new, 1)
            i += 2
        else:
            i += 1
    return code


LANG_NAME = {"deem": "Deem", "python": "Python 3", "rust": "Rust (complete program with fn main, standard library only)"}


def statement(t, out0):
    return (t["statement"] + "\nRead the input from standard input (one line) and print the answer."
            + f"\nExample input:\n{t['inputs'][0]}\nExpected output for it:\n{out0.strip()}\nThe program is also tested on other inputs.")


def tests_of(t):
    outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
    return [(i + "\n", o) for i, o in zip(t["inputs"], outs)]


def system_text(lang, pack, retrieve=None):
    if retrieve and retrieve != "py2":  # R1/R2: core300 + 2 density examples; the functions come with each statement
        import retrieve as rv
        gap = os.path.basename(pack or "") == "prompt_core300_gap.txt"  # gap core pack (step 7gap_core) selects the gap copies
        rv.set_gap(gap)
        return rv.system_pack(gap)
    # Deem always has a pack; Python may get one too (variant "Python + library": spec/prompt_python_lib.txt)
    # Python and Rust may get a pack too: "Python + library" (spec/prompt_python_lib*.txt), the style-only controls
    if lang == "deem" or (pack and lang in ("python", "rust") and os.path.basename(pack) != "prompt_concepts.txt"):
        return open(os.path.join(ROOT, pack), encoding="utf-8").read().strip()
    return lb.SYSTEM[lang]


_PP = {}


def preprocess(name, code):
    """--pp NAME: a preprocessor `pp(code)->code` loaded lazily from benchmarks/developer/<name>_pp.py"""
    if name not in _PP:
        import importlib
        _PP[name] = importlib.import_module(f"{name}_pp").pp
    return _PP[name](code)


def ntok(s):
    try:
        import tiktoken
        return len(tiktoken.get_encoding("o200k_base").encode(s))
    except Exception:
        return len(s) // 4


def cmd_prompt(a):
    os.makedirs(a.dir, exist_ok=True)
    state = {"lang": a.lang, "pack": a.pack, "round": 1, "tasks": {}, "retry": a.retry}
    if a.retrieve:
        state["retrieve"] = a.retrieve
        import retrieve as rv
    parts = [f"You are being tested on writing {LANG_NAME[a.lang]} programs. Use only this message: do not read files, do not run "
             "commands or tools to try your programs, do not look anything up.", "", "LANGUAGE / RULES:", system_text(a.lang, a.pack, a.retrieve), "",
             FORMAT, "", "TASKS:"]
    for t in T:
        ts = tests_of(t)
        st = statement(t, ts[0][1])
        if a.retrieve:
            st += rv.block(rv.select(t["statement"], exclude=(SUITE, t["id"]), mode=a.retrieve))
        state["tasks"][t["id"]] = {"statement": st, "codes": [], "errors": [], "success": False, "split": t["split"]}
        parts += [f"--- {t['id']} ---", st, ""]
    open(os.path.join(a.dir, f"{a.lang}_round1.txt"), "w", encoding="utf-8").write("\n".join(parts))
    json.dump(state, open(os.path.join(a.dir, f"{a.lang}_state.json"), "w", encoding="utf-8"), indent=1)
    print("wrote", os.path.join(a.dir, f"{a.lang}_round1.txt"))


def parse_answer(text):
    out = {}
    for m in re.finditer(r"^=== *([A-Za-z0-9_]+) *===[ \t]*\n(.*?)(?=^=== *[A-Za-z0-9_]+ *===|\Z)", text, re.S | re.M):
        out[m.group(1)] = lb.extract(m.group(2))
    return out


def cmd_eval(a):
    sp = os.path.join(a.dir, f"{a.lang}_state.json")
    state = json.load(open(sp, encoding="utf-8"))
    rnd = state["round"]
    ans = parse_answer(open(os.path.join(a.dir, f"{a.lang}_answer{rnd}.txt"), encoding="utf-8").read())
    by = {t["id"]: t for t in T}
    pending = [k for k, v in state["tasks"].items() if not v["success"]]
    for k in pending:
        v = state["tasks"][k]
        code = ans.get(k)
        if code is None:
            v["codes"].append("")
            if a.pp:
                v.setdefault("sent", list(v["codes"][:-1])).append("")
            v["errors"].append("no program was given for this task")
            continue
        if a.pp:  # the model wrote another spelling: tests run on the translation, the history and token counts keep what it wrote
            v.setdefault("sent", list(v["codes"]))
            v["sent"].append(code)
            code = preprocess(a.pp, code)
        if rnd > 1 and state.get("retry") == "edit" and not a.pp:
            v.setdefault("sent", [c for c in v["codes"]])
            v["sent"].append(code)
            fixed = apply_edits(v["codes"][-1], code)
            if fixed is None:
                v["codes"].append(v["codes"][-1])
                v["errors"].append("an edit did not apply: its `- ` piece is not in your last program")
                continue
            code = fixed.strip() + "\n"
        elif "sent" in v and not a.pp:
            v["sent"].append(code)
        v["codes"].append(code)
        d = tempfile.mkdtemp(prefix="deembatch_")
        if a.lang == "python":
            # the library module of variant "Python + library" (harmless when it is not imported)
            import shutil
            shutil.copy(os.path.join(HERE, "pylib.py"), os.path.join(d, "pylib.py"))
        cmd, err = lb.build(a.lang, code, d, "human")
        if cmd is not None:
            err = None
            tests = tests_of(by[k])
            for stdin, expected in tests:
                rc, out, e, _ = lb.run_cmd(cmd, d, stdin)
                shown = f"For input:\n{stdin.strip()}\n"
                if rc != 0:
                    err = shown + e
                    break
                if lb.norm(out) != lb.norm(expected):
                    err = f"{shown}The program printed:\n{out.strip()[:600]}\nExpected:\n{expected.strip()}"
                    break
            if err is None:
                v["success"] = True
                if by[k]["perf"]:
                    v["run_seconds"] = round(statistics.median(lb.run_cmd(cmd, d, tests[-1][0])[3] for _ in range(3)), 4)
                continue
        v["errors"].append(err.strip()[:600])
    failed = [k for k, v in state["tasks"].items() if not v["success"]]
    print(f"round {rnd}: solved {len(state['tasks']) - len(failed)}/{len(state['tasks'])}; failed: {failed}")
    if failed and rnd < 3:
        state["round"] = rnd + 1
        parts = [f"You are being tested on writing {LANG_NAME[a.lang]} programs. Use only this message: do not read files, do not run "
                 "commands or tools to try your programs, do not look anything up.", "", "LANGUAGE / RULES:", system_text(a.lang, state["pack"], state.get("retrieve")), "",
                 "Your earlier programs for the tasks below failed.", EDIT_FORMAT if state.get("retry") == "edit" else "Fix them. " + FORMAT, "", "TASKS:"]
        for k in failed:
            v = state["tasks"][k]
            parts += [f"--- {k} ---", v["statement"]]
            shown = v.get("sent", v["codes"]) if a.pp else v["codes"]
            for i, (c, e) in enumerate(zip(shown, v["errors"])):
                same = i > 0 and c == shown[i - 1]
                parts += [f"Your attempt {i + 1}:", c.rstrip(), "That failed:", e + ("\nYou sent exactly the same program again and it fails the same way: change it." if same else "")]
            parts.append("")
        open(os.path.join(a.dir, f"{a.lang}_round{rnd + 1}.txt"), "w", encoding="utf-8").write("\n".join(parts))
        print("wrote", os.path.join(a.dir, f"{a.lang}_round{rnd + 1}.txt"))
    else:
        state["done"] = True
    json.dump(state, open(sp, "w", encoding="utf-8"), indent=1)
    if state.get("done"):
        report(a, state)


def report(a, state):
    sys_t = ntok(system_text(a.lang, state["pack"], state.get("retrieve")))
    res = []
    for k, v in state["tasks"].items():
        # per-task protocol estimate: every attempt resends the description, the statement and the history
        hist = 0
        ptok = 0
        sent = v.get("sent", v["codes"])
        for c, e in zip(sent, v["errors"] + [""]):
            ptok += sys_t + ntok(v["statement"]) + hist
            hist += ntok(c) + ntok(e) + 12
        res.append({"task": k, "lang": a.lang, "split": v["split"], "success": v["success"], "attempts": len(v["codes"]), "codes": v["codes"], "errors": v["errors"],
                    "completion_tokens": sum(ntok(c) for c in v.get("sent", v["codes"])), "prompt_tokens": ptok, **({"run_seconds": v["run_seconds"]} if "run_seconds" in v else {})})
    n = len(res)
    summ = {"solved": f"{sum(r['success'] for r in res)}/{n}",
            "solved_dev": f"{sum(r['success'] for r in res if r['split'] == 'dev')}/{sum(r['split'] == 'dev' for r in res)}",
            "solved_test": f"{sum(r['success'] for r in res if r['split'] == 'test')}/{sum(r['split'] == 'test' for r in res)}",
            "first_try": sum(r["success"] and r["attempts"] == 1 for r in res),
            "completion_tokens_est": sum(r["completion_tokens"] for r in res), "prompt_tokens_est": sum(r["prompt_tokens"] for r in res)}
    out = os.path.join(ROOT, "benchmarks", "results", f"developer_{SUITE}_{a.model}_batch_{a.lang}.json")
    json.dump({"suite": SUITE, "protocol": "batch (assistant interface), token counts estimated", "model": a.model, "pack": state["pack"], "summary": summ, "results": res},
              open(out, "w", encoding="utf-8"), indent=1)
    print(json.dumps(summ))
    print("wrote", out)


ap = argparse.ArgumentParser()
ap.add_argument("cmd", choices=["prompt", "eval"])
ap.add_argument("--lang", required=True, choices=["deem", "aix", "python", "rust"], help="aix is an alias of deem")
ap.add_argument("--pack", default="spec/prompt_concepts.txt")
ap.add_argument("--dir", required=True)
ap.add_argument("--model", default="model")
ap.add_argument("--retry", default="full", choices=["full", "edit"], help="retries answer with whole programs or with edits (hypothesis 17)")
ap.add_argument("--pp", default=None, help="preprocess the model's answers with benchmarks/developer/<name>_pp.py (e.g. familiar)")
ap.add_argument("--retrieve", default=None, choices=["r1", "r2", "r3", "r4", "py2"], help="R1: core300 + 2 examples + useful library functions per task; R2: plus 2 nearest solved programs; py2: Python only, 2 nearest tasks with pymax Python solutions")
a = ap.parse_args()
a.lang = "deem" if a.lang == "aix" else a.lang
(cmd_prompt if a.cmd == "prompt" else cmd_eval)(a)
