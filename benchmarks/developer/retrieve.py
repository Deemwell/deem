"""Retrieval of library functions and similar solved programs for Deem prompts (lab step 4core_retrieval, arms R1/R2).

No model is involved. A table "statement word -> library functions" is built from the dev-split tasks of all three
suites (tasks40, tasks_fresh, tasks_indep) and the programs that solved them (step1_c0 and final_sonnet batch runs).
For a task, select(...) returns 5-8 library functions (with the signature text of spec/prompt_step9.txt) and, for R2, the
2 nearest solved dev programs by statement similarity (TF-IDF cosine). A task never sees itself: dev tasks are
retrieved leave-one-out; test tasks only ever use dev data.

  py -3.12 benchmarks/developer/retrieve.py            # recall report on the test split (and leave-one-out on dev)
"""
import legacy
import json
import math
import os
import re
import sys
from collections import Counter, defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)

SUITES = {"40": "tasks40", "fresh": "tasks_fresh", "indep": "tasks_indep"}
RESULTS = os.path.join(ROOT, "benchmarks", "results")
MAX_FUNCS, MIN_FUNCS = 8, 5

# ---------------------------------------------------------------- library descriptions (spec/prompt_step9.txt)
LABELS = {"text", "numbers", "sequences", "graphs", "grids", "parsing"}
STOP = {"numbers/words/symbols", "neighbours", "in-bounds", "anagram", "key", "smallest", "first", "cycle", "if", "each",
        "sorted", "clockwise", "equal", "grouped", "adjacent", "impossible", "directed", "all", "length",
        "longest", "increasing", "levenshtein", "floor", "floors", "index", "bad", "open", "balanced", "split", "on",
        "any", "of", "the", "chars", "is", "are", "than", "and", "or", "in", "to"}


def _toks(line):
    out, cur, depth = [], "", 0
    for ch in line:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == " " and depth <= 0:
            if cur:
                out.append(cur)
            cur = ""
            depth = 0
        else:
            cur += ch
    if cur:
        out.append(cur)
    return out


def load_library():
    """-> (ordered dict name -> description text as in step9)."""
    lines = open(os.path.join(ROOT, "spec", "prompt_step9.txt"), encoding="utf-8").read().splitlines()
    lib = {}
    for ln in lines:
        for pre in ("Library:", "Algorithms (use them instead of writing the algorithm):", "More algorithms:"):
            if ln.startswith(pre):
                body = ln[len(pre):].strip()
                cur = None
                for tk in _toks(body):
                    m = re.match(r"^([a-z][a-z0-9]*)(\(.*\))?(->.*)?$", tk)
                    if m and tk not in STOP and m.group(1) not in STOP and tk not in LABELS and (m.group(2) or tk in KNOWN_BARE):
                        cur = m.group(1)
                        lib[cur] = tk
                    elif cur is not None and tk not in LABELS and not tk.startswith("(edges"):
                        lib[cur] += " " + tk
    if GAP:
        lib.update(GAP_LIB)
    return lib


# bare (no parentheses) library names in the Library line
KNOWN_BARE = {"words", "ints", "freq", "unique", "mean", "median", "maxsub", "transpose", "isprime", "digits", "primes",
              "isprime", "ispal", "akey", "roman", "unroman", "caesar", "factors", "divisors", "binom", "isqrt", "modpow",
              "fib", "lis", "lcs", "edit", "knap", "ways", "mincoins", "runs", "pairs", "argmax", "argmin", "mergeiv",
              "subsets", "adj", "topo", "comps", "dfs", "near8", "rot90", "spiral", "det", "cells", "regions", "calc",
              "rpn", "unmatched", "rle", "unrle", "wraptext", "tokens", "count", "zip", "flatten", "chunks", "groupby",
              "maxby", "minby", "grid", "fill2", "near4", "bfs", "dijkstra", "mmul", "perms", "combos", "parts", "top",
              "prefix", "window", "rotate", "merge", "bsearch", "gcd", "lcm", "base", "fadd", "fsub", "fmul", "fdiv"}
# (refind, fmtf, monthgrid have parentheses in the Library line, so they need no entry in KNOWN_BARE)


