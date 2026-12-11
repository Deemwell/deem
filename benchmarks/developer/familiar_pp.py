"""P6: familiar spellings -> Deem. Preprocessor used by `batch_eval.py eval --pp familiar` (inverse of the N5 rules).

  for x in xs{ / for i,x in xs{ / for [a,b] in ps{   ->  @x:xs{ ...
  [e for x in xs (if c)]   ->  [e @x:xs (|?c with x as _)]
  a if c else b             ->  c?a:b        (nested: right-associative)
  (x)=>e   x=>e   (a,b)=>e  ->  \\x.e
  xs.map(f) xs.map f  xs.filter(p) xs.filter p  ->  xs|:f  xs|?p   (a lambda stays parenthesised)
  break / continue / return v  ->  @^  @>  ^v
String literals are never touched. Self-test: py familiar_pp.py [--roundtrip]
"""
import legacy
import re

_STR = re.compile(r'"(?:\\.|[^"\\])*"')
_OPS = set("+-*/%<>=!&|")
_OPEN, _CLOSE = "([{", ")]}"


def _hide(code):
    strs = []

    def f(m):
        strs.append(m.group(0))
        return "\x01%d\x02" % (len(strs) - 1)
    return _STR.sub(f, code), strs


def _show(code, strs):
    return re.sub("\x01(\\d+)\x02", lambda m: strs[int(m.group(1))], code)


def _match_close(s, i):
    """index of the bracket closing the one at s[i]"""
    d = 0
    for j in range(i, len(s)):
        if s[j] in _OPEN:
            d += 1
        elif s[j] in _CLOSE:
            d -= 1
            if d == 0:
                return j
    return -1


def _depth0_find(s, pat, start=0):
    """positions of regex matches of pat in s[start:] at bracket depth 0 (relative)"""
    d = 0
    out = []
    i = start
    rx = re.compile(pat)
    while i < len(s):
        c = s[i]
        if c in _OPEN:
            d += 1
        elif c in _CLOSE:
            d -= 1
            if d < 0:
                break
        elif d == 0:
            m = rx.match(s, i)
            if m:
                out.append(m)
        i += 1
    return out


# ---- ternary ---------------------------------------------------------------------------------------------------
def _left_start(s, end):
    """start of the operand that ends at s[end] (exclusive): back to an unmatched opener / , = : ? ^ { } ; or a
    top-level space that is not next to an operator"""
    i = end
    d = 0
    while i > 0:
        c = s[i - 1]
        if c in _CLOSE:
            d += 1
        elif c in _OPEN:
            if d == 0:
                return i
            d -= 1
        elif d == 0:
            if c in ",;^:?" or (c == "=" and not (i - 2 >= 0 and s[i - 2] in "=<>!+-*/%")):
                return i
            if c.isspace():
                j = i - 1
                while j > 0 and s[j - 1].isspace():
                    j -= 1
                prev = s[j - 1] if j > 0 else ""
                nxt = s[i] if i < end else ""
                if not (prev in _OPS and prev != "=" or nxt in _OPS and nxt != "="):
                    return i
                i = j
                continue
        i -= 1
    return 0


def _right_end(s, start):
    i = start
    n = len(s)
    d = 0
    while i < n:
        c = s[i]
        if c in _OPEN:
            d += 1
        elif c in _CLOSE:
            if d == 0:
                return i
            d -= 1
        elif d == 0:
            if c in ",;":
                return i
            if c.isspace():
                j = i
                while j < n and s[j].isspace():
                    j += 1
                nxt = s[j] if j < n else ""
                prev = s[i - 1] if i > start else ""
                if not (nxt in _OPS and nxt != "=" or prev in _OPS and prev != "="):
                    return i
                i = j
                continue
        i += 1
    return n


def _ternaries(s):
    while True:
        ms = list(re.finditer(r"(?<=\S)\s+if\s+", s))
        done = False
        for m in reversed(ms):
            # the matching else, at depth 0 after the condition
            rest = s[m.end():]
            els = _depth0_find(rest, r"\s+else\s+")
            if not els:
                continue
            e = els[0]
            cond = rest[:e.start()]
            if "{" in cond or "}" in cond or re.search(r"\bif\b", cond):
                continue
            ls = _left_start(s, m.start())
            a = s[ls:m.start()]
            if not a.strip():
                continue
            bstart = m.end() + e.end()
            bend = _right_end(s, bstart)
            b = s[bstart:bend]
            if not b.strip():
                continue
            s = s[:ls] + "%s?%s:%s" % (cond.strip(), a.strip(), b.strip()) + s[bend:]
            done = True
            break
        if not done:
            return s


# ---- comprehensions and for ------------------------------------------------------------------------------------
def _comp_filters(s):
    """[e for x in xs if c] -> [e for x in xs|?c(x->_)]"""
    i = 0
    while i < len(s):
        if s[i] == "[":
            j = _match_close(s, i)
            if j < 0:
                break
            body = s[i + 1:j]
            fors = _depth0_find(body, r"\bfor\s+")
            if fors:
                last = fors[-1]
                ifs = [m for m in _depth0_find(body, r"\s+if\s+") if m.start() > last.start()]
                if ifs and not _depth0_find(body[ifs[-1].end():], r"\s+else\s+"):
                    m = ifs[-1]
                    var = re.match(r"for\s+(\w+)\s+in\s", body[last.start():])
                    cond = body[m.end():].strip()
                    if var:
                        cond = re.sub(r"\b%s\b" % re.escape(var.group(1)), "_", cond)
                    body = body[:m.start()] + "|?" + cond
                    s = s[:i + 1] + body + s[j:]
                    j = i + 1 + len(body)
        i += 1
    return s


