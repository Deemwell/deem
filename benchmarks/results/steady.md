# Benchmark B - steady (fair comparison with Rust)

Environment: Windows-11-10.0.22631-SP0, 12 CPUs, rustc 1.99.1 (58cf8f9c3 2026-10-13), aix 0.1.0 (binary format v1).
Method: median of N runs after 1 cold run (large Python: 1 run); wall-clock incl. process start; AIX AOT/LLVM = prebuilt exe, AIX JIT = `aix run --jit` (compile+JIT every run) (N=7).

## small inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| file | 1.137 (8.15x) | 0.275 (1.97x) | - | 0.090 (0.64x) | 0.140 |
| strings | 0.387 (3.31x) | 0.187 (1.59x) | - | 0.064 (0.55x) | 0.117 |

## large inputs - wall time, s (ratio to Rust in brackets)

| task | Python 3.12 | AIX JIT | AIX AOT | AIX LLVM | Rust (rustc -O) |
|---|---|---|---|---|---|
| file | 13.493 (6.57x) | 3.960 (1.93x) | - | 1.269 (0.62x) | 2.055 |
| strings | 4.731 (2.64x) | 2.584 (1.44x) | - | 0.874 (0.49x) | 1.795 |

## Build times, s

| task | scale | AIX AOT | AIX LLVM | rustc -O |
|---|---|---|---|---|
| file | small | - | 3.82 | 1.149 |
| strings | small | - | 6.879 | 1.577 |
| file | large | - | 7.307 | 2.211 |
| strings | large | - | 8.121 | 2.986 |
