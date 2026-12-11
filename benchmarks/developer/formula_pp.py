"""Formula notation -> Deem (B4). A pure text preprocessor, no compiler change.

Notation (everything else is plain Deem):
  Σ(i=1..n) e   Σ(i=0..<n) e   Σ(x∈xs) e   Σ(d=1..n, n%d==0) e   Σ{e | i=1..n, p}   (also ∑)
  ∏ ... same, product (also Π)
  max{e | gens, p}   min{e | gens, p}      #{x∈xs | p}   #{i=1..n | p}  (count)
     a generator is  v=a..b | v=a..<b | v∈xs ; any other comma part is a condition; the bar | needs a space next to it
     the body of Σ/∏ is the following term: it ends at a top-level + - comparison , ) ] ; ? or a gap before the next operand
  x∈xs  x∉xs  ≤ ≥ ≠  ∧ ∨ ¬  × ·  a mod b  ⌊a/b⌋ (integer division)
  recurrence, one definition per line or ';':  a(0)=0; a(1)=1; a(n)=a(n-1)+a(n-2)   (literal args are base cases)

  py -3.12 formula_pp.py file.txt      prints the Deem
"""
import re
import sys

OPS = {"Σ": "sum", "∑": "sum", "∏": "prod", "Π": "prod"}
OPEN, CLOSE = "([{", ")]}"
WORDOPS = ("in", "mod", "else")


def str_end(s, i):
    j = i + 1
    while j < len(s) and s[j] != '"':
        j += 2 if s[j] == "\\" else 1
    return min(j + 1, len(s))


def bal(s, i):
    """index just after the bracket group that opens at s[i]"""
    d = 0
    j = i
    while j < len(s):
        c = s[j]
        if c == '"':
            j = str_end(s, j)
            continue
        if c in OPEN:
            d += 1
        elif c in CLOSE:
            d -= 1
            if d == 0:
                return j + 1
        j += 1
    raise ValueError("unbalanced bracket")


def is_bar(s, j):
    if s[j] != "|" or s[j - 1:j] == "|" or s[j + 1:j + 2] in ("|", ":", "?"):
        return False
    return s[j - 1:j] in (" ", "\n") or s[j + 1:j + 2] in (" ", "\n")


def split_top(s, bar=False):
    """split at top-level commas (or at the formula bar)"""
    parts, d, j, st = [], 0, 0, 0
    while j < len(s):
        c = s[j]
        if c == '"':
            j = str_end(s, j)
            continue
        if c in OPEN:
            d += 1
        elif c in CLOSE:
            d -= 1
        elif d == 0 and ((c == "," and not bar) or (bar and is_bar(s, j))):
            parts.append(s[st:j])
            st = j + 1
        j += 1
    parts.append(s[st:])
    return parts


def scan(s, i, term):
    """end of the expression/term starting at s[i]"""
    n, d, j, last = len(s), 0, i, None
    while j < n:
        c = s[j]
        if c == '"':
            j = str_end(s, j)
            last = '"'
            continue
        if c in OPEN:
            d += 1
        elif c in CLOSE:
            if d == 0:
                break
            d -= 1
        elif d == 0:
            if c in ";\n,@":
                break
            if c.isspace():
                k = j
                while k < n and s[k] in " \t":
                    k += 1
                m = re.match(r"\w+", s[k:])
                if (last is not None and (last.isalnum() or last in '_)]}"') and k < n
                        and (s[k].isalnum() or s[k] in '_"([\\') and not (m and m.group() in WORDOPS)):
                    break
                j = k
                continue
            if term:
                if c in "+-" and last is not None and last not in "*/%(":
                    break
                if c in "<>=!&?:≤≥≠∈∉∧∨":
                    break
                if c == "|" and s[j + 1:j + 2] not in (":", "?"):
                    break
        last = c
        j += 1
    return j


GEN = re.compile(r"\s*([A-Za-z_]\w*)\s*(∈|=(?!=)|in\b)\s*(.+)$", re.S)


def comp(term, parts):
    """sum/prod/max/min/count body: list comprehension text"""
    gens, conds, bound = [], [], set()
    for p in parts:
        p = p.strip()
        if not p:
            continue
        m = GEN.match(p)
        if m and m.group(1) not in bound and (m.group(2) != "=" or ".." in m.group(3)):
            v, rhs = m.group(1), tr(m.group(3).strip())
            gens.append([v, rhs])
            bound.add(v)
        else:
            conds.append(tr(p))
    if not gens:
        raise ValueError("no generator in " + repr(parts))
    if term is None:
        term = gens[0][0]
    if conds:
        v, rhs = gens[-1]
        gens[-1][1] = f"({rhs})|?\\{v}.({' && '.join(conds)})"
    return "[" + tr(term).strip() + "".join(f" @{v}:{r}" for v, r in gens) + "]"


