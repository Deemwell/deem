"""B3: the program is one SQLite query over the input loaded into tables (suite 40 / fresh).

Batch protocol identical to batch_eval.py (round files, `=== id ===` answers, feedback rounds up to 3).
  py sql_eval.py prompt --suite 40|fresh --dir DIR
  py sql_eval.py eval   --suite 40|fresh --dir DIR --model NAME
Files: DIR/sql_round1.txt, DIR/sql_answerN.txt, DIR/sql_state.json; result
benchmarks/results/developer_<suite>_<model>_batch_sql.json (results[].task/success/attempts/codes/errors).
"""
import argparse, json, os, re, sqlite3, subprocess, sys, threading

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
_argv, sys.argv = sys.argv, ["x"]
import llm_bench as lb  # noqa: E402
sys.argv = _argv

LANG = "sql"
DESC = """Your program is ONE SQLite query (a single statement; WITH RECURSIVE, window functions, group_concat, CTEs are available).
The task's input line is loaded into these tables (0-based i):
  line(t)    one row: the whole input line as text
  nums(i, v) every integer found in the line (regex -?[0-9]+), in order, v is INTEGER
  ws(i, w)   the words: line split on spaces, w is TEXT
  chars(i, c) the characters of the line, c is one character
Output: every row of the result is printed as its columns joined by single spaces (NULL prints as empty), one row per line. To print several values on one line, return one row (e.g. with group_concat(x, ' ') over an ordered subquery or || concatenation)."""
FORMAT = ("Answer with every query in this exact format and nothing else: a line `=== task_id ===` "
          "followed by the query, then the next task. No explanations, no markdown fences.")


def load_suite(s):
    if s == "fresh":
        from tasks_fresh import T
    else:
        from tasks40 import T
    return T


def ntok(s):
    try:
        import tiktoken
        return len(tiktoken.get_encoding("o200k_base").encode(s))
    except Exception:
        return len(s) // 4


def tests_of(t):
    outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
    return [(i, o) for i, o in zip(t["inputs"], outs)]


def statement(t, out0):
    return (t["statement"] + "\nThe input line is available in the tables line, nums, ws, chars; print the answer as the rows of your query."
            + f"\nExample input line:\n{t['inputs'][0]}\nExpected output for it:\n{out0.strip()}\nThe query is also tested on other input lines.")


def run_sql(sql, line, timeout=10):
    db = sqlite3.connect(":memory:")
    db.executescript("create table line(t text); create table nums(i integer, v integer); create table ws(i integer, w text); create table chars(i integer, c text);")
    db.execute("insert into line values (?)", (line,))
    db.executemany("insert into nums values (?,?)", list(enumerate(int(x) for x in re.findall(r"-?[0-9]+", line))))
    db.executemany("insert into ws values (?,?)", list(enumerate(line.split(" "))))
    db.executemany("insert into chars values (?,?)", list(enumerate(line)))
    timer = threading.Timer(timeout, db.interrupt)
    timer.start()
    try:
        rows = db.execute(sql.strip().rstrip(";")).fetchall()
    finally:
        timer.cancel()
        db.close()
    return "\n".join(" ".join("" if c is None else str(c) for c in r) for r in rows)


def header():
    return ["You are being tested on writing SQL (SQLite) queries as programs. Use only this message: do not read files, do not run "
            "commands or tools to try your programs, do not look anything up.", "", "LANGUAGE / RULES:", DESC, ""]


def cmd_prompt(a):
    T = load_suite(a.suite)
    os.makedirs(a.dir, exist_ok=True)
    state = {"lang": LANG, "suite": a.suite, "round": 1, "tasks": {}}
    parts = header() + [FORMAT, "", "TASKS:"]
    for t in T:
        st = statement(t, tests_of(t)[0][1])
        state["tasks"][t["id"]] = {"statement": st, "codes": [], "errors": [], "success": False, "split": t["split"]}
        parts += [f"--- {t['id']} ---", st, ""]
    p = os.path.join(a.dir, f"{LANG}_round1.txt")
    open(p, "w", encoding="utf-8").write("\n".join(parts))
    json.dump(state, open(os.path.join(a.dir, f"{LANG}_state.json"), "w", encoding="utf-8"), indent=1)
    print("wrote", p, "| description tokens", ntok(DESC), "| round-1 file tokens", ntok("\n".join(parts)))


def parse_answer(text):
    out = {}
    for m in re.finditer(r"^=== *([A-Za-z0-9_]+) *===[ \t]*\n(.*?)(?=^=== *[A-Za-z0-9_]+ *===|\Z)", text, re.S | re.M):
        out[m.group(1)] = lb.extract(m.group(2))
    return out


