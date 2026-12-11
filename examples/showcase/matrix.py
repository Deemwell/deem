import sys

m = [list(map(int, line.split())) for line in sys.stdin]
for row in zip(*m):
    print(*row)
for r in m:
    print(*[sum(a * b for a, b in zip(r, c)) for c in zip(*m)])
print(sum(m[i][i] for i in range(len(m))))
