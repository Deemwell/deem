def work(x):
    s = 0
    for i in range(20000):
        s += (x * i + i // 3) % 7
    return s

r = [work(x) for x in range(1000)]
print(sum(r), r[999])
