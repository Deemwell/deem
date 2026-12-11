n = 120
a = [[float((i * j) % 7 + 1) for j in range(n)] for i in range(n)]
b = [[float((i + j) % 5 + 1) for j in range(n)] for i in range(n)]
c = [[0.0] * n for _ in range(n)]
for i in range(n):
    ai = a[i]
    row = [0.0] * n
    for k in range(n):
        aik = ai[k]
        bk = b[k]
        for j in range(n):
            row[j] += aik * bk[j]
    c[i] = row
t = 0.0
for i in range(n):
    t += c[i][i]
print(t, c[7][11])