# General-purpose keyword gloss for every library function (what a user would call the thing the function does).
# Written once from the function semantics, not from any task statement.
GLOSS = {
    "parts": "split separator delimiter date time colon dash comma tokenize field", "words": "word sentence text",
    "ints": "integer number parse extract", "freq": "frequency count occurrence most common histogram",
    "top": "most frequent top k common ranking", "unique": "distinct unique duplicate remove second largest",
    "mean": "average mean", "median": "median middle", "prefix": "prefix cumulative running sum partial",
    "window": "window sliding consecutive subarray contiguous k", "maxsub": "maximum subarray contiguous largest sum kadane",
    "transpose": "transpose matrix rows columns", "rotate": "rotate shift cyclic left right", "merge": "merge sorted two lists",
    "bsearch": "binary search sorted index target", "gcd": "greatest common divisor gcd", "lcm": "least common multiple lcm",
    "digits": "digit digits decimal sum of digits", "base": "base binary hexadecimal octal radix convert", "isprime": "prime primality",
    "primes": "prime primes sieve", "tokens": "token tokenize lexer expression", "count": "count occurrences number of",
    "zip": "pair together parallel two lists", "flatten": "flatten nested lists", "chunks": "chunk group pieces blocks every k",
    "groupby": "group by key category bucket", "maxby": "largest by key best maximum element", "minby": "smallest by key minimum element",
    "grid": "grid map board maze rows characters cells", "fill2": "table matrix two-dimensional dp initialize",
    "near4": "neighbour adjacent up down left right grid", "bfs": "shortest path steps breadth first graph maze distance unweighted",
    "dijkstra": "dijkstra weighted shortest path cost distance", "mmul": "matrix multiplication multiply product",
    "perms": "permutation permutations ordering arrangement", "combos": "combination combinations choose",
    "rle": "run-length compress encode runs", "unrle": "run-length decompress decode expand", "ispal": "palindrome reads same",
    "akey": "anagram anagrams letters sorted", "wraptext": "wrap line width justify paragraph", "roman": "roman numeral",
    "unroman": "roman numeral parse", "caesar": "caesar cipher shift letters alphabet rotate encrypt decrypt",
    "factors": "prime factorization factors factorize", "divisors": "divisor divisors factor", "binom": "binomial coefficient choose pascal combinations",
    "isqrt": "integer square root", "modpow": "modular exponent power modulo remainder pow", "fib": "fibonacci",
    "lis": "longest increasing subsequence", "lcs": "longest common subsequence", "edit": "edit distance levenshtein",
    "knap": "knapsack capacity weight value", "ways": "ways number of ways coin change amount", "mincoins": "minimum coins change amount",
    "runs": "run consecutive equal streak", "pairs": "adjacent consecutive pairs neighbours difference", "argmax": "index of maximum position largest",
    "argmin": "index of minimum position smallest", "mergeiv": "interval intervals overlapping merge meeting", "subsets": "subset subsets power set",
    "adj": "adjacency graph edges neighbours", "topo": "topological order dependencies prerequisites dag", "comps": "connected components groups friends graph",
    "dfs": "depth first graph search reachable", "near8": "eight neighbours diagonal grid", "rot90": "rotate matrix ninety degrees clockwise",
    "spiral": "spiral matrix order", "det": "determinant matrix", "cells": "cells positions grid coordinates of",
    "regions": "regions islands components flood fill connected grid", "calc": "evaluate expression arithmetic parentheses calculator",
    "rpn": "reverse polish postfix notation", "unmatched": "bracket brackets balanced parentheses matching",
    "refind": "regex regular expression pattern match finditer findall re group lexer lexical lexeme tokenizer token identifier keyword scan scanner extract search",
    "fmtf": "format float decimal places precision round digits after point 2f fixed",
    "monthgrid": "calendar month weeks monthcalendar weekday days of month grid first day",
    "weekday": "weekday day of week date calendar month leap monday sunday which day",
    "dayname": "day name of week date calendar monday tuesday sunday weekday",
    "mdays": "days in month number of days calendar month leap february",
    "isleap": "leap year calendar february divisible",
    "frac": "fraction rational exact numerator denominator Bernoulli",
    "fadd": "fraction rational exact numerator denominator Bernoulli",
    "fsub": "fraction rational exact numerator denominator Bernoulli",
    "fmul": "fraction rational exact numerator denominator Bernoulli",
    "fdiv": "fraction rational exact numerator denominator Bernoulli",
    "fsum": "fraction rational exact numerator denominator Bernoulli",
    "fstr": "fraction rational exact numerator denominator Bernoulli",
}

