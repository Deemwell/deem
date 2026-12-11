# Benchmark C — LLM writes AIX vs Python vs Rust (gpt-4o)

Endpoint `https://api.openai.com/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.938 |
| first_try_success | 0.688 |
| mean_attempts | 1.44 |
| completion_tokens | 1349 |
| prompt_tokens | 38183 |
| gen_seconds | 31.1 |

| task | aix |
|---|---|
| fizzbuzz | ✓ 1× 35tok |
| reverse_words | ✓ 1× 25tok |
| word_freq | ✓ 1× 69tok |
| two_sum | ✓ 1× 64tok |
| binary_search | ✓ 1× 78tok |
| gcd_lcm | ✓ 1× 49tok |
| transpose | ✓ 2× 88tok |
| count_vowels | ✓ 1× 43tok |
| dedupe | ✓ 1× 38tok |
| caesar | ✓ 3× 179tok |
| merge_sorted | ✓ 2× 159tok |
| moving_average | ✓ 2× 105tok |
| perf_primes | ✗ 3× 294tok |
| perf_fib | ✓ 1× 24tok run 0.0131s |
| perf_collatz | ✓ 1× 81tok run 0.1187s |
| perf_sumsq | ✓ 1× 18tok run 0.2124s |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
