n = int(input())
sieve = [True] * n
sieve[:2] = [False, False]
for i in range(2, int(n ** 0.5) + 1):
    if sieve[i]:
        for j in range(i * i, n, i):
            sieve[j] = False
p = [i for i in range(n) if sieve[i]]
print(len(p), p[-3:], sum(1 for a, b in zip(p, p[1:]) if b - a == 2))
