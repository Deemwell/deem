"""Benchmark C — how correctly, quickly and efficiently a real LLM writes
programs in Deem vs Python vs Rust.

For every task the model gets a natural-language statement and must write a
program that prints exactly the expected output. The program is compiled/run;
on failure the error or wrong output is sent back (up to --attempts rounds).

Measured per task and language:
  success, first-try success, attempts, prompt/completion tokens, generation
  time, and — for the *performance* tasks — the run time of the final program
  (median of 3 runs; Deem with --jit, Rust with rustc -O).

Works with any OpenAI-compatible endpoint (LM Studio, Ollama, llama.cpp
server, vLLM, cloud APIs) — no vendor lock-in.

usage:
  py -3.12 benchmarks/developer/llm_bench.py --base http://localhost:1234/v1 --model qwen2.5-coder-7b-instruct
  options: --langs deem,python,rust  --tasks a,b  --attempts 3  --feedback human|ai
  (env DEEM_LLM_KEY for an API key if the endpoint needs one)
"""
import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
Deem = os.environ.get("DEEM_BIN") or os.path.join(ROOT, "target", "release", "deem.exe" if os.name == "nt" else "deem")
RUSTC = shutil.which("rustc") or os.path.join(os.path.expanduser("~"), ".cargo", "bin", "rustc.exe" if os.name == "nt" else "rustc")
sys.path.insert(0, os.path.join(ROOT, "benchmarks", "generation"))
from tasks import TASKS  # noqa: E402

STATEMENTS = {
    "fizzbuzz": "Print the numbers 1 to 30, one per line, but print Fizz for multiples of 3, Buzz for multiples of 5 and FizzBuzz for multiples of both.",
    "reverse_words": 'Define a function that reverses the order of words in a sentence and print its result for "the quick brown fox jumps".',
    "word_freq": 'Count word frequencies in "the cat and the hat and the bat sat on the mat" and print the 3 most frequent words with their counts, one "word count" pair per line, most frequent first (ties: first occurrence first).',
    "two_sum": "Write two_sum(nums, target) returning the indices [i, j] of the two numbers that add up to target (scan left to right, return the first pair found). Print the result for ([2,7,11,15], 9) and for ([3,2,4], 6), each on its own line, formatted like [0, 1].",
    "binary_search": "Implement binary search returning the index or -1. Print the results for searching 9 and 4 in [1,3,5,7,9,11,13] on one line separated by a space.",
    "gcd_lcm": "Print gcd(48,18), lcm(4,6) and lcm(21,6) on one line separated by spaces.",
    "transpose": "Transpose the matrix [[1,2,3],[4,5,6]] and print it formatted like [[1, 4], [2, 5], [3, 6]].",
    "count_vowels": 'For each of "Hello World", "Deem language", "rhythm" print the string, a space and the number of vowels (aeiou, case-insensitive) on its own line.',
    "dedupe": "Remove duplicates from [3,1,3,2,1,5,2] keeping the first occurrence order and print the list formatted like [3, 1, 2, 5].",
    "caesar": 'Implement a Caesar cipher for lowercase letters (other characters unchanged). Encode "hello world" with shift 3, then decode it with shift -3 and print both results on one line separated by a space.',
    "merge_sorted": "Merge the sorted lists [1,4,9] and [2,3,10,12] into one sorted list (two-pointer merge) and print it formatted like [1, 2, 3].",
    "moving_average": "Print the moving averages with window 3 of [1.0,2.0,3.0,4.0,5.0,6.0] as a list of floats formatted like [2.0, 3.0, 4.0, 5.0].",
}

