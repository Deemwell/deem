# Benchmark B — Execution performance

Environment: Windows-11-10.0.22631-SP0, 12 logical CPUs, Python 3.12.4, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N warm runs after 1 cold run, wall-clock incl. process start; RSS = peak working set (N=11).

Wall time, seconds (lower is better). In brackets: speed-up vs Python (>1 = faster than Python).

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| Sorting 300k ints (builtin sort) | 0.527 (1.00x) | 0.192 (2.74x) | 0.123 (4.30x) | 0.076 (6.94x) | 0.051 (10.42x) | 0.035 (15.06x) | 0.042 (12.55x) |
| Matrix multiplication 120x120 (loops) | 0.676 (1.00x) | 0.440 (1.54x) | 0.317 (2.13x) | 0.020 (34.51x) | — | 0.015 (46.33x) | 0.010 (69.02x) |
| Primes < 3M (sieve) | 1.131 (1.00x) | 1.033 (1.10x) | 0.763 (1.48x) | 0.026 (43.34x) | 0.079 (14.35x) | 0.027 (42.21x) | 0.014 (81.37x) |
| Array processing 2M (filter/map/sum) | 0.305 (1.00x) | 0.523 (0.58x) | 0.269 (1.13x) | 0.028 (11.08x) | — | 0.022 (13.66x) | 0.022 (13.66x) |

Peak RAM (MB) / CPU utilisation (cpu-time ÷ wall-time; >1 means several cores busy):

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| sort | 25.5 / 0.65 | 10.0 / 0.73 | 10.1 / 0.64 | 12.9 / 0.62 | 9.3 / 0.62 | 8.7 / 0.45 | 6.0 / 0.37 |
| matmul | 11.4 / 0.69 | 5.9 / 0.67 | 6.3 / 0.54 | 8.2 / None | — | 4.1 / None | 4.1 / None |
| primes | 32.1 / 0.76 | 50.8 / 0.76 | 51.0 / 0.78 | 10.2 / None | 6.5 / 0.79 | 6.5 / 0.58 | 6.6 / None |
| array | 85.4 / 0.77 | 20.6 / 0.87 | 20.8 / 0.81 | 23.9 / 0.57 | — | 19.4 / 0.7 | 20.0 / 0.7 |

Cold start (first run, includes OS file cache and antivirus scan of new executables), seconds:

| task | Python 3.12 | AIX interp -O0 | AIX interp -O2 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|---|---|
| sort | 0.498 | 0.172 | 0.139 | 0.109 | 0.509 | 0.513 | 0.983 |
| matmul | 0.632 | 0.544 | 0.203 | 0.053 | — | 0.208 | 0.141 |
| primes | 1.352 | 1.012 | 0.771 | 0.028 | 0.377 | 0.326 | 0.374 |
| array | 0.301 | 0.537 | 0.282 | 0.030 | — | 0.150 | 0.143 |

Compilation:

| task | AIX compile (ms) | AIX JIT codegen (ms) | native funcs | AIX AOT build (s) | AIX LLVM build (s) | rustc -O (s) |
|---|---|---|---|---|---|---|
| sort | 2.75 | 3.67 | 1/2 | 2.058 | 2.886 | 1.232 |
| matmul | 7.53 | 9.15 | 2/11 | — (not in native subset (uses arrays/strings/maps)) | 2.997 | 0.986 |
| primes | 4.66 | 3.7 | 1/3 | 2.08 | 2.701 | 0.573 |
| array | 2.47 | 3.91 | 2/5 | — (not in native subset (uses arrays/strings/maps)) | 2.815 | 0.737 |

C reference: not measured — no C compiler is installed on the benchmark machine (the GNU Rust toolchain ships a linker only).
