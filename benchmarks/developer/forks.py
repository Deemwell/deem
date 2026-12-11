"""B6: harness of forks. A closed-book model answers only short multiple-choice questions (1 letter each);
the harness walks a decision tree per task (level 1 scheme -> level 2 parameters -> level 3 edge cases / output
shape), assembles a Deem program from the chosen fragments and runs it on the task's hidden tests.

  py -3.12 forks.py ask   --round N     # writes lab/runs/b6/questions_N.txt (or the report when nothing is open)
  py -3.12 forks.py apply --round N     # reads lab/runs/b6/answers_N.txt, advances trees, writes questions_{N+1}.txt or report
  py -3.12 forks.py selftest            # harness validation only: builds the designated reference path of every tree
  py -3.12 forks.py reset

A fragment text contains markers <<i>> that later levels fill in; level i is asked only while <<i>> is still present
in the expanded program (so wrong early choices skip questions). The model never sees fragments, only the plain-words
labels. Uses a private copy of the binary: lab/runs/b6/deem.exe.
"""
import legacy
import argparse, json, os, random, re, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
RUN = os.path.join(ROOT, "lab", "runs", "b6")
sys.path.insert(0, HERE)
_argv, sys.argv = sys.argv, ["x"]
import llm_bench as lb  # noqa: E402
from tasks40 import T as _T40  # noqa: E402
sys.argv = _argv


class be:  # the parts of batch_eval this harness needs (batch_eval parses argv at import)
    T = _T40

    @staticmethod
    def tests_of(t):
        outs = [subprocess.run([sys.executable, "-c", t["ref"]], input=i + "\n", capture_output=True, text=True).stdout for i in t["inputs"]]
        return [(i + "\n", o) for i, o in zip(t["inputs"], outs)]

    @staticmethod
    def ntok(s):
        try:
            import tiktoken
            return len(tiktoken.get_encoding("o200k_base").encode(s))
        except Exception:
            return len(s) // 4


sys.argv = _argv
lb.Deem = os.path.join(RUN, "deem.exe")
TASKS = {t["id"]: t for t in be.T}