_PAT = r"(\w+(?:\s*,\s*\w+)*|\[[^\]]*\])"


def _for(s):
    return re.sub(r"\bfor\s+" + _PAT + r"\s+in\s+", lambda m: "@" + re.sub(r"\s+", "", m.group(1)) + ":", s)


# ---- lambdas, map / filter -------------------------------------------------------------------------------------
def _lambda(s):
    s = re.sub(r"\(\s*(\w+(?:\s*,\s*\w+)*)\s*\)\s*=>\s*", lambda m: "\\" + re.sub(r"\s+", "", m.group(1)) + ".", s)
    return re.sub(r"(?<![\w.\\])(\w+)\s*=>\s*", lambda m: "\\" + m.group(1) + ".", s)


def _mapfilter(s):
    pipe = {"map": "|:", "filter": "|?"}
    while True:
        m = re.search(r"\.(map|filter)(\(|\s+(?=\S))", s)
        if not m:
            return s
        op = pipe[m.group(1)]
        if m.group(2) == "(":
            p = m.end() - 1
            q = _match_close(s, p)
            if q < 0:
                return s
            arg = s[p + 1:q].strip()
            if arg.startswith("\\"):
                arg = "(" + arg + ")"
            s = s[:m.start()] + op + arg + s[q + 1:]
        else:
            s = s[:m.start()] + op + s[m.end():]


def _keywords(s):
    s = re.sub(r"\bbreak\b", "@^", s)
    s = re.sub(r"\bcontinue\b", "@>", s)
    s = re.sub(r"\breturn\s+", "^", s)
    return s


def pp(code):
    s, strs = _hide(code)
    s = _keywords(s)
    s = _lambda(s)
    s = _mapfilter(s)
    s = _comp_filters(s)
    s = _ternaries(s)
    s = _for(s)
    return _show(s, strs)


# ---- validation --------------------------------------------------------------------------------------------------
def _forward(code):
    """the N5 forward rules (familiar spellings), with a correct a-if-c-else-b for simple ternaries"""
    import syntax_variants as sv
    subs = []
    for k in ("for_in", "map_dot", "filter_dot", "lambda_arrow", "comprehension_for", "break_kw", "return_kw"):
        subs += sv.RULES[k]
    subs.append((r"(?<![\w?])((?:[^\s?:,()\[\]{}=]|[=!<>]=)+)\?([^\s?:,()\[\]{}]+):([^\s?:,()\[\]{}]+)", r"\2 if \1 else \3"))
    return sv.apply(code, subs)


def roundtrip():
    import glob, json, os, sys, tempfile
    here = os.path.dirname(os.path.abspath(__file__))
    sys.path.insert(0, here)
    _argv, sys.argv = sys.argv, ["x"]
    import llm_bench as lb
    from tasks40 import T
    sys.argv = _argv
    import syntax_variants as sv
    by = {t["id"]: t for t in T}
    progs, seen = [], set()
    for f in legacy.rglob(os.path.join(sv.ROOT, "benchmarks", "results", "developer_*_batch_deem.json")):
        if "_final_" not in f and "_step1_" not in f:
            continue
        for r in json.load(open(f, encoding="utf-8"))["results"]:
            if r.get("success") and r.get("codes") and r["codes"][-1] not in seen:
                seen.add(r["codes"][-1])
                progs.append((r["task"], r["codes"][-1], "tasks_" in f))
    d = tempfile.mkdtemp(prefix="familiar_")
    n = changed = comp = same = ran = ranok = 0
    bad = []
    for task, code, _ in progs:
        n += 1
        fam = _forward(code)
        back = pp(fam)
        changed += fam != code
        same += back.strip() == code.strip()
        cmd, err = lb.build("deem", back, d, "human")
        if cmd is None:
            bad.append((task, fam, back, err))
            continue
        comp += 1
        if fam != code and task in by:  # known task: same output as the original program on its tests
            c0, _ = lb.build("deem", code, d, "human")
            for inp in by[task]["inputs"]:
                a = lb.run_cmd(c0, d, inp + "\n")
                b = lb.run_cmd(cmd, d, inp + "\n")
                ran += 1
                ranok += lb.norm(a[1]) == lb.norm(b[1])
    print(f"programs {n}, changed by forward rules {changed}, round trip identical {same} ({same/n:.1%}), compiles {comp} ({comp/n:.1%}); "
          f"same output on known-task inputs {ranok}/{ran}")
    for t, fam, back, err in bad[:8]:
        print("--", t, err[:100], "\n  fam :", fam[:200].replace("\n", " "), "\n  back:", back[:200].replace("\n", " "))


if __name__ == "__main__":
    roundtrip()