# Gap pack (step 7gap_core): functions named in spec/prompt_step9_gap.txt that the library lines do not list, plus a few more
# general keywords for existing functions. Active only after set_gap(True), so r1/r2/r3/py2 stay unchanged without the gap pack.
GAP = False
GAP_LIB = {"find": "find(xs,x) (-1 if absent)", "vals": "vals(m)", "prod": "prod(xs)", "round": "round(x)",
           "any": "any(xs,f)", "all": "all(xs,f)", "starts": "starts(s,p)", "ends": "ends(s,p)"}
GAP_GLOSS = {
    "find": "find index position location where first occurrence element", "vals": "values map dictionary entries",
    "prod": "product multiply all", "round": "round nearest rounding", "any": "any exists some element satisfies",
    "all": "all every element satisfies", "starts": "starts begins prefix beginning", "ends": "ends suffix ending",
    "freq": "mode", "top": "mode", "base": "octal", "divisors": "perfect proper",
}


def set_gap(on):
    global GAP
    if GAP != bool(on):
        GAP = bool(on)
        _cache.pop("data", None)


# ---------------------------------------------------------------- text helpers
WORD = re.compile(r"[a-z]+")
COMMON = set("the a an of in on to and or is are be for from with each that this it its as at by if then than not no "
             "any all given one line print read input standard output answer program tested also other inputs example "
             "expected which what how many number numbers integers integer text words word string their there are "
             "same first last two".split())


def stem(w):
    for suf in ("ings", "ing", "ies", "es", "ed", "s"):
        if w.endswith(suf) and len(w) - len(suf) >= 3:
            return w[:-len(suf)]
    return w


def words_of(statement):
    # only the task statement itself: cut the harness sentences if a full prompt statement is given
    s = statement.split("\nRead the input")[0].lower()
    return [stem(w) for w in WORD.findall(s) if w not in COMMON and len(w) > 1]


def strip_strings(code):
    return re.sub(r'"(?:[^"\\]|\\.)*"', '""', code)


def used_funcs(code, lib):
    ids = set(re.findall(r"\b[a-z][a-z0-9]*\b", strip_strings(code)))
    return {f for f in lib if f in ids}


# ---------------------------------------------------------------- data
_cache = {}


def _tasks(suite):
    mod = __import__(SUITES[suite])
    return mod.T


def load_data():
    """records: dict (suite,id) -> {statement, split, progs: [code...]  (c0 first, then final_sonnet)}"""
    if "data" in _cache:
        return _cache["data"]
    lib = load_library()
    rec = {}
    for s in SUITES:
        sol = defaultdict(list)
        for tag in ("step1_c0", "final_sonnet"):
            p = legacy.rp(os.path.join(RESULTS, f"developer_{s}_{tag}_batch_deem.json"))
            if not os.path.exists(p):
                continue
            for r in json.load(open(p, encoding="utf-8"))["results"]:
                if r["success"] and r["codes"]:
                    sol[r["task"]].append((tag, r["codes"][-1].strip()))
        pysol = {}  # py2: solved programs of the best Python arm (Sonnet pymax)
        pp = os.path.join(RESULTS, f"developer_{s}_final_sonnet_pymax_batch_python.json")
        if os.path.exists(pp):
            for r in json.load(open(pp, encoding="utf-8"))["results"]:
                if r["success"] and r["codes"]:
                    pysol[r["task"]] = r["codes"][-1].strip()
        for t in _tasks(s):
            progs = [c for _, c in sol.get(t["id"], [])]
            c0 = [c for tag, c in sol.get(t["id"], []) if tag == "step1_c0"]
            rec[(s, t["id"])] = {"statement": t["statement"], "split": t["split"], "progs": progs, "c0": c0, "py": pysol.get(t["id"]),
                                 "funcs": set().union(*[used_funcs(c, lib) for c in progs]) if progs else set(),
                                 "c0funcs": set().union(*[used_funcs(c, lib) for c in c0]) if c0 else set()}
    _cache["data"] = (lib, rec)
    return _cache["data"]


# ---------------------------------------------------------------- table + scoring
def build_table(exclude=None):
    """table[word][func] = number of dev tasks containing word whose solved programs use func; df[word]; ndev."""
    lib, rec = load_data()
    dev = [(k, v) for k, v in rec.items() if v["split"] == "dev" and k != exclude and v["progs"]]
    df, tab = Counter(), defaultdict(Counter)
    fcount = Counter()
    for k, v in dev:
        ws = set(words_of(v["statement"]))
        for w in ws:
            df[w] += 1
            for f in v["funcs"]:
                tab[w][f] += 1
        for f in v["funcs"]:
            fcount[f] += 1
    return {"tab": tab, "df": df, "n": len(dev), "fcount": fcount, "dev": dev}


