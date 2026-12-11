"""P8: share of tokens that follow from the language grammar alone (lower bound).

For every solved program of the final Sonnet run (suite 40, group deem/python/rust) the
program is tokenised with o200k_base (the same counter as batch_eval.py) and every token
is classified as "forced" when all its non-blank characters are grammar-determined:

  all languages : closing bracket ) ] } that matches the open one, closing string quote
  python        : ':' ending a compound-statement header, 'in' of for/comprehension,
                  'else' of a ternary, 'import' after 'from X', lambda ':'
  rust          : '{' ending a block header, ';' ending let/use, 'in' of for, '=' of let,
                  '=>' of match arms, '::' path separator
  deem           : ':' after '@var' (loop/comprehension), ':' of a ternary after '?',
                  '.' of a lambda '\\k.expr'

Two tiers: "strict" = only these characters; "loose" = also blanks that are forced by
layout (newline+indent right after a block opener, indent before a closing brace).
This is a lower bound: "the next token is forced" is judged by syntax, not by what a
model could infer from the task. Usage:
    py -3.12 benchmarks/developer/forced_tokens.py [--model sonnet] [--suite 40] [--json out.json]
"""
import legacy
import argparse
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RES = ROOT / "benchmarks" / "results"
OPEN = {"(": ")", "[": "]", "{": "}"}
CLOSE = set(OPEN.values())


def scan(code, lang):
    """Return (strict_mask, ws_forced_mask) as lists of bool per character."""
    n = len(code)
    forced = [False] * n
    wsf = [False] * n
    stack = []
    i = 0
    in_str = None
    while i < n:
        c = code[i]
        if in_str:
            if c == "\\" and lang != "deem":
                i += 2
                continue
            if c == in_str:
                forced[i] = True  # closing quote
                in_str = None
            i += 1
            continue
        if c == '"' or (c == "'" and lang == "python"):
            in_str = c
            i += 1
            continue
        if lang == "rust" and c == "'":
            # char literal 'x' / '\n' vs lifetime
            m = re.match(r"'(\\.|[^\\'])'", code[i:])
            if m:
                i += m.end()
                continue
        if lang == "python" and c == "#":
            while i < n and code[i] != "\n":
                i += 1
            continue
        if lang == "rust" and code.startswith("//", i):
            while i < n and code[i] != "\n":
                i += 1
            continue
        if c in OPEN:
            stack.append(OPEN[c])
        elif c in CLOSE:
            if stack and stack[-1] == c:
                stack.pop()
                forced[i] = True
        i += 1

    # line-based syntax rules, computed on code with strings blanked
    blank = list(code)
    in_s = None
    j = 0
    while j < n:
        ch = code[j]
        if in_s:
            if ch == "\\" and lang != "deem":
                blank[j] = blank[j + 1] = "_" if j + 1 < n else "_"
                j += 2
                continue
            if ch == in_s:
                in_s = None
            else:
                blank[j] = "_"
        elif ch == '"' or (ch == "'" and lang == "python"):
            in_s = ch
        j += 1
    b = "".join(blank)

    def mark(a, z):
        for k in range(a, z):
            forced[k] = True

    pos = 0
    for line in b.split("\n"):
        end = pos + len(line)
        s = line.strip()
        lead = len(line) - len(line.lstrip())
        if lang == "python":
            if re.match(r"(if|elif|else|for|while|def|class|try|except|finally|with)\b", s) \
                    and s.endswith(":"):
                mark(end - 1 - (len(line) - len(line.rstrip())), end - (len(line) - len(line.rstrip())))
                if end < n:
                    wsf[end] = True  # newline before the indented body
            for m in re.finditer(r"\bfor\b.*?\b(in)\b", line):
                mark(pos + m.start(1), pos + m.end(1))
            for m in re.finditer(r"\bif\b.*?\b(else)\b", line):
                mark(pos + m.start(1), pos + m.end(1))
            m = re.match(r"\s*from\s+\S+\s+(import)\b", line)
            if m:
                mark(pos + m.start(1), pos + m.end(1))
            for m in re.finditer(r"\blambda\b[^:]*(:)", line):
                mark(pos + m.start(1), pos + m.end(1))
        elif lang == "rust":
            if re.match(r"(if|else|for|while|loop|fn|match|impl|pub fn|unsafe)\b|\}\s*else", s) \
                    and s.endswith("{") or (s.endswith("{") and re.search(r"\b(match|if|fn)\b", s)):
                mark(pos + line.rindex("{"), pos + line.rindex("{") + 1)
                if end < n:
                    wsf[end] = True
            if re.match(r"(let\b|use\b)", s) and s.endswith(";"):
                mark(pos + line.rindex(";"), pos + line.rindex(";") + 1)
            m = re.match(r"\s*let\s+(mut\s+)?\w+(\s*:\s*[^=]+?)?\s*(=)", line)
            if m:
                mark(pos + m.start(3), pos + m.end(3))
            for m in re.finditer(r"\bfor\b.*?\b(in)\b", line):
                mark(pos + m.start(1), pos + m.end(1))
            for m in re.finditer(r"=>", line):
                mark(pos + m.start(), pos + m.end())
            for m in re.finditer(r"::", line):
                mark(pos + m.start(), pos + m.end())
            if s.startswith("}") and lead:
                for k in range(pos, pos + lead):
                    wsf[k] = True
        else:  # deem
            for m in re.finditer(r"@(?:\w+|\[[^\]]*\])(:)", line):
                mark(pos + m.start(1), pos + m.end(1))
            for m in re.finditer(r"\?[^:?]*?(:)", line):
                mark(pos + m.start(1), pos + m.end(1))
            for m in re.finditer(r"\\\w+(?:,\w+)*(\.)", line):
                mark(pos + m.start(1), pos + m.end(1))
        pos = end + 1
    return forced, wsf


