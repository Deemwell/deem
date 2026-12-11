p = "py_bench_file.tmp"
n = 200000
with open(p, "w") as fh:
    fh.write("\n".join(f"{i},item{i},{i * 7 % 1000}" for i in range(n)) + "\n")
total = 0
cnt = 0
with open(p) as fh:
    for line in fh:
        f = line.rstrip("\n").split(",")
        v = int(f[2])
        if v > 500:
            total += v
            cnt += 1
print(cnt, total)