# Each tree: template + levels; level = (question, [(label, fragment)...], index_of_reference_option)
TREES = {
    "vowel_count": ("<<1>>", [
        ("What overall shape does the program have?", [
            ("Go through the words one by one and make one result entry for each word", "[<<3>> @w:ws]", True),
            ("Go through the words and add everything up into one number", "sum([<<2>> @w:ws])", False),
            ("Go through the words and glue the per-word counts into one string", 'join([str(<<2>>) @w:ws],"")', False)]),
        ("How is the number of vowels in one word w obtained?", [
            ("Count the vowels in w after converting it to lower case", '<<2x>>', False),
            ("Count the vowels in w exactly as written (upper-case vowels do not count)", 'len(chars(w)|?(_ in "aeiou"))', False),
            ("Length of w minus the length of w with its vowels removed, case-insensitive", 'len(w)-len(replace(lower(w),"aeiou",""))', False),
            ("Count the vowels in the reversed w", 'len(chars(rev(lower(w)))|?(_ in "aeiou"))', False)]),
        ("What does one result entry look like?", [
            ("The word and its count as a pair (printed as: word count)", "[w,<<2>>]", True),
            ("The count and then the word as a pair", "[<<2>>,w]", False),
            ("The text word:count", '"{w}:{<<2>>}"', False)]),
    ]),
    "most_common_letter": ("l=<<1>> <<2>>", [
        ("Which characters are the candidates to be counted?", [
            ("Every character of the line, lower-cased, keeping only alphabetic letters", "chars(lower(line))|?isalpha(_)", True),
            ("Every character of the line, lower-cased, including spaces and punctuation", "chars(lower(line))", False),
            ("Only the first character of each word, lower-cased", "ws|:lower(_[0])", False)]),
        ("Which letter is selected among those with the highest count?", [
            ("The alphabetically first among the most frequent", "maxby(sort(unique(l)),\\x.count(l,x))", True),
            ("The alphabetically last among the most frequent", "maxby(rev(sort(unique(l))),\\x.count(l,x))", False),
            ("The one that occurs first in the text among the most frequent", "maxby(unique(l),\\x.count(l,x))", False),
            ("The least frequent one, alphabetically first", "minby(sort(unique(l)),\\x.count(l,x))", False)]),
    ]),
    "word_freq": ("m=<<1>> <<2>>", [
        ("How are word counts obtained?", [
            ("Count how often each distinct word occurs", "freq(ws)", True),
            ("Count each distinct word once (the set of words)", "freq(unique(ws))", False),
            ("Count how often each word length occurs", "freq(ws|:len)", False)]),
        ("How are the words ordered and cut to the top 3?", [
            ("Sort distinct words by count descending, stable (ties keep first occurrence), take 3", "[[k,m[k]] @k:sortby(keys(m),\\k.-m[k])[:3]]<<3>>", True),
            ("Sort distinct words alphabetically, take the first 3", "[[k,m[k]] @k:sort(keys(m))[:3]]<<3>>", False),
            ("Sort distinct words by count ascending, take 3", "[[k,m[k]] @k:sortby(keys(m),\\k.m[k])[:3]]<<3>>", False),
            ("Take the first 3 distinct words in order of first occurrence", "[[k,m[k]] @k:keys(m)[:3]]<<3>>", False)]),
        ("How is each output line written?", [
            ("word, a space, count", "", True),
            ("word, a colon, count", "|:\"{_[0]}:{_[1]}\"", False),
            ("count, a space, word", "|:[_[1],_[0]]", False)]),
    ]),
    "two_sum": ("<<2>> r=<<1>>|?a[_[0]]+a[_[1]]==t <<3>>", [
        ("How are the candidate index pairs generated?", [
            ("For every i, every j after it (i<j), i the outer loop", "[[i,j] @i:0..<len(a) @j:i+1..<len(a)]", True),
            ("For every j, every i before it, j the outer loop", "[[i,j] @j:0..<len(a) @i:0..<j]", False),
            ("Every ordered pair of indices including i=j", "[[i,j] @i:0..<len(a) @j:0..<len(a)]", False)]),
        ("How is the input split into target t and list a?", [
            ("The first number is the target, the rest is the list", "t,*a=nums", True),
            ("The last number is the target, the rest is the list", "*a,t=nums", False),
            ("The first number is the target and the list is all numbers including it", "t=nums[0] a=nums", False)]),
        ("What is printed at the end?", [
            ("The first found pair, or none when there is none", 'r?r[0]:"none"', True),
            ("The first found pair (no special case for none)", "r[0]", False),
            ("The last found pair, or none when there is none", 'r?r[-1]:"none"', False)]),
    ]),
    "median": ("s=<<1>> n=len(s) <<2>>", [
        ("How is the list prepared?", [
            ("Sort ascending", "sort(nums)", True),
            ("Sort descending", "rev(sort(nums))", False),
            ("Leave in input order", "nums", False)]),
        ("How is the median computed from sorted s of length n?", [
            ("Middle element if n odd, floor of the mean of the two middle elements if n even", "n%2==1?s[n/2]:(s[n/2-1]+s[n/2])/2", True),
            ("Always the element at position n/2 (upper middle)", "s[n/2]", False),
            ("Always the mean of the elements at n/2-1 and n/2", "(s[n/2-1]+s[n/2])/2", False),
            ("Middle element if n odd, real-number mean of the two middle ones if n even", "n%2==1?s[n/2]:float(s[n/2-1]+s[n/2])/2", False)]),
    ]),
    "moving_avg": ("<<3>> <<1>>", [
        ("Which scheme produces the windows?", [
            ("Sliding windows of k consecutive values, then a reduction of each window", "[<<2>> @w:window(a,k)]", True),
            ("Non-overlapping chunks of k values, then a reduction of each chunk", "[<<2>> @w:chunks(a,k)]", False),
            ("Prefix sums only, one average per position", "[<<2>> @w:[a[:i] @i:1..len(a)]]", False)]),
        ("How is one window w reduced?", [
            ("Integer (floor) average: sum divided by k", "sum(w)/k", True),
            ("Real-number average, sum divided by k", "float(sum(w))/k", False),
            ("Sum divided by the whole list length", "sum(w)/len(a)", False),
            ("The maximum of the window", "max(w)", False)]),
        ("How is the input split into k and list a?", [
            ("The first number is k, the rest is the list", "k,*a=nums", True),
            ("The last number is k, the rest is the list", "*a,k=nums", False),
            ("The first number is k and the list contains all numbers including k", "k=nums[0] a=nums", False)]),
    ]),
    "collatz_steps": ("n=<<3>> <<1>>", [
        ("Which scheme counts the steps?", [
            ("Count how many times a step can be applied while the value is not 1", "steps(n,\\x.x!=1,\\x.<<2>>)", True),
            ("Apply the step function exactly 100 times and report the final value", "iter(n,100,\\x.<<2>>)", False),
            ("A loop updating the value and a counter until the value is 1", "x=n c=0 while x>1{x=<<2>> c+=1} c", False)]),
        ("What is the step function applied to x?", [
            ("x/2 if x is even, otherwise 3x+1", "x%2==0?x/2:3*x+1", True),
            ("x/2 if x is even, otherwise 3x", "x%2==0?x/2:3*x", False),
            ("x/2 if x is odd, otherwise 3x+1", "x%2==1?x/2:3*x+1", False)]),
        ("Where does the start value n come from?", [
            ("The first integer of the input line", "nums[0]", True),
            ("The number of words in the input line", "len(ws)", False),
            ("The length of the input line as text", "len(line)", False)]),
    ]),
    "second_largest": ("u=<<1>> <<3>>", [
        ("How is the list prepared?", [
            ("Sort the distinct values ascending", "sort(unique(nums))", True),
            ("Sort all values ascending (duplicates kept)", "sort(nums)", False),
            ("Sort the distinct values descending", "rev(sort(unique(nums)))", False)]),
        ("Which element of u is picked?", [
            ("The second from the end", "u[-2]", True),
            ("The second from the start", "u[1]", False),
            ("The last one", "u[-1]", False)]),
        ("When is the answer none?", [
            ("When u has fewer than 2 elements", 'len(u)>1?<<2>>:"none"', True),
            ("When u has fewer than 3 elements", 'len(u)>2?<<2>>:"none"', False),
            ("Never: no special case", "<<2>>", False)]),
    ]),
    "rotate": ("<<3>> <<1>>", [
        ("Which scheme rotates?", [
            ("A ready-made rotate-right operation on the list by k", "rotate(a,k)", True),
            ("Cut the list at a position computed from k and put the pieces in the other order", "n=len(a) j=<<2>> a[n-j:]+a[:n-j]", False),
            ("Move the last element to the front, repeated k times", "iter(a,k,\\x.[x[-1]]+x[:-1])", False)]),
        ("How is the cut point j computed from k and list length n?", [
            ("k modulo n", "k%n", True),
            ("k as is", "k", False),
            ("n minus k modulo n", "n-k%n", False)]),
        ("How is the input split into k and list a?", [
            ("The first number is k, the rest is the list", "k,*a=nums", True),
            ("The last number is k, the rest is the list", "*a,k=nums", False),
            ("k is 1 and the list is all the numbers", "k=1 a=nums", False)]),
    ]),
    "histogram": ("<<2>> [[\"{k}:{m[k]}\"] @k:<<3>>]", [
        ("What identifies the bucket of a value x?", [
            ("x integer-divided by 10, times 10 (the bucket start)", "x/10*10", True),
            ("x integer-divided by 10 (the bucket number)", "x/10", False),
            ("x modulo 10 (the last digit)", "x%10", False)]),
        ("How are values counted per bucket?", [
            ("A table from bucket to count, adding one for every value", "m=[:] @x:nums{m[<<1>>]+=1}", True),
            ("The frequency table of the list of bucket identifiers", "m=freq([<<1>> @x:nums])", False),
            ("A table from bucket to the sum of values in it", "m=[:] @x:nums{m[<<1>>]+=x}", False)]),
        ("In which order are the buckets printed?", [
            ("Increasing by bucket", "sort(keys(m))", True),
            ("In the order the buckets first appear in the input", "keys(m)", False),
            ("Decreasing by bucket", "rev(sort(keys(m)))", False)]),
    ]),
}
# helper shared fragment (vowel test after lower-casing)
VOWEL = 'len(chars(lower(w))|?(_ in "aeiou"))'
TREES["vowel_count"][1][1] = (TREES["vowel_count"][1][1][0], [
    (TREES["vowel_count"][1][1][1][0][0], VOWEL, True)] + TREES["vowel_count"][1][1][1][1:])