def desc_words(f, lib):
    # words of the function's own name/description that may appear in a statement
    txt = re.sub(r"\(.*?\)", " ", lib[f].lower()) + " " + GLOSS.get(f, "") + (" " + GAP_GLOSS.get(f, "") if GAP else "")
    ws = {stem(w) for w in WORD.findall(txt) if w not in COMMON and len(w) > 2}
    ws.add(stem(f))
    return ws


# hand-free aliases are avoided on purpose: only name/description overlap plus the learned table
def score_funcs(statement, table, lib):
    ws = set(words_of(statement))
    n = table["n"]
    sc = Counter()
    for w in ws:
        d = table["df"].get(w, 0)
        if d:
            idf = math.log(1 + n / d)
            for f, c in table["tab"][w].items():
                sc[f] += idf * c / (d + 1.0)  # P(f | w), shrunk
    stmt_raw = statement.lower()
    for f in lib:
        dw = desc_words(f, lib)
        hit = ws & dw
        if hit:
            sc[f] += 0.9 * len(hit)
        # function name occurring inside a statement word (palindrome ~ ispal is not caught; prefix/sub-string of name is)
        for w in ws:
            if len(w) >= 3 and len(f) >= 3 and (w in f or w.startswith(f)):
                sc[f] += 0.9
    return sc


def select_funcs(statement, table, lib):
    sc = score_funcs(statement, table, lib)
    ranked = [f for f, v in sc.most_common() if v >= 0.35]
    out = ranked[:MAX_FUNCS]
    if len(out) < MIN_FUNCS:  # pad with the most common functions of the dev programs
        for f, _ in table["fcount"].most_common():
            if f not in out:
                out.append(f)
            if len(out) >= MIN_FUNCS:
                break
    return out


# ---------------------------------------------------------------- nearest solved programs
def _vec(ws, idf):
    c = Counter(ws)
    v = {w: (1 + math.log(n)) * idf.get(w, 0) for w, n in c.items()}
    nrm = math.sqrt(sum(x * x for x in v.values())) or 1
    return {w: x / nrm for w, x in v.items()}


def nearest(statement, table, k=2):
    dev = table["dev"]
    n = len(dev)
    docs = [(key, words_of(v["statement"])) for key, v in dev]
    df = Counter(w for _, ws in docs for w in set(ws))
    idf = {w: math.log(1 + n / d) for w, d in df.items()}
    q = _vec(words_of(statement), idf)
    sims = []
    for (key, ws), (_, v) in zip(docs, dev):
        dv = _vec(ws, idf)
        sims.append((sum(x * dv.get(w, 0) for w, x in q.items()), key, v))
    sims.sort(key=lambda x: -x[0])
    out = []
    for s, key, v in sims[:k]:
        prog = (v["c0"] or v["progs"])[0]
        out.append({"key": key, "sim": round(s, 3), "statement": v["statement"], "program": prog})
    return out


def nearest_py(statement, exclude=None, k=2):
    """py2: the k nearest dev tasks (same TF-IDF similarity as R2) with the Python pymax solution; no Deem code."""
    _, rec = load_data()
    dev = [(key, v) for key, v in rec.items() if v["split"] == "dev" and key != exclude and v["py"]]
    n = len(dev)
    docs = [(key, words_of(v["statement"])) for key, v in dev]
    df = Counter(w for _, ws in docs for w in set(ws))
    idf = {w: math.log(1 + n / d) for w, d in df.items()}
    q = _vec(words_of(statement), idf)
    sims = sorted(((sum(x * _vec(ws, idf).get(w, 0) for w, x in q.items()), key, v) for (key, ws), (_, v) in zip(docs, dev)),
                  key=lambda x: -x[0])
    return [{"key": key, "sim": round(s, 3), "statement": v["statement"], "program": v["py"]} for s, key, v in sims[:k]]


def _clauses(expr):
    """split an example expression on top-level && (outside strings/brackets)."""
    out, cur, depth, ins, i = [], "", 0, False, 0
    while i < len(expr):
        ch = expr[i]
        if ins:
            cur += ch
            if ch == "\\" and i + 1 < len(expr):
                cur += expr[i + 1]
                i += 1
            elif ch == '"':
                ins = False
        elif ch == '"':
            ins = True
            cur += ch
        elif expr.startswith("&&", i) and depth == 0:
            out.append(cur.strip())
            cur = ""
            i += 1
        else:
            depth += 1 if ch in "([{" else -1 if ch in ")]}" else 0
            cur += ch
        i += 1
    if cur.strip():
        out.append(cur.strip())
    return out


