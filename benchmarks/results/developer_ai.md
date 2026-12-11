# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (ai format).

| metric | aix |
|---|---|
| success_rate | 0.125 |
| first_try_success | 0.125 |
| mean_attempts | 2.75 |
| completion_tokens | 2883 |
| prompt_tokens | 57917 |
| gen_seconds | 142.2 |

| task | aix |
|---|---|
| fizzbuzz | ✗ 3× 139tok |
| reverse_words | ✗ 3× 78tok |
| word_freq | ✗ 3× 204tok |
| two_sum | ✗ 3× 187tok |
| binary_search | ✓ 1× 93tok |
| gcd_lcm | ✗ 3× 162tok |
| transpose | ✗ 3× 165tok |
| count_vowels | ✗ 3× 247tok |
| dedupe | ✗ 3× 166tok |
| caesar | ✗ 3× 162tok |
| merge_sorted | ✗ 3× 312tok |
| moving_average | ✗ 3× 198tok |
| perf_primes | ✗ 3× 429tok |
| perf_fib | ✓ 1× 27tok run 0.0127s |
| perf_collatz | ✗ 3× 240tok |
| perf_sumsq | ✗ 3× 74tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
