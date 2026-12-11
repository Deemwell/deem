# Benchmark B - steady (fair comparison with Rust)

Environment: Windows-11-10.0.22631-SP0, 12 CPUs, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N runs after 1 cold run (large Python: 1 run); wall-clock incl. process start; AIX AOT/LLVM = prebuilt exe, AIX JIT = `aix run --jit` (compile+JIT every run) (N=11).

## small inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| matmul | 0.312 (29.12x) | 0.020 (1.87x) | - | 0.010 (0.94x) | 0.011 |
| primes | 1.407 (79.02x) | 0.031 (1.76x) | 0.105 (5.88x) | 0.017 (0.97x) | 0.018 |

## large inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| matmul | 10.832 (137.99x) | 0.135 (1.72x) | - | 0.030 (0.38x) | 0.079 |
| primes | 33.446 (74.09x) | 0.592 (1.31x) | 2.153 (4.77x) | 0.442 (0.98x) | 0.451 |

## Build times, s

| task | scale | AIX AOT | AIX LLVM | rustc -O |
|---|---|---|---|---|
| matmul | small | - | 3.068 | 0.552 |
| primes | small | 1.138 | 2.705 | 0.327 |
| matmul | large | - | 3.084 | 0.548 |
| primes | large | 1.151 | 2.66 | 0.325 |