TREES["vowel_count"] = (TREES["vowel_count"][0], [
    TREES["vowel_count"][1][0],
    (TREES["vowel_count"][1][1][0], TREES["vowel_count"][1][1][1]),
    (TREES["vowel_count"][1][2][0], TREES["vowel_count"][1][2][1])])
# normalise: every level is (question, [(label, frag, is_reference)])
def _norm(tree):
    tpl, lv = tree
    out = []
    for q, opts in lv:
        out.append((q, [(o[0], o[1], o[2] if len(o) > 2 else False) for o in opts]))
    return tpl, out
TREES = {k: _norm(v) for k, v in TREES.items()}
# level 2 of vowel_count: the first option (reference) is the lower-case count
for _k, (_t, _lv) in TREES.items():
    for _q, _o in _lv:
        if not any(r for _, _, r in _o):
            _o[0] = (_o[0][0], _o[0][1], True)


def order(task, lvl, n):
    idx = list(range(n))
    random.Random(f"{task}/{lvl}").shuffle(idx)
    return idx   # displayed position p shows option idx[p]


def expand(task, choices):
    tpl, lv = TREES[task]
    code = tpl
    for _ in range(8):
        for i, (q, opts) in enumerate(lv, 1):
            if str(i) in choices:
                code = code.replace(f"<<{i}>>", opts[choices[str(i)]][1])
    return code


