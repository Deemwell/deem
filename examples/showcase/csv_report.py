import sys

t = {}
next(sys.stdin)
for line in sys.stdin:
    r, item, q, p = line.strip().split(",")
    t[r] = t.get(r, 0) + float(q) * float(p)
for r in sorted(t, key=lambda r: -t[r]):
    print(r, f"{t[r]:.2f}")