# performance tasks: (statement, Python reference that defines the expected output)
PERF = {
    "perf_primes": ("Count the prime numbers below 2000000 using a sieve of Eratosthenes and print the count and the largest prime below 2000000, separated by a space.",
                    "n=2000000\np=[True]*n\np[0]=p[1]=False\ni=2\nwhile i*i<n:\n    if p[i]:\n        for j in range(i*i,n,i): p[j]=False\n    i+=1\nps=[k for k in range(n) if p[k]]\nprint(len(ps), ps[-1])\n"),
    "perf_fib": ("Compute fib(32) with the naive recursive definition fib(0)=0, fib(1)=1, fib(n)=fib(n-1)+fib(n-2) and print it.",
                 "print(2178309)\n"),
    "perf_collatz": ("For every starting number n from 1 to 299999, count the steps of the Collatz sequence until it reaches 1 (n -> n/2 if n is even, else 3n+1). Print the starting number with the most steps and its step count, separated by a space (smallest number on ties).",
                     "best=0\nbn=1\nfor s in range(1,300000):\n    n=s\n    c=0\n    while n!=1:\n        n = n//2 if n%2==0 else 3*n+1\n        c+=1\n    if c>best:\n        best=c\n        bn=s\nprint(bn,best)\n"),
    "perf_sumsq": ("Print the sum of (i*i) mod 7 for all integers i from 0 to 9999999.",
                   "print(sum(i*i%7 for i in range(10000000)))\n"),
}

SYSTEM = {
    "python": "You write Python 3 programs. Output only the code, no explanations, no markdown fences. Print exactly what is asked.",
    "rust": "You write complete Rust programs (with fn main) using only the standard library. Output only the code, no explanations, no markdown fences. Print exactly what is asked.",
}


PACK = {"file": None}


def deem_system():
    if PACK.get("text"):
        return PACK["text"]
    if PACK["file"]:
        return open(PACK["file"], encoding="utf-8").read().strip()
    text = open(os.path.join(ROOT, "docs", "PROMPT_PACK.md"), encoding="utf-8").read()
    return re.search(r"<!-- SYSTEM-PROMPT-START -->(.*?)<!-- SYSTEM-PROMPT-END -->", text, re.S).group(1).strip()


SPENT = {"in": 0, "out": 0}
BUDGET = {"usd": None, "in": 5.0, "out": 20.0}  # $ limit, $ per 1M input / output tokens


# share of generated tokens the model was (almost) sure about: what speculative decoding could skip
CERT = {"on": False, "lang": "", "by": {}}


def spent_usd():
    return SPENT["in"] / 1e6 * BUDGET["in"] + SPENT["out"] / 1e6 * BUDGET["out"]


def chat(base, model, messages, key, temperature, grammar=None):
    if BUDGET["usd"] is not None and spent_usd() >= BUDGET["usd"]:
        sys.exit(f"budget reached: ${spent_usd():.2f} of ${BUDGET['usd']:.2f} (tokens in={SPENT['in']} out={SPENT['out']}); results so far are not saved")
    req_body = {"model": model, "messages": messages, "temperature": temperature, "max_tokens": 1200}
    if grammar:
        req_body["grammar"] = grammar  # llama.cpp server: constrained decoding
    if CERT["on"]:
        req_body["logprobs"] = True  # per-token probability of the chosen token (hypothesis 22)
        req_body["top_logprobs"] = 1
    body = json.dumps(req_body).encode()
    req = urllib.request.Request(base.rstrip("/") + "/chat/completions", data=body, headers={"Content-Type": "application/json", **({"Authorization": "Bearer " + key} if key else {})})
    t0 = time.perf_counter()
    for wait in (2, 5, 15, 30, None):
        try:
            with urllib.request.urlopen(req, timeout=900) as r:
                resp = json.loads(r.read())
            break
        except urllib.error.HTTPError as e:
            body = e.read().decode("utf-8", "replace")[:300]
            if e.code in (429, 500, 502, 503, 529) and wait:
                time.sleep(wait)  # rate limit / overload: retry
                continue
            sys.exit(f"API error {e.code}: {body}")
    dt = time.perf_counter() - t0
    msg = resp["choices"][0]["message"]["content"]
    if CERT["on"]:
        import math
        for tk in ((resp["choices"][0].get("logprobs") or {}).get("content") or []):
            pr = math.exp(tk.get("logprob", -99))
            c = CERT["by"].setdefault(CERT["lang"], [0, 0, 0, 0.0, 0])
            c[0] += 1
            c[1] += pr >= 0.90
            c[2] += pr >= 0.99
            # bits of decision: -log2 p of the chosen token (hypothesis N1); tokens with p < 0.5 are real choices
            c[3] += -tk.get("logprob", 0.0) / math.log(2)
            c[4] += pr < 0.5
    u = resp.get("usage", {})
    SPENT["in"] += u.get("prompt_tokens", 0)
    SPENT["out"] += u.get("completion_tokens", 0)
    return msg, u.get("prompt_tokens", 0), u.get("completion_tokens", 0), dt