def next_level(task, choices):
    """The next level to ask: the lowest i not yet answered whose marker is still in the program; None when done."""
    tpl, lv = TREES[task]
    code = expand(task, choices)
    for i in range(1, len(lv) + 1):
        if str(i) not in choices and f"<<{i}>>" in code:
            return i
    return None


def run_tests(task, code):
    t = TASKS[task]
    d = tempfile.mkdtemp(prefix="b6_")
    cmd, err = lb.build("deem", code, d, "human")
    if cmd is None:
        return False, err
    err = lb.test_all(cmd, d, be.tests_of(t))
    return err is None, err


def load():
    p = os.path.join(RUN, "state.json")
    if os.path.exists(p):
        return json.load(open(p, encoding="utf-8"))
    return {"round": 0, "stats": {"questions": 0, "answer_tokens": 0, "answer_tokens_with_format": 0, "question_file_tokens": 0},
            "tasks": {k: {"choices": {}, "status": "open", "asked": 0} for k in TREES}}


def save(st):
    json.dump(st, open(os.path.join(RUN, "state.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)


def finalize_ready(st):
    for k, v in st["tasks"].items():
        if v["status"] == "open" and next_level(k, v["choices"]) is None:
            v["code"] = expand(k, v["choices"])
            ok, err = run_tests(k, v["code"])
            v["status"] = "solved" if ok else "failed"
            if not ok:
                v["error"] = (err or "")[:200]


FORMAT = ("ANSWER FORMAT: for every task write a line `=== task_id ===` followed by the letter(s) of your chosen option(s), "
          "one letter per question in the order asked, separated by spaces. Nothing else (no explanations).\n"
          "Example:\n=== some_task ===\nB\n")


def cmd_ask(rnd, st):
    parts = []
    n = 0
    for k, v in st["tasks"].items():
        if v["status"] != "open":
            continue
        lvl = next_level(k, v["choices"])
        if lvl is None:
            continue
        t = TASKS[k]
        q, opts = TREES[k][1][lvl - 1]
        idx = order(k, lvl, len(opts))
        prev = ""
        if v["choices"]:
            prev = "Already decided: " + "; ".join(TREES[k][1][int(i) - 1][1][c][0] for i, c in sorted(v["choices"].items())) + "\n"
        lines = [f"=== {k} ===", "Task: " + t["statement"] + f" (example input: {t['inputs'][0]})", prev + f"Question: {q}"]
        for p, oi in enumerate(idx):
            lines.append(f"{chr(65 + p)}) {opts[oi][0]}")
        parts.append("\n".join(lines))
        n += 1
        v["pending"] = lvl
    if not parts:
        return False
    head = (f"ROUND {rnd}. You are choosing among design options for small programs. For each task below answer the ONE "
            "multiple-choice question with its letter only.\n" + FORMAT + "\n")
    text = head + "\n\n".join(parts) + "\n"
    open(os.path.join(RUN, f"questions_{rnd}.txt"), "w", encoding="utf-8", newline="\n").write(text)
    st["round"] = rnd
    st["stats"]["questions"] += n
    st["stats"]["question_file_tokens"] += be.ntok(text)
    st.setdefault("rounds", {})[str(rnd)] = {"questions": n}
    return True


def cmd_apply(rnd, st):
    txt = open(os.path.join(RUN, f"answers_{rnd}.txt"), encoding="utf-8").read()
    ans = {}
    for m in re.finditer(r"^=== *(\S+?) *===\s*\n(.*?)(?=^=== |\Z)", txt, re.S | re.M):
        ans[m.group(1)] = re.findall(r"\b([A-Z])\b", m.group(2))
    st["stats"]["answer_tokens_with_format"] += be.ntok(txt)
    letters = 0
    for k, v in st["tasks"].items():
        lvl = v.pop("pending", None)
        if v["status"] != "open" or lvl is None:
            continue
        a = ans.get(k)
        opts = TREES[k][1][lvl - 1][1]
        if not a or ord(a[0]) - 65 >= len(opts):
            v["status"], v["error"] = "failed", "no or invalid answer in round %d" % rnd
            continue
        letters += 1
        v["asked"] += 1
        idx = order(k, lvl, len(opts))
        v["choices"][str(lvl)] = idx[ord(a[0]) - 65]
    st["stats"]["answer_tokens"] += letters
    finalize_ready(st)


def report(st):
    res = {}
    for name in ("c0", "p1"):
        r = json.load(open(legacy.rp(os.path.join(ROOT, "benchmarks", "results", f"developer_40_step1_{name}_batch_deem.json")), encoding="utf-8"))
        res[name] = {x["task"]: x for x in r["results"]}
    ids = list(TREES)
    rows, solved = [], 0
    for k in ids:
        v = st["tasks"][k]
        solved += v["status"] == "solved"
        rows.append({"task": k, "status": v["status"], "questions": v["asked"], "code": v.get("code"), "error": v.get("error"),
                     "c0_tokens": res["c0"][k]["completion_tokens"], "p1_tokens": res["p1"][k]["completion_tokens"],
                     "c0_ok": res["c0"][k]["success"], "p1_ok": res["p1"][k]["success"]})
    out = {"solved": f"{solved}/{len(ids)}", "stats": st["stats"], "rounds": st.get("rounds"), "c0_tokens": sum(r["c0_tokens"] for r in rows),
           "p1_tokens": sum(r["p1_tokens"] for r in rows), "rows": rows}
    json.dump(out, open(os.path.join(RUN, "report.json"), "w", encoding="utf-8"), indent=1, ensure_ascii=False)
    print(json.dumps({k: v for k, v in out.items() if k != "rows"}, ensure_ascii=False))
    for r in rows:
        print(r["task"], r["status"], r["questions"], r["c0_tokens"], r["p1_tokens"], (r["code"] or "")[:100].replace("\n", " "), r["error"] or "")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["ask", "apply", "selftest", "reset", "report"])
    ap.add_argument("--round", type=int, default=1)
    a = ap.parse_args()
    if a.cmd == "reset":
        for f in os.listdir(RUN):
            if f.startswith(("questions_", "answers_", "state", "report")):
                os.remove(os.path.join(RUN, f))
        return
    if a.cmd == "selftest":   # harness validation: the designated reference path must solve every tree
        for k, (tpl, lv) in TREES.items():
            ch = {}
            while (i := next_level(k, ch)) is not None:
                ch[str(i)] = [r for _, _, r in lv[i - 1][1]].index(True)
            code = expand(k, ch)
            ok, err = run_tests(k, code)
            print(k, "OK" if ok else "FAIL", code.replace("\n", " "), "" if ok else err)
        return
    st = load()
    if a.cmd == "report":
        return report(st)
    if a.cmd == "ask":
        if not cmd_ask(a.round, st):
            report(st)
        save(st)
        return
    cmd_apply(a.round, st)
    if cmd_ask(a.round + 1, st):
        print(f"next: lab/runs/b6/questions_{a.round + 1}.txt")
    else:
        report(st)
    save(st)


if __name__ == "__main__":
    main()