def usage_examples():
    """name -> first single clause of a `//>` example in std/concepts.deem that starts with a call of name (cached)."""
    if "ex" in _cache:
        return _cache["ex"]
    ex = {}
    for ln in open(os.path.join(ROOT, "std", "concepts.deem"), encoding="utf-8").read().splitlines():
        if not ln.startswith("//>"):
            continue
        for c in _clauses(ln[3:].strip()):
            m = re.match(r"^!?([a-z][a-z0-9]*)\(", c)
            if m:
                n = m.group(1)
                if n not in ex:  # first example = the canonical one
                    ex[n] = c
    _cache["ex"] = ex
    return ex


def select(statement, exclude=None, mode="r1"):
    """exclude = (suite, task id) of the task itself (dev tasks are retrieved leave-one-out)."""
    if mode == "py2":
        return {"funcs": [], "lines": [], "similar": nearest_py(statement, exclude, 2)}
    lib, _ = load_data()
    table = build_table(exclude)
    fs = select_funcs(statement, table, lib)
    if mode in ("r3", "r4"):  # R3: more context -- up to 12 functions and 4 nearest solved programs
        sc = score_funcs(statement, table, lib)
        for f, v in sc.most_common():
            if len(fs) >= 12 or v < 0.2:
                break
            if f not in fs:
                fs.append(f)
    res = {"funcs": fs, "lines": [lib[f] for f in fs]}
    if mode == "r4":  # R4: r3 + one short usage example (from std/concepts.deem //> lines) after each function
        res["lines"] = [lib[f] + (" e.g. " + usage_examples().get(f) if usage_examples().get(f) else "") for f in fs]
    if mode in ("r2", "r3", "r4"):
        res["similar"] = nearest(statement, table, k=4 if mode in ("r3", "r4") else 2)
    return res


def block(sel):
    """text appended to a task statement in the batch file."""
    s = ("\nUseful functions: " + "; ".join(sel["lines"]) + ".") if sel["lines"] else ""
    if sel.get("similar"):
        s += "\nSimilar solved tasks:"
        for e in sel["similar"]:
            s += "\n- " + e["statement"].strip() + "\n  Program: " + e["program"]
    return s


def system_pack(gap=False):
    """core300 + 2 density examples of step9 (gap=True: the same from the gap copies of both files)."""
    sfx = "_gap" if gap else ""
    core = open(os.path.join(ROOT, "spec", f"prompt_core300{sfx}.txt"), encoding="utf-8").read().strip()
    ln = open(os.path.join(ROOT, "spec", f"prompt_step9{sfx}.txt"), encoding="utf-8").read().splitlines()
    i = next(j for j, l in enumerate(ln) if l.startswith("Examples"))
    ex = [l for l in ln[i + 1:i + 6]]
    out = core + "\n" + ln[i] + "\n" + ex[0] + "\n" + ex[3]
    extra = os.environ.get("DEEM_EXTRA")  # extra prompt lines (first-try fixes, step 6)
    if extra:
        out += "\n" + open(os.path.join(ROOT, extra), encoding="utf-8").read().strip()
    return out


# ---------------------------------------------------------------- report
def report(verbose=True):
    lib, rec = load_data()
    tot = hit = 0
    per = defaultdict(lambda: [0, 0])
    sizes = []
    for split in ("test", "dev"):
        tot = hit = 0
        for (s, tid), v in rec.items():
            if v["split"] != split or not v["c0funcs"]:
                continue
            sel = select(v["statement"], exclude=(s, tid))
            fs = set(sel["funcs"])
            sizes.append(len(fs))
            tot += len(v["c0funcs"])
            hit += len(v["c0funcs"] & fs)
            per[(split, s)][0] += len(v["c0funcs"])
            per[(split, s)][1] += len(v["c0funcs"] & fs)
            if verbose and split == "test":
                miss = sorted(v["c0funcs"] - fs)
                if miss:
                    print(f"  miss {s}/{tid}: {miss}")
        print(f"{split}: recall {hit}/{tot} = {hit / max(tot, 1):.1%}  (" +
              ", ".join(f"{s}: {per[(split, s)][1]}/{per[(split, s)][0]}" for s in SUITES) + ")")
    print("library functions:", len(lib))


if __name__ == "__main__":
    lib, _ = load_data()
    if "--lib" in sys.argv:
        for k, v in lib.items():
            print(k, "=>", v)
    else:
        report()
