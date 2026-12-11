import sys
from collections import defaultdict

g = defaultdict(list)
for line in sys.stdin:
    parts = line.split()
    g[parts[0]].append(parts[1])
for k in sorted(g):
    print(f"{k} {len(g[k])}: {','.join(sorted(set(g[k])))}")
