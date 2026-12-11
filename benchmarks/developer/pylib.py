"""The Deem library (std/concepts.deem + the catalog), the same functions in Python.

Used by Benchmark C variant "Python + library" (item J of docs/ROADMAP.md): the model may write
`from pylib import *`. Semantics follow the Deem versions (same names, same arguments, same results).
"""
import heapq
import re
from bisect import bisect_left
from collections import Counter, deque

# ---- text
def words(s): return s.split()
def ints(s): return [int(x) for x in re.findall(r"(?<![0-9A-Za-z])-?\d+|\d+", s)]
def parts(s, seps): return [p for p in re.split("[" + re.escape(seps) + "]", s) if p != ""]
def title(s): return " ".join(w[:1].upper() + w[1:] for w in s.split())
def rle(s):
    out = []
    for c in s:
        if out and out[-1][0] == c: out[-1][1] += 1
        else: out.append([c, 1])
    return out
def unrle(ps): return "".join(c * n for c, n in ps)
def ispal(s): return s == s[::-1]
def akey(w): return "".join(sorted(w))
def wraptext(ws, width):
    r, c = [], ""
    for x in ws:
        if c == "": c = x
        elif len(c) + 1 + len(x) <= width: c += " " + x
        else: r.append(c); c = x
    if c: r.append(c)
    return r
def roman(n):
    v = [1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1]
    y = ["M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I"]
    s = ""
    for a, b in zip(v, y):
        while n >= a: s += b; n -= a
    return s
def unroman(s):
    m = {"I": 1, "V": 5, "X": 10, "L": 50, "C": 100, "D": 500, "M": 1000}
    v = [m[c] for c in s]
    return sum(-x if i + 1 < len(v) and v[i + 1] > x else x for i, x in enumerate(v))
def caesar(s, k):
    def sh(c):
        if c.islower(): return chr((ord(c) - 97 + k) % 26 + 97)
        if c.isupper(): return chr((ord(c) - 65 + k) % 26 + 65)
        return c
    return "".join(sh(c) for c in s)
def tokens(s): return re.findall(r"\d+|[A-Za-z]+|\S", s)

# ---- counting and statistics
def freq(xs): return dict(Counter(xs))
def top(m, k): return sorted(m, key=lambda x: -m[x])[:k]
def mode(xs):
    c = Counter(xs); best = max(c.values()); return min(k for k in c if c[k] == best)
