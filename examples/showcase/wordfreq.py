import sys
from collections import Counter

c = Counter(w for line in sys.stdin for w in line.lower().split())
for w, n in c.most_common(3):
    print(w, n)
