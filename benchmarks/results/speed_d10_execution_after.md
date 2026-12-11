# Benchmark B — Execution performance

Environment: Windows-11-10.0.22631-SP0, 12 logical CPUs, Python 3.12.4, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set (N=11).

Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| Sorting 300k ints (builtin sort) | 0.198 (1.00x) | 0.062 (3.17x) | 0.044 (4.52x) | 0.022 (9.03x) | 0.019 (10.14x) | 0.014 (13.74x) | 0.013 (14.98x) |
| Matrix multiplication 120x120 (loops) | 0.236 (1.00x) | 0.211 (1.12x) | 0.171 (1.38x) | 0.016 (15.04x) | — | 0.009 (27.79x) | 0.008 (28.12x) |
| Primes < 3M (sieve) | 1.096 (1.00x) | 1.301 (0.84x) | 0.968 (1.13x) | 0.032 (34.57x) | 0.104 (10.56x) | 0.017 (63.34x) | 0.018 (61.56x) |
| Array processing 2M (filter/map/sum) | 0.384 (1.00x) | 0.665 (0.58x) | 0.348 (1.11x) | 0.034 (11.47x) | — | 0.023 (16.86x) | 0.028 (13.68x) |

Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| sort | 24.8 / 0.71 | 10.0 / 0.5 | 10.1 / 0.71 | 12.9 / None | 9.3 / None | 8.7 / None | 6.0 / None |
| matmul | 11.2 / 0.79 | 5.9 / 0.82 | 6.2 / 0.82 | 8.2 / None | — | 4.1 / None | 4.1 / None |
| primes | 32.1 / 0.86 | 50.8 / 0.86 | 51.0 / 0.87 | 10.2 / 0.49 | 6.5 / 0.75 | 6.5 / None | 6.6 / None |
| array | 85.4 / 0.77 | 20.6 / 0.87 | 20.8 / 0.81 | 23.9 / 0.47 | — | 19.4 / None | 20.0 / 0.56 |

Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| sort | 0.213 | 0.065 | 0.046 | 0.023 | 0.122 | 0.111 | 0.207 |
| matmul | 0.284 | 0.218 | 0.173 | 0.018 | — | 0.104 | 0.108 |
| primes | 1.087 | 1.302 | 0.978 | 0.035 | 0.499 | 0.139 | 0.452 |
| array | 0.396 | 0.680 | 0.351 | 0.036 | — | 0.153 | 0.162 |

Compilation:

| task | AIX compile (ms) | AIX JIT codegen (ms) | native funcs | AIX AOT build (s) | AIX LLVM build (s) | rustc -O (s) |
|---|---|---|---|---|---|---|
| sort | 1.05 | 2.73 | 1/2 | 0.971 | 2.234 | 0.601 |
| matmul | 1.87 | 4.93 | 2/11 | — (not in native subset (uses arrays/strings/maps)) | 2.64 | 0.449 |
| primes | 1.9 | 1.54 | 1/3 | 0.871 | 1.98 | 0.553 |
| array | 1.2 | 1.77 | 2/5 | — (not in native subset (uses arrays/strings/maps)) | 2.1 | 0.336 |

C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).