def cmd_eval(a):
    T = load_suite(a.suite)
    sp = os.path.join(a.dir, f"{LANG}_state.json")
    state = json.load(open(sp, encoding="utf-8"))
    rnd = state["round"]
    ans = parse_answer(open(os.path.join(a.dir, f"{LANG}_answer{rnd}.txt"), encoding="utf-8").read())
    by = {t["id"]: t for t in T}
    for k, v in state["tasks"].items():
        if v["success"]:
            continue
        code = ans.get(k)
        if code is None:
            v["codes"].append("")
            v["errors"].append("no program was given for this task")
            continue
        v["codes"].append(code)
        err = None
        for line, expected in tests_of(by[k]):
            shown = f"For input:\n{line}\n"
            try:
                out = run_sql(code, line)
            except Exception as e:
                err = shown + f"SQL error: {e}"
                break
            if lb.norm(out) != lb.norm(expected):
                err = f"{shown}The program printed:\n{out.strip()[:600]}\nExpected:\n{expected.strip()}"
                break
        if err is None:
            v["success"] = True
        else:
            v["errors"].append(err.strip()[:600])
    failed = [k for k, v in state["tasks"].items() if not v["success"]]
    print(f"round {rnd}: solved {len(state['tasks']) - len(failed)}/{len(state['tasks'])}; failed: {failed}")
    if failed and rnd < 3:
        state["round"] = rnd + 1
        parts = header() + ["Your earlier programs for the tasks below failed.", "Fix them. " + FORMAT, "", "TASKS:"]
        for k in failed:
            v = state["tasks"][k]
            parts += [f"--- {k} ---", v["statement"]]
            for i, (c, e) in enumerate(zip(v["codes"], v["errors"])):
                same = i > 0 and c == v["codes"][i - 1]
                parts += [f"Your attempt {i + 1}:", c.rstrip(), "That failed:", e + ("\nYou sent exactly the same program again and it fails the same way: change it." if same else "")]
            parts.append("")
        p = os.path.join(a.dir, f"{LANG}_round{rnd + 1}.txt")
        open(p, "w", encoding="utf-8").write("\n".join(parts))
        print("wrote", p)
    else:
        state["done"] = True
    json.dump(state, open(sp, "w", encoding="utf-8"), indent=1)
    if state.get("done"):
        report(a, state)


def report(a, state):
    sys_t = ntok(DESC)
    res = []
    for k, v in state["tasks"].items():
        hist = ptok = 0
        for c, e in zip(v["codes"], v["errors"] + [""]):
            ptok += sys_t + ntok(v["statement"]) + hist
            hist += ntok(c) + ntok(e) + 12
        res.append({"task": k, "lang": LANG, "split": v["split"], "success": v["success"], "attempts": len(v["codes"]), "codes": v["codes"], "errors": v["errors"],
                    "completion_tokens": sum(ntok(c) for c in v["codes"]), "prompt_tokens": ptok})
    n = len(res)
    summ = {"solved": f"{sum(r['success'] for r in res)}/{n}",
            "solved_dev": f"{sum(r['success'] for r in res if r['split'] == 'dev')}/{sum(r['split'] == 'dev' for r in res)}",
            "solved_test": f"{sum(r['success'] for r in res if r['split'] == 'test')}/{sum(r['split'] == 'test' for r in res)}",
            "first_try": sum(r["success"] and r["attempts"] == 1 for r in res),
            "completion_tokens_est": sum(r["completion_tokens"] for r in res), "prompt_tokens_est": sum(r["prompt_tokens"] for r in res)}
    out = os.path.join(ROOT, "benchmarks", "results", f"developer_{a.suite}_{a.model}_batch_{LANG}.json")
    json.dump({"suite": a.suite, "protocol": "batch (assistant interface), token counts estimated", "model": a.model, "pack": "sql_eval.DESC", "summary": summ, "results": res},
              open(out, "w", encoding="utf-8"), indent=1)
    print(json.dumps(summ))
    print("wrote", out)


ap = argparse.ArgumentParser()
ap.add_argument("cmd", choices=["prompt", "eval"])
ap.add_argument("--suite", default="40", choices=["40", "fresh"])
ap.add_argument("--dir", required=True)
ap.add_argument("--model", default="model")
a = ap.parse_args()
(cmd_prompt if a.cmd == "prompt" else cmd_eval)(a)