def unique(xs): return list(dict.fromkeys(xs))
def mean(xs): return sum(xs) / len(xs)
def median(xs):
    s = sorted(xs); n = len(s); return s[n // 2] if n % 2 else (s[n // 2 - 1] + s[n // 2]) // 2
def prefix(xs):
    r, t = [], 0
    for x in xs: t += x; r.append(t)
    return r
def window(xs, k): return [xs[i:i + k] for i in range(len(xs) - k + 1)]
def maxsub(xs):
    best = cur = xs[0]
    for x in xs[1:]: cur = max(x, cur + x); best = max(best, cur)
    return best
def count(xs, x): return list(xs).count(x)
def maxby(xs, f): return max(xs, key=f)
def minby(xs, f): return min(xs, key=f)
def groupby(xs, f):
    g = {}
    for x in xs: g.setdefault(f(x), []).append(x)
    return g
def argmax(xs): return max(range(len(xs)), key=lambda i: (xs[i], -i))
def argmin(xs): return min(range(len(xs)), key=lambda i: (xs[i], i))

# ---- arrays
def transpose(m): return [list(r) for r in zip(*m)]
def rotate(xs, k): n = len(xs); s = k % n; return xs[n - s:] + xs[:n - s]
def merge(a, b): return sorted(a + b)
def bsearch(a, x):
    i = bisect_left(a, x); return i if i < len(a) and a[i] == x else -1
def flatten(xss): return [x for xs in xss for x in xs]
def chunks(xs, k): return [xs[i:i + k] for i in range(0, len(xs), k)]
def runs(xs):
    r = []
    for x in xs:
        if r and r[-1][0] == x: r[-1].append(x)
        else: r.append([x])
    return r
def pairs(xs): return [[xs[i], xs[i + 1]] for i in range(len(xs) - 1)]
def mergeiv(ivs):
    r = []
    for a, b in sorted(ivs, key=lambda x: x[0]):
        if r and a <= r[-1][1]: r[-1][1] = max(r[-1][1], b)
        else: r.append([a, b])
    return r
def subsets(xs):
    r = [[]]
    for x in xs: r += [s + [x] for s in r]
    return r
def perms(xs):
    if len(xs) <= 1: return [list(xs)]
    return [[x] + p for i, x in enumerate(xs) for p in perms(xs[:i] + xs[i + 1:])]
def combos(xs, k):
    if k == 0: return [[]]
    if len(xs) < k: return []
    return [[xs[0]] + c for c in combos(xs[1:], k - 1)] + combos(xs[1:], k)

# ---- numbers
def gcd(a, b): return a if b == 0 else gcd(b, a % b)
def lcm(a, b): return a // gcd(a, b) * b
def digits(n): return [int(c) for c in str(n)]
def base(n, b):
    if n == 0: return "0"
    s = ""
    while n > 0: s = str(n % b) + s; n //= b
    return s
def isprime(n):
    if n < 2: return False
    i = 2
    while i * i <= n:
        if n % i == 0: return False
        i += 1
    return True
def primes(n):
    if n < 2: return []
    p = [True] * n; p[0] = False
    if n > 1: p[1] = False
    for i in range(2, int(n ** 0.5) + 1):
        if p[i]: p[i * i::i] = [False] * len(range(i * i, n, i))
    return [i for i in range(n) if p[i]]
def factors(n):
    r, p = [], 2
    while p * p <= n:
        e = 0
        while n % p == 0: n //= p; e += 1
        if e: r.append([p, e])
        p += 1
    if n > 1: r.append([n, 1])
    return r
def divisors(n):
    a, b, i = [], [], 1
    while i * i <= n:
        if n % i == 0:
            a.append(i)
            if i * i != n: b.append(n // i)
        i += 1
    return a + b[::-1]
def binom(n, k):
    if k < 0 or k > n: return 0
    r = 1
    for i in range(1, min(k, n - k) + 1): r = r * (n - i + 1) // i
    return r
def isqrt(n):
    import math
    return math.isqrt(n)
def modpow(b, e, m): return pow(b, e, m)
def fib(n):
    a, b = 0, 1
    for _ in range(n): a, b = b, a + b
    return a

# ---- dynamic programming
def lis(xs):
    t = []
    for x in xs:
        i = bisect_left(t, x)
        if i == len(t): t.append(x)
        else: t[i] = x
    return len(t)
def lcs(a, b):
    p = [0] * (len(b) + 1)
    for x in a:
        q = [0]
        for j in range(1, len(b) + 1): q.append(p[j - 1] + 1 if x == b[j - 1] else max(p[j], q[j - 1]))
        p = q
    return p[-1]
def edit(a, b):
    p = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        q = [i]
        for j in range(1, len(b) + 1): q.append(min(p[j] + 1, q[j - 1] + 1, p[j - 1] + (x != b[j - 1])))
        p = q
    return p[-1]
def knap(cap, items):
    d = [0] * (cap + 1)
    for w, v in items:
        for j in range(cap, w - 1, -1): d[j] = max(d[j], d[j - w] + v)
    return d[cap]
def ways(amount, coins):
    w = [1] + [0] * amount
    for c in coins:
        for v in range(c, amount + 1): w[v] += w[v - c]
    return w[amount]
def mincoins(amount, coins):
    d = [0] + [-1] * amount
    for v in range(1, amount + 1):
        for c in coins:
            if c <= v and d[v - c] >= 0 and (d[v] < 0 or d[v - c] + 1 < d[v]): d[v] = d[v - c] + 1
    return d[amount]

# ---- graphs (edges [[u,v]])
def adj(edges, directed):
    g = {}
    for u, v in edges:
        g.setdefault(u, []).append(v); g.setdefault(v, [])
        if not directed: g[v].append(u)
    return g
def topo(edges):
    g = adj(edges, True); d = {k: 0 for k in g}
    for k in g:
        for v in g[k]: d[v] += 1
    q = [k for k in g if d[k] == 0]; heapq.heapify(q); r = []
    while q:
        n = heapq.heappop(q); r.append(n)
        for v in g[n]:
            d[v] -= 1
            if d[v] == 0: heapq.heappush(q, v)
    return r if len(r) == len(g) else []
def comps(nodes, edges):
    g = adj(edges, False); seen = set(); r = []
    for s in nodes:
        if s in seen: continue
        c, st = [], [s]; seen.add(s)
        while st:
            u = st.pop(); c.append(u)
            for v in g.get(u, []):
                if v not in seen: seen.add(v); st.append(v)
        r.append(sorted(c))
    return r
def bfs(start, nb):
    d = {start: 0}; q = deque([start])
    while q:
        u = q.popleft()
        for v in nb(u):
            if v not in d: d[v] = d[u] + 1; q.append(v)
    return d
def dfs(start, nb):
    seen, r, st = set(), [], [start]
    while st:
        u = st.pop()
        if u in seen: continue
        seen.add(u); r.append(u)
        for v in reversed(nb(u)):
            if v not in seen: st.append(v)
    return r
def dijkstra(start, nb):
    d = {start: 0}; h = [(0, start)]
    while h:
        c, u = heapq.heappop(h)
        if c > d.get(u, float("inf")): continue
        for v, w in nb(u):
            if c + w < d.get(v, float("inf")): d[v] = c + w; heapq.heappush(h, (c + w, v))
    return d

# ---- grids and matrices
def grid(s, sep): return [list(r) for r in s.split(sep)]
def fill2(h, w, v): return [[v] * w for _ in range(h)]
def near4(i, j, h, w): return [[a, b] for a, b in ((i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)) if 0 <= a < h and 0 <= b < w]
def near8(i, j, h, w): return [[i + a, j + b] for a in (-1, 0, 1) for b in (-1, 0, 1) if (a or b) and 0 <= i + a < h and 0 <= j + b < w]
def rot90(m): return [list(r) for r in zip(*m[::-1])]
def spiral(m):
    m = [list(r) for r in m]; out = []
    while m:
        out += m.pop(0); m = [list(r) for r in zip(*m)][::-1]
    return out
def det(m):
    if len(m) == 1: return m[0][0]
    return sum((-1) ** j * m[0][j] * det([r[:j] + r[j + 1:] for r in m[1:]]) for j in range(len(m)))
def mmul(a, b): return [[sum(a[i][k] * b[k][j] for k in range(len(b))) for j in range(len(b[0]))] for i in range(len(a))]
def cells(g, v): return [[i, j] for i in range(len(g)) for j in range(len(g[i])) if g[i][j] == v]
def regions(g, v):
    h, w = len(g), len(g[0]); seen = set(); r = []
    for i, j in cells(g, v):
        if (i, j) in seen: continue
        c, st = [], [(i, j)]; seen.add((i, j))
        while st:
            a, b = st.pop(); c.append([a, b])
            for x, y in near4(a, b, h, w):
                if g[x][y] == v and (x, y) not in seen: seen.add((x, y)); st.append((x, y))
        r.append(c)
    return r

# ---- parsing
def calc(s):
    t = tokens(s); pos = [0]
    def prim():
        x = t[pos[0]]; pos[0] += 1
        if x == "(":
            v = ex(); pos[0] += 1; return v
        return int(x)
    def term():
        v = prim()
        while pos[0] < len(t) and t[pos[0]] in "*/":
            o = t[pos[0]]; pos[0] += 1; r = prim(); v = v * r if o == "*" else v // r
        return v
    def ex():
        v = term()
        while pos[0] < len(t) and t[pos[0]] in "+-":
            o = t[pos[0]]; pos[0] += 1; r = term(); v = v + r if o == "+" else v - r
        return v
    return ex()
def rpn(s):
    st = []
    for x in s.split():
        if x in ("+", "-", "*", "/"):
            b = st.pop(); a = st.pop()
            st.append(a + b if x == "+" else a - b if x == "-" else a * b if x == "*" else a // b)
        else: st.append(int(x))
    return st[-1]
def unmatched(s):
    m = {")": "(", "]": "[", "}": "{"}; st = []
    for i, c in enumerate(s):
        if c in "([{": st.append(c)
        elif c in m:
            if not st or st.pop() != m[c]: return i
    return len(s) if st else -1
