"""B8: the model as the executor. Instead of a program, the model gets every test input of every task and writes
the outputs directly (no code). Measures how many tasks it gets fully right and how many output tokens that costs,
compared with writing the program (C0).

  py -3.12 benchmarks/developer/executor_b8.py prompt --suite 40    # lab/runs/b8/<suite>_prompt.txt
  py -3.12 benchmarks/developer/executor_b8.py eval --suite 40      # reads lab/runs/b8/<suite>_answer.txt
"""
import legacy
import json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
RUN = os.path.join(ROOT, "lab", "runs", "b8")


def tasks(suite):
    mod = {"40": "tasks40", "fresh": "tasks_fresh", "indep": "tasks_indep"}[suite]
    return __import__(mod).T


def ref_out(t, i):
    return subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True, timeout=60).stdout


def norm(s):
    return " ".join(s.replace("\r\n", "\n").split())


def ntok(s):
    import tiktoken
    return len(tiktoken.get_encoding("o200k_base").encode(s))


def prompt(suite):
    os.makedirs(RUN, exist_ok=True)
    head = ("For each task below, compute by yourself the exact output a correct program would print for each listed input. "
            "Do not write code. The first input of each task comes with its expected output as an example.\n"
            "ANSWER FORMAT, nothing else: for every task a line `=== task_id ===`, then for every input after the first a line `--- k ---` "
            "(k = input number) followed by the exact output (several lines allowed).\n\n")
    body = []
    for t in tasks(suite):
        ins = t["inputs"]
        s = [f"=== {t['id']} ===", t["statement"], "Read the input from standard input (one line) and print the answer.",
             f"Input 1: {ins[0]}", "Output 1:", ref_out(t, ins[0]).strip()]
        for k, i in enumerate(ins[1:], start=2):
            s.append(f"Input {k}: {i}")
        body.append("\n".join(s))
    p = os.path.join(RUN, f"{suite}_prompt.txt")
    open(p, "w", encoding="utf-8").write(head + "\n\n".join(body) + "\n")
    print("wrote", p, ntok(head + "\n\n".join(body)), "tokens")


def evaluate(suite):
    txt = open(os.path.join(RUN, f"{suite}_answer.txt"), encoding="utf-8").read()
    blocks = dict(re.findall(r"^=== (\S+) ===\n(.*?)(?=^=== |\Z)", txt, re.S | re.M))
    c0f = legacy.rp(os.path.join(ROOT, "benchmarks", "results", f"developer_{suite}_step1_c0_batch_deem.json"))
    c0 = {r["task"]: ntok(r["codes"][0]) for r in json.load(open(c0f, encoding="utf-8"))["results"]}
    rows = []
    for t in tasks(suite):
        b = blocks.get(t["id"], "")
        outs = dict((int(k), v) for k, v in re.findall(r"^--- (\d+) ---\n(.*?)(?=^--- |\Z)", b, re.S | re.M))
        ok = all(norm(outs.get(k, "")) == norm(ref_out(t, i)) for k, i in enumerate(t["inputs"][1:], start=2))
        n_ok = sum(norm(outs.get(k, "")) == norm(ref_out(t, i)) for k, i in enumerate(t["inputs"][1:], start=2))
        rows.append({"task": t["id"], "all_right": ok, "right": n_ok, "inputs": len(t["inputs"]) - 1,
                     "answer_tokens": ntok(b), "c0_code_tokens": c0.get(t["id"]), "input_chars": sum(len(i) for i in t["inputs"])})
    right = [r for r in rows if r["all_right"]]
    summ = {"suite": suite, "tasks": len(rows), "all_right": len(right),
            "inputs_right": f"{sum(r['right'] for r in rows)}/{sum(r['inputs'] for r in rows)}",
            "answer_tokens_all": sum(r["answer_tokens"] for r in rows), "c0_code_tokens_all": sum(r["c0_code_tokens"] or 0 for r in rows),
            "on_right_tasks": {"answer_tokens": sum(r["answer_tokens"] for r in right), "c0_code_tokens": sum(r["c0_code_tokens"] or 0 for r in right)}}
    print(json.dumps(summ, ensure_ascii=False, indent=1))
    for r in rows:
        if not r["all_right"]:
            print("wrong:", r["task"], f"{r['right']}/{r['inputs']}")
    json.dump({"summary": summ, "rows": rows}, open(os.path.join(ROOT, "benchmarks", "results", f"b8_executor_{suite}.json"), "w", encoding="utf-8"),
              ensure_ascii=False, indent=1)


if __name__ == "__main__":
    cmd, suite = sys.argv[1], (sys.argv[sys.argv.index("--suite") + 1] if "--suite" in sys.argv else "40")
    prompt(suite) if cmd == "prompt" else evaluate(suite)
