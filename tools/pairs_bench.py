"""Alternating old/new `deem run --jit` timing (median of N pairs) on Benchmark B tasks.
usage: py -3.12 tools/pairs_bench.py OLD_DEEM NEW_DEEM N OUT.json
"""
import json
import statistics
import subprocess
import sys
import time

import os
old, new, n, out = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
tasks = ["fib", "sort", "matmul", "primes", "json", "array", "file", "strings", "montecarlo", "parallel"]
res = {}
for t in tasks:
    p = f"benchmarks/execution/tasks/{t}/prog.deem"
    a, b = [], []
    for i in range(n + 1):
        order = ((old, a), (new, b)) if i % 2 == 0 else ((new, b), (old, a))
        for exe, lst in order:
            t0 = time.perf_counter()
            subprocess.run([exe, "run", "--jit", p], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            lst.append((time.perf_counter() - t0) * 1000)
    a, b = a[1:], b[1:]
    ma, mb = statistics.median(a), statistics.median(b)
    res[t] = {"old_ms": ma, "new_ms": mb, "new_over_old": mb / ma}
    print(t, round(ma, 1), round(mb, 1), round(mb / ma, 3), flush=True)
json.dump(res, open(out, "w"), indent=1)