def load(model, suite, lang):
    p = Path(legacy.rp(str(RES / f"developer_{suite}_final_{model}_batch_{lang}.json")))
    d = json.loads(p.read_text(encoding="utf-8"))
    out = []
    for r in d["results"]:
        if r.get("success") and r.get("codes"):
            out.append((r["task"], r["codes"][-1]))
    return out


def analyse(progs, lang, enc):
    tot = strict = loose = 0
    per_cat = {"close": 0}
    for _, code in progs:
        forced, wsf = scan(code, lang)
        ids = enc.encode(code)
        # char offsets of tokens
        text, offs = enc.decode_with_offsets(ids)
        offs = list(offs) + [len(text)]
        for t in range(len(ids)):
            a, z = offs[t], offs[t + 1]
            seg = code[a:z]
            if not seg:
                continue
            tot += 1
            nonblank = [k for k in range(a, z) if not code[k].isspace()]
            if nonblank and all(forced[k] for k in nonblank):
                strict += 1
                loose += 1
            elif not nonblank and all(wsf[k] or True for k in range(a, z)) \
                    and any(wsf[k] for k in range(a, z)):
                loose += 1
    return tot, strict, loose


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", default="sonnet")
    ap.add_argument("--suite", default="40")
    ap.add_argument("--json")
    a = ap.parse_args()
    import tiktoken
    enc = tiktoken.get_encoding("o200k_base")
    out = {"model": a.model, "suite": a.suite, "tokenizer": "o200k_base", "langs": {}}
    print(f"{'lang':8}{'progs':>6}{'tokens':>8}{'strict':>8}{'strict%':>9}{'loose':>7}{'loose%':>8}")
    for lang in ("deem", "python", "rust"):
        progs = load(a.model, a.suite, lang)
        tot, s, l = analyse(progs, lang, enc)
        out["langs"][lang] = {"programs": len(progs), "tokens": tot, "forced_strict": s,
                              "forced_loose": l,
                              "share_strict": round(s / tot, 4), "share_loose": round(l / tot, 4)}
        print(f"{lang:8}{len(progs):>6}{tot:>8}{s:>8}{100*s/tot:>8.1f}%{l:>7}{100*l/tot:>7.1f}%")
    if a.json:
        Path(a.json).write_text(json.dumps(out, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
