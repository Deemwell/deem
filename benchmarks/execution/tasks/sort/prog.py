n = 300000
x = 42
xs = []
for i in range(n):
    x = (x * 1103515245 + 12345) % 2147483648
    xs.append(x % 1000000)
s = sorted(xs)
print(s[0], s[n // 2], s[n - 1], len(s))