def extract(code):
    m = re.search(r"```[a-zA-Z]*\n(.*?)```", code, re.S)
    return (m.group(1) if m else code).strip() + "\n"


def build(lang, code, d, feedback):
    """Compile/check; returns (command to run, error text or None)."""
    if lang == "python":
        p = os.path.join(d, "prog.py")
        open(p, "w", encoding="utf-8", newline="\n").write(code)
        return [sys.executable, p], None
    if lang == "rust":
        p = os.path.join(d, "prog.rs")
        exe = os.path.join(d, "prog.exe")
        open(p, "w", encoding="utf-8", newline="\n").write(code)
        r = subprocess.run([RUSTC, "-O", "-o", exe, p], capture_output=True, text=True, timeout=300)
        if r.returncode != 0:
            return None, r.stderr[-2000:]
        return [exe], None
    p = os.path.join(d, "prog.deem")
    open(p, "w", encoding="utf-8", newline="\n").write(code)
    if feedback == "ai":
        chk = subprocess.run([Deem, "check", "--ai", p], capture_output=True, text=True, timeout=60)
        if chk.returncode != 0:
            return None, (chk.stdout + chk.stderr).strip()
    else:
        chk = subprocess.run([Deem, "check", "--json", p], capture_output=True, text=True, timeout=60)
        if chk.returncode != 0:
            try:
                e = json.loads(chk.stdout)["errors"][0]
                msg = f"error {e['code']} at {e['line']}:{e['col']}: {e['msg']}" + (f". hint: {e['hint']}" if e.get("hint") else "") + (f". expected one of: {' '.join(e['expected'])}" if e.get("expected") else "")
            except Exception:
                msg = chk.stdout + chk.stderr
            return None, msg
    # model-written code runs untrusted: sandbox (only print and stdin) + time/memory/output limits
    return [Deem, "run", "--jit", "--untrusted", "--allow=input", "--timeout=60"] + (["--ai"] if feedback == "ai" else []) + [p], None


def run_cmd(cmd, d, stdin=""):
    t0 = time.perf_counter()
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=60, cwd=d, input=stdin)
    except subprocess.TimeoutExpired:
        return -1, "", "timeout: the program ran longer than 60 seconds", time.perf_counter() - t0
    return r.returncode, r.stdout, (r.stderr or r.stdout)[-1500:], time.perf_counter() - t0


def test_all(cmd, d, tests):
    """None if every (stdin, expected) test passes, else the error shown to the model."""
    for stdin, expected in tests:
        rc, out, e, _ = run_cmd(cmd, d, stdin)
        shown = f"For input:\n{stdin.strip()}\n" if stdin else ""
        if rc != 0:
            return shown + e
        if norm(out) != norm(expected):
            return f"{shown}The program printed:\n{out.strip()[:600]}\nExpected:\n{expected.strip()}"
    return None


def synth_repair(code, example, d):
    """Item D: `deem synth` with only the example the model was shown; the repaired program or None."""
    p = os.path.join(d, "synth.deem")
    open(p, "w", encoding="utf-8", newline="\n").write(code)
    ex = os.path.join(d, "synth_ex.json")
    json.dump([list(example)], open(ex, "w"))
    try:
        r = subprocess.run([Deem, "synth", p, "--examples=" + ex, "--budget=15000"], capture_output=True, text=True, timeout=60)
        out = json.loads(r.stdout.strip().splitlines()[-1])
    except Exception:
        return None
    return out["program"] if out.get("ok") and out.get("edits") else None


def norm(s):
    return s.replace("\r\n", "\n").replace("'", '"').strip()


def solve(args, lang, task, statement, expected, perf):
    """Suite 16: one fixed run, no input."""
    return solve_tests(args, lang, task, statement, [("", expected)], perf)


