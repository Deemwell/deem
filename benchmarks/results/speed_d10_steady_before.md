# Benchmark B - steady (fair comparison with Rust)

Environment: Windows-11-10.0.22631-SP0, 12 CPUs, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N runs after 1 cold run (large Python: 1 run); wall-clock incl. process start; AIX AOT/LLVM = prebuilt exe, AIX JIT = `aix run --jit` (compile+JIT every run) (N=11).

## small inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| matmul | 0.317 (30.77x) | 0.021 (2.09x) | - | 0.015 (1.49x) | 0.010 |
| primes | 1.411 (78.82x) | 0.033 (1.85x) | 0.105 (5.85x) | 0.035 (1.97x) | 0.018 |

## large inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| matmul | 9.648 (123.38x) | 0.134 (1.72x) | - | 0.211 (2.70x) | 0.078 |
| primes | 30.898 (68.68x) | 0.590 (1.31x) | 2.155 (4.79x) | 0.731 (1.63x) | 0.450 |

## Build times, s

| task | scale | AIX AOT | AIX LLVM | rustc -O |
|---|---|---|---|---|
| matmul | small | - | 1.701 | 0.539 |
| primes | small | 1.147 | 1.618 | 0.318 |
| matmul | large | - | 1.67 | 0.582 |
| primes | large | 1.149 | 1.605 | 0.31 |
