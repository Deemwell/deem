import sys

r = [dict(p.split("=") for p in line.strip().split("; ")) for line in sys.stdin]
for m in sorted(r, key=lambda m: int(m["age"])):
    print(f"{m['name']} ({m['age']}) {m['city']}")
print(f"{sum(int(m['age']) for m in r) / len(r):.1f}")
