"""Check which programs a GBNF grammar accepts (coverage of spec/deem.gbnf).

  py tools/gbnf_check.py spec/deem.gbnf answers.txt [more answer files]

Answer files are in the batch format (`=== task ===` then the program). The checker is a
memoized all-paths recursive matcher over the GBNF rules (sequences, alternatives, groups,
`* + ?`, string literals, character classes), enough for grammars without left recursion.
"""
import re
import sys
from functools import lru_cache

sys.setrecursionlimit(100000)


def parse_gbnf(text):
    rules = {}
    cur = None
    for raw in text.splitlines():
        line = re.sub(r"(^|\s)#.*$", "", raw) if not raw.strip().startswith("#") else ""
        if not line.strip():
            continue
        m = re.match(r"\s*([a-zA-Z0-9_-]+)\s*::=(.*)$", line)
        if m:
            cur = m.group(1)
            rules[cur] = m.group(2)
        elif cur:
            rules[cur] += " " + line
    return {k: Parser(v).alt() for k, v in rules.items()}


class Parser:
    """GBNF right-hand side -> nested tuples: ('alt',[...]) ('seq',[...]) ('lit',s) ('cls',neg,ranges) ('ref',n) ('rep',node,min,max)."""

    def __init__(self, s):
        self.s, self.i = s, 0

    def ws(self):
        while self.i < len(self.s) and self.s[self.i] in " \t":
            self.i += 1

    def alt(self):
        opts = [self.seq()]
        self.ws()
        while self.i < len(self.s) and self.s[self.i] == "|":
            self.i += 1
            opts.append(self.seq())
            self.ws()
        return ("alt", opts)

    def seq(self):
        items = []
        while True:
            self.ws()
            if self.i >= len(self.s) or self.s[self.i] in "|)":
                return ("seq", items)
            items.append(self.postfix(self.atom()))

    def postfix(self, n):
        if self.i < len(self.s) and self.s[self.i] in "*+?":
            c = self.s[self.i]
            self.i += 1
            return ("rep", n, 0 if c in "*?" else 1, 1 if c == "?" else None)
        return n

    def atom(self):
        c = self.s[self.i]
        if c == '"':
            self.i += 1
            out = ""
            while self.s[self.i] != '"':
                if self.s[self.i] == "\\":
                    self.i += 1
                    out += {"n": "\n", "t": "\t", "r": "\r", "\\": "\\", '"': '"'}.get(self.s[self.i], self.s[self.i])
                else:
                    out += self.s[self.i]
                self.i += 1
            self.i += 1
            return ("lit", out)
        if c == "[":
            self.i += 1
            neg = self.s[self.i] == "^"
            if neg:
                self.i += 1
            chars = []
            while self.s[self.i] != "]":
                ch = self.s[self.i]
                if ch == "\\":
                    self.i += 1
                    ch = {"n": "\n", "t": "\t", "r": "\r"}.get(self.s[self.i], self.s[self.i])
                self.i += 1
                if self.s[self.i] == "-" and self.s[self.i + 1] != "]":
                    self.i += 1
                    hi = self.s[self.i]
                    if hi == "\\":
                        self.i += 1
                        hi = self.s[self.i]
                    self.i += 1
                    chars.append((ch, hi))
                else:
                    chars.append((ch, ch))
            self.i += 1
            return ("cls", neg, tuple(chars))
        if c == "(":
            self.i += 1
            n = self.alt()
            self.ws()
            self.i += 1  # ')'
            return n
        m = re.match(r"[a-zA-Z0-9_-]+", self.s[self.i:])
        self.i += m.end()
        return ("ref", m.group(0))


def make_matcher(rules, text):
    @lru_cache(maxsize=None)
    def rule(name, pos):
        return frozenset(node(rules[name], pos))

    def node(n, pos):
        k = n[0]
        if k == "lit":
            return {pos + len(n[1])} if text.startswith(n[1], pos) else set()
        if k == "cls":
            if pos >= len(text):
                return set()
            ch = text[pos]
            inside = any(a <= ch <= b for a, b in n[2])
            return {pos + 1} if inside != n[1] else set()
        if k == "ref":
            return rule(n[1], pos)
        if k == "alt":
            out = set()
            for o in n[1]:
                out |= node(o, pos)
            return out
        if k == "seq":
            cur = {pos}
            for it in n[1]:
                nxt = set()
                for p in cur:
                    nxt |= node(it, p)
                cur = nxt
                if not cur:
                    break
            return cur
        if k == "rep":
            _, sub, lo, hi = n
            out = {pos} if lo == 0 else set()
            frontier, count, seen = {pos}, 0, {pos}
            while frontier and (hi is None or count < hi):
                nxt = set()
                for p in frontier:
                    nxt |= node(sub, p)
                count += 1
                nxt -= seen if count > lo else set()
                if count >= lo:
                    out |= nxt
                seen |= nxt
                frontier = nxt
            return out
        raise ValueError(k)

    return lambda: len(text) in rule("root", 0)


def programs(path):
    txt = open(path, encoding="utf-8").read()
    parts = re.split(r"^=== (\S+) ===\s*$", txt, flags=re.M)
    return {parts[i]: parts[i + 1].strip() for i in range(1, len(parts), 2)}


if __name__ == "__main__":
    rules = parse_gbnf(open(sys.argv[1], encoding="utf-8").read())
    ok = bad = 0
    for f in sys.argv[2:]:
        for task, code in programs(f).items():
            if make_matcher(rules, code)():
                ok += 1
            else:
                bad += 1
                print(f"REJECTED {f.split('/')[-2] if '/' in f else f}:{task}: {code[:110]}")
    print(f"accepted {ok}, rejected {bad}")
