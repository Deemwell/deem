# Benchmark B — Execution performance

Environment: Windows-11-10.0.22631-SP0, 12 logical CPUs, Python 3.12.4, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set (N=7).

Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| Fibonacci (recursive, n=32) | 0.649 (1.00x) | 1.300 (0.50x) | 0.015 (43.27x) | 0.017 (38.40x) | 0.013 (51.10x) | 0.013 (48.07x) | 0.039 (16.51x) | — |
| Sorting 300k ints (builtin sort) | 0.499 (1.00x) | 0.091 (5.48x) | 0.071 (7.00x) | 0.031 (16.25x) | 0.034 (14.50x) | 0.030 (16.47x) | 0.021 (23.42x) | — |
| Matrix multiplication 120x120 (loops) | 1.130 (1.00x) | 2.142 (0.53x) | 0.870 (1.30x) | 0.036 (31.13x) | — | — | 0.016 (68.91x) | — |
| Primes < 3M (sieve) | 2.098 (1.00x) | 1.743 (1.20x) | 1.359 (1.54x) | 0.056 (37.60x) | 0.119 (17.65x) | 0.046 (45.81x) | 0.020 (105.97x) | — |
| JSON build+parse 30k objects | 0.188 (1.00x) | 0.084 (2.23x) | 0.082 (2.31x) | 0.085 (2.21x) | — | — | — | — |
| Array processing 2M (filter/map/sum) | 0.475 (1.00x) | 0.836 (0.57x) | 0.449 (1.06x) | 0.046 (10.36x) | — | — | 0.031 (15.19x) | — |
| File processing 200k lines | 0.457 (1.00x) | 0.163 (2.80x) | 0.142 (3.22x) | 0.151 (3.03x) | — | — | 0.103 (4.42x) | — |
| String processing (split/upper/count) | 0.211 (1.00x) | 0.131 (1.60x) | 0.114 (1.85x) | 0.124 (1.70x) | — | — | 0.073 (2.88x) | — |
| Monte Carlo pi, 5M samples | 5.345 (1.00x) | 1.850 (2.89x) | 1.594 (3.35x) | 0.589 (9.07x) | 0.181 (29.45x) | 0.112 (47.89x) | 0.121 (44.10x) | — |
| Parallel data processing (1000 x 20k) | 6.307 (1.00x) | 0.813 (7.76x) | 0.934 (6.75x) | 0.035 (178.16x) | — | — | 0.025 (255.34x) | 2.219 (2.84x) |

Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 9.2 / 0.55 | 5.0 / 0.55 | 5.1 / None | 6.9 / None | 3.8 / None | 3.8 / None | 3.8 / 0.4 | — |
| sort | 25.1 / 0.72 | 10.0 / 0.34 | 10.1 / 0.44 | 12.8 / None | 9.3 / 0.45 | 9.3 / 0.52 | 6.0 / None | — |
| matmul | 11.2 / 0.59 | 5.8 / 0.28 | 6.0 / 0.45 | 8.4 / None | — | — | 4.1 / None | — |
| primes | 32.1 / 0.51 | 50.8 / 0.49 | 51.0 / 0.48 | 10.2 / 0.28 | 6.5 / 0.66 | 6.5 / 0.68 | 6.6 / None | — |
| json | 24.8 / 0.42 | 32.8 / 0.93 | 32.9 / 0.58 | 33.2 / 0.37 | — | — | — | — |
| array | 85.4 / 0.66 | 20.6 / 0.62 | 20.8 / 0.59 | 23.8 / None | — | — | 20.0 / 0.5 | — |
| file | 29.5 / 0.58 | 22.5 / 1.05 | 22.6 / 0.88 | 22.9 / 0.72 | — | — | 3.9 / 0.45 | — |
| strings | 24.1 / 0.37 | 17.0 / 1.31 | 17.2 / 1.37 | 17.2 / 1.64 | — | — | 8.0 / 0.64 | — |
| montecarlo | 9.3 / 0.7 | 5.1 / 0.75 | 5.2 / 0.69 | 7.2 / 0.05 | 3.8 / 0.17 | 3.8 / 0.14 | 3.8 / 0.26 | — |
| parallel | 9.2 / 0.51 | 5.3 / 4.81 | 5.4 / 3.11 | 7.4 / 4.86 | — | — | 3.9 / 0.63 | 5.2 / 0.46 |

Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) | AIX interp -O2 --no-par |
|---|---|---|---|---|---|---|---|---|
| fib | 0.695 | 1.198 | 0.019 | 0.021 | 0.260 | 0.274 | 0.584 | — |
| sort | 0.565 | 0.088 | 0.078 | 0.038 | 0.287 | 0.276 | 0.451 | — |
| matmul | 0.445 | 2.317 | 1.085 | 0.036 | — | — | 0.307 | — |
| primes | 2.312 | 1.497 | 1.448 | 0.051 | 0.678 | 0.537 | 0.616 | — |
| json | 0.194 | 0.083 | 0.105 | 0.082 | — | — | — | — |
| array | 0.510 | 0.835 | 0.426 | 0.051 | — | — | 0.246 | — |
| file | 0.454 | 0.187 | 0.150 | 0.154 | — | — | 0.556 | — |
| strings | 0.233 | 0.136 | 0.118 | 0.123 | — | — | 0.425 | — |
| montecarlo | 5.694 | 1.802 | 1.612 | 0.704 | 0.690 | 0.661 | 0.959 | — |
| parallel | 9.774 | 1.691 | 0.525 | 0.043 | — | — | 0.270 | 4.692 |

Compilation:

| task | AIX compile (ms) | AIX JIT codegen (ms) | native funcs | AIX AOT build (s) | AIX LLVM build (s) | rustc -O (s) |
|---|---|---|---|---|---|---|
| fib | 1.16 | 2.01 | 2/2 | 1.858 | 1.952 | 0.403 |
| sort | 1.43 | 2.38 | 1/2 | 1.398 | 1.353 | 0.623 |
| matmul | 2.86 | 3.07 | 3/11 | — (not in native subset (uses arrays/strings/maps)) | — | 0.944 |
| primes | 2.3 | 3.42 | 1/3 | 1.614 | 1.582 | 0.633 |
| json | 1.39 | 0.22 | 0/4 | — (not in native subset (uses arrays/strings/maps)) | — | None |
| array | 1.31 | 2.27 | 2/5 | — (not in native subset (uses arrays/strings/maps)) | — | 0.471 |
| file | 1.63 | 0.21 | 0/3 | — (not in native subset (uses arrays/strings/maps)) | — | 0.726 |
| strings | 9.96 | 0.17 | 0/5 | — (not in native subset (uses arrays/strings/maps)) | — | 1.017 |
| montecarlo | 1.98 | 2.03 | 2/2 | 1.392 | 1.491 | 0.321 |
| parallel | 1.31 | 1.38 | 1/3 | — (not in native subset (uses arrays/strings/maps)) | — | 0.723 |

C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).
