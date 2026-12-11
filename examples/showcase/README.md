# Showcase: eight small programs, Deem next to Python

Each program has four files: `name.deem`, an idiomatic Python version `name.py`, a sample input `name.in` and the expected output `name.out`. Both versions read stdin and print to stdout; `verify.py` runs both and checks that their output is byte-identical to `name.out`.

```bash
cargo build --release
python examples/showcase/verify.py          # pip install tiktoken for the token columns
target/release/deem run examples/showcase/wordfreq.deem < examples/showcase/wordfreq.in
```

Tokens are `o200k_base` (tiktoken 0.14.0) over the file text with surrounding whitespace stripped, imports included for Python. Measured with `verify.py` on 2026-12-11; all 8 pairs produce identical output.

| program | what it does | Deem tokens | Python tokens | Deem vs Python |
|---|---|---|---|---|
| `wordfreq` | top 3 words of a text | 40 | 43 | -7% |
| `csv_report` | revenue per region from CSV, sorted, 2 decimals | 62 | 78 | -21% |
| `logs` | group log lines by level, count, distinct components | 60 | 65 | -8% |
| `matrix` | transpose, product `m*m`, trace | 46 | 75 | -39% |
| `primes` | primes below n: count, last three, twin pairs | 30 | 115 | -74% |
| `records` | parse `key=value; ...` lines, sort, average | 97 | 84 | +15% |
| `dates` | weekday, days in month, leap year | 50 | 76 | -34% |
| `fracs` | exact sum and product of fractions | 57 | 38 | +50% |
| total | | 442 | 574 | -23% |

How to read it:

* These are programs written by hand for this page, not model output, and the Python is written the way a person would write it (no code golf, no third-party packages). Eight programs are a sample, not a benchmark; the benchmark with hidden tests and model-written code is in [`benchmarks/results/final_run.md`](../../benchmarks/results/final_run.md) and summarised in [`docs/COMPARISON.md`](../../docs/COMPARISON.md).
* Deem wins where the library already has the operation (`primes`, `transpose`, `mmul`, `dayname`, `top`, `fmtf`). The Python versions of `primes` and `matrix` are long because the standard library has no sieve and no matrix product; with numpy or sympy they would be shorter.
* Deem loses where Python's standard library has a ready tool and Deem does not: `fracs` (`fractions.Fraction` overloads `+` and `*`; Deem has pair-based `frac`, `fmul`, `fsum`, and no operator overloading) and `records` (`dict(p.split("=") ...)` against an explicit loop and string-keyed maps).
* Reading several lines is a loop in Deem (`l=read() @l!=""{...  l=read()}`) because the built-in `line`, `nums`, `ws` cover only the first input line. A blank line ends the input.