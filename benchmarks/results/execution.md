# Benchmark B — Execution performance

Environment: Windows-11-10.0.22631-SP0, 12 logical CPUs, Python 3.12.4, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set (N=11).

Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| Fibonacci (recursive, n=32) | 1.285 (1.00x) | 2.258 (0.57x) | 0.020 (64.57x) | 0.022 (58.94x) | 0.015 (86.82x) | 0.016 (79.81x) | 0.027 (46.90x) | — |
| Sorting 300k ints (builtin sort) | 0.533 (1.00x) | 0.100 (5.36x) | 0.060 (8.90x) | 0.029 (18.70x) | 0.025 (21.32x) | 0.023 (23.07x) | 0.017 (31.91x) | — |
| Matrix multiplication 120x120 (loops) | 0.330 (1.00x) | 0.265 (1.25x) | 0.212 (1.55x) | 0.024 (13.76x) | — | — | 0.011 (30.29x) | — |
| Primes < 3M (sieve) | 1.494 (1.00x) | 1.271 (1.18x) | 0.956 (1.56x) | 0.040 (36.98x) | 0.110 (13.61x) | 0.036 (41.85x) | 0.018 (82.08x) | — |
| JSON build+parse 30k objects | 0.152 (1.00x) | 0.070 (2.17x) | 0.069 (2.20x) | 0.071 (2.13x) | — | — | — | — |
| Array processing 2M (filter/map/sum) | 0.397 (1.00x) | 0.681 (0.58x) | 0.349 (1.14x) | 0.035 (11.35x) | — | — | 0.028 (13.99x) | — |
| File processing 200k lines | 0.365 (1.00x) | 0.142 (2.57x) | 0.125 (2.93x) | 0.119 (3.07x) | — | — | 0.070 (5.23x) | — |
| String processing (split/upper/count) | 0.166 (1.00x) | 0.116 (1.43x) | 0.107 (1.55x) | 0.108 (1.54x) | — | — | 0.059 (2.82x) | — |
| Monte Carlo pi, 5M samples | 4.819 (1.00x) | 1.733 (2.78x) | 0.938 (5.14x) | 0.039 (124.20x) | 0.034 (143.85x) | 0.024 (203.33x) | 0.023 (213.23x) | — |
| Parallel data processing (1000 x 20k) | 3.353 (1.00x) | 0.372 (9.02x) | 0.272 (12.33x) | 0.031 (109.22x) | — | — | 0.020 (165.18x) | 1.409 (2.38x) |

Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 9.2 / 0.55 | 5.0 / 0.52 | 5.1 / 0.78 | 7.0 / 0.72 | 3.8 / None | 3.8 / 0.97 | 3.8 / None | — |
| sort | 25.1 / 0.62 | 10.0 / 0.63 | 10.1 / 0.26 | 12.9 / None | 9.3 / 0.62 | 9.3 / None | 6.0 / None | — |
| matmul | 11.2 / 0.71 | 6.1 / 0.77 | 6.1 / 0.74 | 8.6 / None | — | — | 4.1 / None | — |
| primes | 32.1 / 0.79 | 50.8 / 0.77 | 51.0 / 0.74 | 10.3 / 0.39 | 6.5 / 0.85 | 6.5 / 0.44 | 6.6 / None | — |
| json | 25.1 / 0.82 | 32.8 / 0.67 | 33.0 / 0.45 | 33.2 / 0.44 | — | — | — | — |
| array | 85.1 / 0.75 | 20.6 / 0.78 | 20.7 / 0.67 | 23.9 / 0.45 | — | — | 20.0 / 0.55 | — |
| file | 29.5 / 0.77 | 22.4 / 0.77 | 22.6 / 0.63 | 22.8 / 0.66 | — | — | 3.9 / 0.67 | — |
| strings | 24.1 / 0.75 | 17.5 / 1.75 | 17.7 / 2.2 | 17.9 / 1.59 | — | — | 8.0 / 0.8 | — |
| montecarlo | 9.2 / 0.79 | 5.1 / 0.7 | 5.2 / 0.7 | 7.4 / 0.4 | 3.9 / 0.47 | 3.9 / 0.66 | 3.8 / 0.69 | — |
| parallel | 9.3 / 0.73 | 5.3 / 10.17 | 5.5 / 9.65 | 7.5 / 5.6 | — | — | 4.0 / 0.77 | 5.2 / 0.68 |

Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 1.117 | 2.661 | 0.034 | 0.028 | 0.519 | 0.455 | 0.897 | — |
| sort | 0.549 | 0.149 | 0.068 | 0.033 | 0.179 | 0.160 | 0.283 | — |
| matmul | 0.330 | 0.271 | 0.213 | 0.027 | — | — | 0.143 | — |
| primes | 1.597 | 1.256 | 0.964 | 0.043 | 0.504 | 0.418 | 0.483 | — |
| json | 0.156 | 0.070 | 0.069 | 0.071 | — | — | — | — |
| array | 0.401 | 0.682 | 0.344 | 0.037 | — | — | 0.169 | — |
| file | 0.367 | 0.148 | 0.122 | 0.122 | — | — | 0.394 | — |
| strings | 0.186 | 0.118 | 0.109 | 0.107 | — | — | 0.362 | — |
| montecarlo | 4.786 | 1.732 | 0.933 | 0.042 | 0.174 | 0.154 | 0.274 | — |
| parallel | 3.180 | 0.437 | 0.336 | 0.032 | — | — | 0.178 | 1.595 |

Compilation:

| task | AIX compile (ms) | AIX JIT codegen (ms) | native funcs | AIX AOT build (s) | AIX LLVM build (s) | rustc -O (s) |
|---|---|---|---|---|---|---|
| fib | 2.3 | 3.39 | 2/2 | 3.804 | 2.686 | 0.778 |
| sort | 3.63 | 6.24 | 1/2 | 2.568 | 2.867 | 1.212 |
| matmul | 7.82 | 6.09 | 3/11 | — (not in native subset (uses arrays/strings/maps)) | — | 1.392 |
| primes | 6.04 | 7.92 | 1/3 | 2.528 | 2.956 | 0.676 |
| json | 2.21 | 0.36 | 0/4 | — (not in native subset (uses arrays/strings/maps)) | — | None |
| array | 2.73 | 5.88 | 2/5 | — (not in native subset (uses arrays/strings/maps)) | — | 0.906 |
| file | 3.23 | 0.88 | 0/3 | — (not in native subset (uses arrays/strings/maps)) | — | 1.418 |
| strings | 25.5 | 0.3 | 0/5 | — (not in native subset (uses arrays/strings/maps)) | — | 1.836 |
| montecarlo | 2.85 | 6.16 | 2/2 | 2.784 | 3.082 | 0.635 |
| parallel | 2.92 | 2.4 | 1/3 | — (not in native subset (uses arrays/strings/maps)) | — | 1.144 |

C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).
