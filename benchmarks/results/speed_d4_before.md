# Benchmark B — Execution performance

Environment: Windows-11-10.0.22631-SP0, 12 logical CPUs, Python 3.12.4, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set (N=7).

Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| Fibonacci (recursive, n=32) | 1.519 (1.00x) | 2.671 (0.57x) | 0.025 (59.56x) | 0.030 (50.46x) | 0.018 (83.00x) | 0.020 (75.57x) | 0.036 (42.43x) | — |
| Sorting 300k ints (builtin sort) | 0.626 (1.00x) | 0.177 (3.54x) | 0.141 (4.44x) | 0.064 (9.86x) | 0.054 (11.58x) | 0.044 (14.07x) | 0.035 (17.79x) | — |
| Matrix multiplication 120x120 (loops) | 0.841 (1.00x) | 0.643 (1.31x) | 0.526 (1.60x) | 0.053 (15.83x) | — | — | 0.023 (36.56x) | — |
| Primes < 3M (sieve) | 3.650 (1.00x) | 2.740 (1.33x) | 2.473 (1.48x) | 0.114 (32.10x) | 0.235 (15.50x) | 0.090 (40.38x) | 0.038 (95.80x) | — |
| JSON build+parse 30k objects | 0.400 (1.00x) | 0.166 (2.42x) | 0.168 (2.38x) | 0.168 (2.38x) | — | — | — | — |
| Array processing 2M (filter/map/sum) | 1.087 (1.00x) | 1.692 (0.64x) | 0.913 (1.19x) | 0.080 (13.64x) | — | — | 0.102 (10.69x) | — |
| File processing 200k lines | 0.966 (1.00x) | 0.317 (3.05x) | 0.252 (3.84x) | 0.305 (3.16x) | — | — | 0.161 (6.01x) | — |
| String processing (split/upper/count) | 0.380 (1.00x) | 0.216 (1.76x) | 0.192 (1.98x) | 0.189 (2.01x) | — | — | 0.127 (2.99x) | — |
| Monte Carlo pi, 5M samples | 12.362 (1.00x) | 3.674 (3.37x) | 2.458 (5.03x) | 0.069 (180.46x) | 0.046 (266.99x) | 0.036 (345.30x) | 0.029 (426.27x) | — |
| Parallel data processing (1000 x 20k) | 3.776 (1.00x) | 0.432 (8.73x) | 0.309 (12.24x) | 0.033 (115.12x) | — | — | 0.019 (200.85x) | 1.633 (2.31x) |

Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 9.2 / 0.63 | 4.9 / 0.61 | 5.1 / 0.61 | 6.9 / None | 3.8 / None | 3.8 / 0.78 | 3.8 / 0.44 | — |
| sort | 25.5 / 0.5 | 10.0 / 0.62 | 10.1 / 0.55 | 12.8 / 0.49 | 9.3 / 0.29 | 9.3 / 0.35 | 6.0 / 0.44 | — |
| matmul | 11.3 / 0.58 | 5.7 / 0.63 | 6.1 / 0.59 | 8.3 / 0.59 | — | — | 4.1 / 0.68 | — |
| primes | 32.1 / 0.62 | 50.8 / 0.7 | 51.0 / 0.59 | 10.2 / 0.55 | 6.5 / 0.6 | 6.5 / 0.35 | 6.6 / 0.41 | — |
| json | 24.8 / 0.47 | 32.7 / 0.85 | 32.9 / 0.84 | 33.1 / 1.12 | — | — | — | — |
| array | 84.7 / 0.57 | 20.6 / 0.65 | 20.7 / 0.62 | 23.9 / 0.59 | — | — | 20.0 / 0.31 | — |
| file | 29.5 / 0.55 | 22.4 / 1.09 | 22.5 / 1.18 | 22.8 / 1.02 | — | — | 3.9 / 0.58 | — |
| strings | 24.2 / 0.58 | 16.8 / 1.3 | 17.0 / 0.9 | 17.3 / 1.24 | — | — | 8.0 / 0.62 | — |
| montecarlo | 9.2 / 0.63 | 5.1 / 0.64 | 5.2 / 0.68 | 7.3 / 0.46 | 3.9 / None | 3.9 / 0.44 | 3.8 / None | — |
| parallel | 9.3 / 0.51 | 5.3 / 9.21 | 5.5 / 9.72 | 7.4 / 4.77 | — | — | 3.9 / 0.83 | 5.1 / 0.45 |

Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 1.568 | 2.705 | 0.030 | 0.033 | 0.396 | 0.375 | 0.699 | — |
| sort | 0.678 | 0.216 | 0.155 | 0.066 | 0.476 | 0.384 | 0.779 | — |
| matmul | 0.898 | 0.690 | 0.553 | 0.069 | — | — | 0.385 | — |
| primes | 3.346 | 2.694 | 2.678 | 0.114 | 1.388 | 1.168 | 1.175 | — |
| json | 0.415 | 0.186 | 0.200 | 0.206 | — | — | — | — |
| array | 1.073 | 2.017 | 0.967 | 0.097 | — | — | 0.730 | — |
| file | 0.948 | 0.313 | 0.267 | 0.306 | — | — | 1.339 | — |
| strings | 0.388 | 0.235 | 0.186 | 0.183 | — | — | 1.003 | — |
| montecarlo | 11.183 | 3.600 | 2.267 | 0.088 | 0.291 | 0.316 | 0.473 | — |
| parallel | 4.112 | 0.487 | 0.299 | 0.035 | — | — | 0.216 | 1.626 |

Compilation:

| task | AIX compile (ms) | AIX JIT codegen (ms) | native funcs | AIX AOT build (s) | AIX LLVM build (s) | rustc -O (s) |
|---|---|---|---|---|---|---|
| fib | 2.35 | 4.27 | 2/2 | 4.16 | 3.096 | 0.704 |
| sort | 3.15 | 4.2 | 1/2 | 3.049 | 2.813 | 1.301 |
| matmul | 7.42 | 8.05 | 3/11 | — (not in native subset (uses arrays/strings/maps)) | — | 1.293 |
| primes | 4.07 | 5.86 | 1/3 | 2.669 | 2.892 | 0.814 |
| json | 3.19 | 0.29 | 0/4 | — (not in native subset (uses arrays/strings/maps)) | — | None |
| array | 2.4 | 4.52 | 2/5 | — (not in native subset (uses arrays/strings/maps)) | — | 0.945 |
| file | 4.29 | 0.28 | 0/3 | — (not in native subset (uses arrays/strings/maps)) | — | 1.376 |
| strings | 27.42 | 0.29 | 0/5 | — (not in native subset (uses arrays/strings/maps)) | — | 2.04 |
| montecarlo | 2.76 | 3.07 | 2/2 | 2.433 | 2.798 | 0.566 |
| parallel | 2.84 | 5.14 | 1/3 | — (not in native subset (uses arrays/strings/maps)) | — | 1.374 |

C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).