def tr(s):
    out, i, n = [], 0, len(s)
    while i < n:
        c = s[i]
        if c == '"':
            j = str_end(s, i)
            out.append(s[i:j])
            i = j
            continue
        word = i == 0 or not (s[i - 1].isalnum() or s[i - 1] == "_")
        m = re.match(r"(max|min)\s*\{", s[i:]) if word else None
        if c in OPS:
            j = i + 1
            while j < n and s[j] in " \t":
                j += 1
            if j < n and s[j] == "(":
                e = bal(s, j)
                head = s[j + 1:e - 1]
                k = e
                while k < n and s[k] in " \t":
                    k += 1
                te = scan(s, k, True)
                term = s[k:te]
                parts = [x for h in split_top(head, True) for x in split_top(h)]
                out.append(f"{OPS[c]}({comp(term, parts)})")
                i = te
                continue
            if j < n and s[j] == "{":
                e = bal(s, j)
                a, b = (split_top(s[j + 1:e - 1], True) + [""])[:2]
                out.append(f"{OPS[c]}({comp(a, split_top(b))})")
                i = e
                continue
        if m:
            e = bal(s, i + m.end() - 1)
            a, b = (split_top(s[i + m.end():e - 1], True) + [""])[:2]
            out.append(f"{m.group(1)}({comp(a, split_top(b))})")
            i = e
            continue
        if c == "#" and s[i + 1:i + 2] == "{":
            e = bal(s, i + 1)
            parts = [x for h in split_top(s[i + 2:e - 1], True) for x in split_top(h)]
            out.append(f"len({comp(None, parts)})")
            i = e
            continue
        out.append(c)
        i += 1
    return "".join(out)


SYM = [("≤", "<="), ("≥", ">="), ("≠", "!="), ("∧", "&&"), ("∨", "||"), ("¬", "!"), ("×", "*"), ("·", "*"), ("−", "-"),
       ("⌊", "("), ("⌋", ")"), ("∈", " in ")]


def sym(s):
    parts = re.split(r'("(?:\\.|[^"\\])*")', s)
    for k in range(0, len(parts), 2):
        t = parts[k]
        t = re.sub(r"([\w\]\[\.]+)\s*∉\s*([\w\.]+)", r"!(\1 in \2)", t)
        for a, b in SYM:
            t = t.replace(a, b)
        t = re.sub(r"\s+mod\s+", "%", t)
        parts[k] = t
    return "".join(parts)


# ---- recurrences -------------------------------------------------------------------------------------------
DEF = re.compile(r"^([A-Za-z_]\w*)\(([^()]*)\)\s*=(?!=)\s*(.*)$", re.S)
DEFSTART = re.compile(r"[A-Za-z_]\w*\([\w,\s\-]*\)\s*=(?!=)")


def statements(s):
    """split at top-level ';', newlines, and before a definition `f(args)=` that follows an operand"""
    out, d, j, st, last = [], 0, 0, 0, None
    while j < len(s):
        c = s[j]
        if c == '"':
            j = str_end(s, j)
            last = '"'
            continue
        if c in OPEN:
            d += 1
        elif c in CLOSE:
            d -= 1
        elif d == 0 and c in ";\n":
            out.append(s[st:j])
            st = j + 1
        elif d == 0 and c in " \t" and last is not None and (last.isalnum() or last in '_)]}"'):
            k = j
            while k < len(s) and s[k] in " \t":
                k += 1
            if DEFSTART.match(s, k) and not re.match(r"(in|else|if|while)\b", s[k:]):
                out.append(s[st:j])
                st = k
        if not c.isspace():
            last = c
        j += 1
    out.append(s[st:])
    return [x.strip() for x in out if x.strip()]


def recurrences(s):
    sts = statements(s)
    defs = {}
    for k, st in enumerate(sts):
        m = DEF.match(st)
        if m:
            defs.setdefault(m.group(1), []).append((k, [a.strip() for a in m.group(2).split(",")], m.group(3)))
    out, drop, emit = list(sts), set(), {}
    for name, ds in defs.items():
        lit = any(re.fullmatch(r"-?\d+|\"[^\"]*\"", a) for _, args, _ in ds for a in args)
        if len(ds) < 2 and not lit:
            continue
        gen = [d for d in ds if all(re.fullmatch(r"[A-Za-z_]\w*", a) for a in d[1])]
        if len(gen) != 1:
            continue
        params = gen[0][1]
        bases = [d for d in ds if d is not gen[0]]
        chain = ""
        for _, args, rhs in bases:
            cond = "&&".join(f"{p}=={a}" for p, a in zip(params, args) if re.fullmatch(r"-?\d+|\"[^\"]*\"", a))
            chain += f"{cond}?{rhs}:"
        body = chain + gen[0][2]
        code = f"{name}({','.join(params)})={body}"  # pure recursion: the Deem compiler memoises it
        first = min(d[0] for d in ds)
        emit[first] = code
        drop |= {d[0] for d in ds}
    if not emit:
        return s
    res = []
    for k, st in enumerate(out):
        if k in emit:
            res.append(emit[k])
        elif k not in drop:
            res.append(st)
    return " ".join(res)


def translate(code):
    if not re.search(r"[Σ∑∏Π∈∉≤≥≠∧∨¬×·⌊−]|#\{|\b(max|min)\s*\{|\bmod\b|\w\([^()]*\)\s*=[^=]", code):
        return code
    return sym(tr(recurrences(code)))


def pp(code):
    """hook for batch_eval.py --pp formula"""
    try:
        return translate(code)
    except Exception:
        return code


if __name__ == "__main__":
    print(translate(open(sys.argv[1], encoding="utf-8").read()))
