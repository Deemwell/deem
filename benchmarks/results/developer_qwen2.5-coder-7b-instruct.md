# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.5 |
| first_try_success | 0.375 |
| mean_attempts | 2.19 |
| completion_tokens | 2210 |
| prompt_tokens | 28797 |
| gen_seconds | 128.1 |

| task | aix |
|---|---|
| fizzbuzz | ✓ 1× 43tok |
| reverse_words | ✗ 3× 120tok |
| word_freq | ✗ 3× 213tok |
| two_sum | ✗ 3× 220tok |
| binary_search | ✓ 1× 93tok |
| gcd_lcm | ✓ 2× 77tok |
| transpose | ✓ 1× 38tok |
| count_vowels | ✗ 3× 135tok |
| dedupe | ✓ 1× 32tok |
| caesar | ✗ 3× 263tok |
| merge_sorted | ✗ 3× 285tok |
| moving_average | ✓ 3× 171tok |
| perf_primes | ✗ 3× 321tok |
| perf_fib | ✓ 1× 27tok run 0.0131s |
| perf_collatz | ✓ 1× 62tok run 0.121s |
| perf_sumsq | ✗ 3× 110tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