def solve_tests(args, lang, task, statement, tests, perf):
    """Generate, then run on every (stdin, expected) test; perf times the last test."""
    system = deem_system() if lang == "deem" else SYSTEM[lang]
    msgs = [{"role": "system", "content": system}, {"role": "user", "content": statement}]
    if lang == "deem" and PACK.get("image"):
        # the language description travels as an image (vision tokens instead of text tokens)
        import base64
        b64 = base64.b64encode(open(PACK["image"], "rb").read()).decode()
        msgs = [
            {"role": "system", "content": "You write programs in Deem. Its complete reference is the image in the first message. Output only Deem code, no explanations, no markdown fences."},
            {"role": "user", "content": [{"type": "image_url", "image_url": {"url": "data:image/png;base64," + b64, "detail": "high"}}, {"type": "text", "text": statement}]},
        ]
    rec = {"task": task, "lang": lang, "attempts": 0, "prompt_tokens": 0, "completion_tokens": 0, "gen_seconds": 0.0, "success": False, "errors": []}
    d = tempfile.mkdtemp(prefix="deemllm_")
    for _ in range(args.attempts):
        grammar = open(os.path.join(ROOT, "spec", "deem.gbnf"), encoding="utf-8").read() if args.grammar and lang == "deem" else None
        CERT["lang"] = lang
        reply, pt, ct, dt = chat(args.base, args.model, msgs, args.key, args.temperature, grammar)
        rec["attempts"] += 1
        rec["prompt_tokens"] += pt
        rec["completion_tokens"] += ct
        rec["gen_seconds"] += dt
        code = extract(reply)
        rec.setdefault("codes", []).append(code)
        cmd, err = build(lang, code, d, args.feedback)
        if cmd is not None:
            err = test_all(cmd, d, tests)
        if (cmd is None or err is not None) and lang == "deem" and args.synth:
            # the system tries to repair the program itself (search against the statement's example)
            fixed = synth_repair(code, tests[0], d)
            if fixed is not None:
                cmd2, _ = build(lang, fixed, d, args.feedback)
                if cmd2 is not None and test_all(cmd2, d, tests) is None:
                    rec["synth"] = rec.get("synth", 0) + 1
                    code, cmd, err = fixed, cmd2, None
        if cmd is not None:
            if err is None:
                rec["success"] = True
                rec["final_code"] = code
                rec["code_chars"] = len(code)
                if perf:
                    times = [run_cmd(cmd, d, tests[-1][0])[3] for _ in range(3)]
                    rec["run_seconds"] = round(statistics.median(times), 4)
                break
        rec["errors"].append(err.strip()[:400])
        # same rule for every language: say so when the model resends an identical program
        same = len(rec["codes"]) >= 2 and rec["codes"][-1] == rec["codes"][-2]
        note = "\nYou sent exactly the same program again and it fails the same way: change it." if same else ""
        msgs += [{"role": "assistant", "content": reply}, {"role": "user", "content": "That failed:\n" + err.strip() + note + "\nFix the program. Output only the code."}]
    rec["gen_seconds"] = round(rec["gen_seconds"], 2)
    shutil.rmtree(d, ignore_errors=True)
    return rec


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", default=os.environ.get("DEEM_LLM_BASE", "http://localhost:1234/v1"))
    ap.add_argument("--model", default=os.environ.get("DEEM_LLM_MODEL", "qwen2.5-coder-7b-instruct"))
    ap.add_argument("--key", default=os.environ.get("DEEM_LLM_KEY"))
    ap.add_argument("--attempts", type=int, default=3)
    ap.add_argument("--temperature", type=float, default=0.0)
    ap.add_argument("--langs", default="deem,python,rust")
    ap.add_argument("--tasks", help="comma-separated task ids (default: all of the suite)")
    ap.add_argument("--suite", default="16", choices=["16", "40", "long", "fresh", "indep"], help="16: fixed tasks; 40 / long / fresh: stdin tasks with hidden tests (tasks40.py, tasks_long.py, tasks_fresh.py)")
    ap.add_argument("--feedback", default="human", choices=["human", "ai"])
    ap.add_argument("--grammar", action="store_true", help="constrain Deem generation with spec/deem.gbnf (llama.cpp server)")
    ap.add_argument("--max-usd", type=float, help="stop before spending more than this (estimated from token usage)")
    ap.add_argument("--usd-per-mtok", default="5,20", help="price per 1M input,output tokens used for the estimate (default 5,20 — deliberately high)")
    ap.add_argument("--pack-image", help="send the Deem description as this PNG (vision models), e.g. spec/images/prompt_concepts_768.png")
    ap.add_argument("--split", default="all", choices=["all", "dev", "test"], help="suite 40: which half to run")
    ap.add_argument("--certainty", action="store_true", help="record how many generated tokens had probability >= 0.90 / 0.99 (needs logprobs from the server)")
    ap.add_argument("--synth", action="store_true", help="item D: when a Deem attempt fails, first let `deem synth` repair it by search against the example in the statement (no model tokens)")
    ap.add_argument("--tag", help="label appended to the result file names (e.g. compact)")
    ap.add_argument("--pack", help="Deem system prompt file (default: the pack in docs/PROMPT_PACK.md)")
    ap.add_argument("--retrieve", choices=["r1", "r2"], help="per-task retrieval (retrieve.py): core300 + 2 examples as system prompt, library functions (r1) and 2 similar solved programs (r2) appended to the statement; Deem only")
    args = ap.parse_args()
    CERT["on"] = args.certainty
    PACK["file"] = args.pack
    PACK["image"] = args.pack_image
    if args.retrieve:
        import retrieve as rv
        PACK["text"] = rv.system_pack()
    BUDGET["usd"] = args.max_usd
    BUDGET["in"], BUDGET["out"] = (float(x) for x in args.usd_per_mtok.split(","))
    langs = ["deem" if x == "aix" else x for x in args.langs.split(",")]
    results = []
    if args.suite in ("40", "long", "fresh", "indep"):
        if args.suite == "40":
            from tasks40 import T as SUITE
        elif args.suite == "long":
            from tasks_long import T as SUITE
        elif args.suite == "fresh":
            from tasks_fresh import T as SUITE
        else:
            from tasks_indep import T as SUITE
        by_id = {t["id"]: t for t in SUITE}
        tasks = args.tasks.split(",") if args.tasks else [t["id"] for t in SUITE if args.split in ("all", t["split"])]
        for task in tasks:
            t = by_id[task]
            outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
            tests = [(i + "\n", o) for i, o in zip(t["inputs"], outs)]
            statement = (t["statement"] + "\nRead the input from standard input (one line) and print the answer."
                         + f"\nExample input:\n{t['inputs'][0]}\nExpected output for it:\n{outs[0].strip()}\nThe program is also tested on other inputs.")
            if args.retrieve:
                statement += rv.block(rv.select(t["statement"], exclude=(args.suite, task), mode=args.retrieve))
            for lang in langs:
                r = solve_tests(args, lang, task, statement, tests, t["perf"])
                r["cat"] = t["cat"]
                r["split"] = t["split"]
                results.append(r)
                print(f"{task:<20} {lang:<7} ok={r['success']} attempts={r['attempts']} out_tokens={r['completion_tokens']} gen={r['gen_seconds']}s" + (f" run={r.get('run_seconds')}s" if t["perf"] else ""), flush=True)
    tasks = [] if args.suite != "16" else (args.tasks.split(",") if args.tasks else list(STATEMENTS) + list(PERF))
    for task in tasks:
        if task in PERF:
            statement, ref = PERF[task]
            perf = True
        else:
            statement, ref, perf = STATEMENTS[task], TASKS[task]["py"], False
        expected = subprocess.run([sys.executable, "-c", ref], capture_output=True, text=True).stdout
        for lang in langs:
            r = solve(args, lang, task, statement, expected, perf)
            results.append(r)
            print(f"{task:<16} {lang:<7} ok={r['success']} attempts={r['attempts']} out_tokens={r['completion_tokens']} gen={r['gen_seconds']}s" + (f" run={r.get('run_seconds')}s" if perf else ""), flush=True)
    summary = {}
    for lang in langs:
        rs = [r for r in results if r["lang"] == lang]
        summary[lang] = {
            "success_rate": round(sum(r["success"] for r in rs) / len(rs), 3),
            "first_try_success": round(sum(r["success"] and r["attempts"] == 1 for r in rs) / len(rs), 3),
            "mean_attempts": round(sum(r["attempts"] for r in rs) / len(rs), 2),
            "completion_tokens": sum(r["completion_tokens"] for r in rs),
            "prompt_tokens": sum(r["prompt_tokens"] for r in rs),
            "gen_seconds": round(sum(r["gen_seconds"] for r in rs), 1),
            "total_tokens": sum(r["prompt_tokens"] + r["completion_tokens"] for r in rs),
            "tokens_per_second": round(sum(r["completion_tokens"] for r in rs) / max(sum(r["gen_seconds"] for r in rs), 1e-9), 1),
            **({"sure_tokens_p90": round(CERT["by"][lang][1] / max(CERT["by"][lang][0], 1), 3), "sure_tokens_p99": round(CERT["by"][lang][2] / max(CERT["by"][lang][0], 1), 3),
                "decision_bits": round(CERT["by"][lang][3], 1), "bits_per_token": round(CERT["by"][lang][3] / max(CERT["by"][lang][0], 1), 3),
                "choice_tokens_p_lt_0_5": CERT["by"][lang][4]} if lang in CERT["by"] else {}),
            **{f"solved_{sp}": f"{sum(r['success'] for r in rs if r.get('split') == sp)}/{sum(r.get('split') == sp for r in rs)}" for sp in ("dev", "test") if any(r.get("split") == sp for r in rs)},
        }
    out = os.path.join(ROOT, "benchmarks", "results")
    os.makedirs(out, exist_ok=True)
    data = {"suite": args.suite, "model": args.model, "base": args.base, "temperature": args.temperature, "attempts": args.attempts, "feedback": args.feedback, "grammar": args.grammar, "summary": summary, "results": results}
    slug = re.sub(r"[^A-Za-z0-9._-]+", "_", args.model).strip("_")
    slug = ("" if args.suite == "16" else args.suite + "_") + slug + (f"_{args.tag}" if args.tag else "")
    for name in ("developer.json", f"developer_{slug}.json"):
        with open(os.path.join(out, name), "w", encoding="utf-8") as f:
            json.dump(data, f, indent=1)
    L = [f"# Benchmark C — LLM writes Deem vs Python vs Rust ({args.model})", "", f"Endpoint `{args.base}`, temperature {args.temperature}, up to {args.attempts} attempts with error feedback ({args.feedback} format)" + (", Deem constrained by spec/deem.gbnf" if args.grammar else "") + ".", ""]
    L += ["| metric | " + " | ".join(langs) + " |", "|---|" + "---|" * len(langs)]
    for k in ["success_rate", "solved_dev", "solved_test", "first_try_success", "mean_attempts", "completion_tokens", "prompt_tokens", "total_tokens", "gen_seconds"]:
        if k in summary[langs[0]]:
            L.append(f"| {k} | " + " | ".join(str(summary[l][k]) for l in langs) + " |")
    L += ["", "| task | " + " | ".join(langs) + " |", "|---|" + "---|" * len(langs)]
    for task in dict.fromkeys(r["task"] for r in results):
        cells = []
        for l in langs:
            r = next(x for x in results if x["task"] == task and x["lang"] == l)
            c = f"{'✓' if r['success'] else '✗'} {r['attempts']}× {r['completion_tokens']}tok"
            if "run_seconds" in r:
                c += f" run {r['run_seconds']}s"
            cells.append(c)
        L.append(f"| {task} | " + " | ".join(cells) + " |")
    L += ["", "Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; Deem runs with --jit, Rust with rustc -O, median of 3)."]
    for name in ("developer.md", f"developer_{slug}.md"):
        with open(os.path.join(out, name), "w", encoding="utf-8") as f:
            f.write("\n".join(L) + "\n")
    print(json.dumps(summary, indent=1))
    print(f"tokens in={SPENT['in']} out={SPENT['out']}  estimated cost ${spent_usd():.3f}")


if __name__ == "__main__":
    main()
