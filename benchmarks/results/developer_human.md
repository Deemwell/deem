# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix | python | rust |
|---|---|---|---|
| success_rate | 0.125 | 1.0 | 0.75 |
| first_try_success | 0.125 | 0.75 | 0.562 |
| mean_attempts | 2.75 | 1.25 | 1.69 |
| completion_tokens | 2868 | 1378 | 3188 |
| prompt_tokens | 58719 | 1979 | 5400 |
| gen_seconds | 141.9 | 64.3 | 108.1 |

| task | aix | python | rust |
|---|---|---|---|
| fizzbuzz | ✗ 3× 139tok | ✓ 1× 77tok | ✓ 1× 92tok |
| reverse_words | ✗ 3× 58tok | ✓ 1× 27tok | ✓ 1× 44tok |
| word_freq | ✗ 3× 207tok | ✓ 1× 67tok | ✗ 3× 483tok |
| two_sum | ✗ 3× 187tok | ✓ 2× 122tok | ✓ 1× 176tok |
| binary_search | ✓ 1× 93tok | ✓ 1× 129tok | ✓ 1× 195tok |
| gcd_lcm | ✗ 3× 162tok | ✓ 2× 21tok | ✓ 1× 170tok |
| transpose | ✗ 3× 165tok | ✓ 1× 55tok | ✓ 2× 184tok |
| count_vowels | ✗ 3× 250tok | ✓ 2× 63tok | ✓ 2× 149tok |
| dedupe | ✗ 3× 168tok | ✓ 1× 64tok | ✓ 2× 139tok |
| caesar | ✗ 3× 171tok | ✓ 1× 104tok | ✓ 1× 170tok |
| merge_sorted | ✗ 3× 312tok | ✓ 1× 187tok | ✓ 1× 204tok |
| moving_average | ✗ 3× 186tok | ✓ 2× 102tok | ✓ 1× 129tok |
| perf_primes | ✗ 3× 429tok | ✓ 1× 149tok run 0.4319s | ✗ 3× 388tok |
| perf_fib | ✓ 1× 27tok run 0.0123s | ✓ 1× 56tok run 0.6741s | ✓ 1× 68tok run 0.0167s |
| perf_collatz | ✗ 3× 240tok | ✓ 1× 127tok run 4.3238s | ✗ 3× 420tok |
| perf_sumsq | ✗ 3× 74tok | ✓ 1× 28tok run 1.5056s | ✗ 3× 177tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
