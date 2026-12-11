n = 3000000
p = [True] * (n + 1)
p[0] = p[1] = False
i = 2
while i * i <= n:
    if p[i]:
        j = i * i
        while j <= n:
            p[j] = False
            j += i
    i += 1
c = 0
last = 0
for k in range(n + 1):
    if p[k]:
        c += 1
        last = k
print(c, last)
