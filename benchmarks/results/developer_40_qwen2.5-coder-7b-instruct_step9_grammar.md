# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format), AIX constrained by spec/aix.gbnf.

| metric | aix |
|---|---|
| success_rate | 0.35 |
| solved_dev | 7/20 |
| solved_test | 7/20 |
| first_try_success | 0.225 |
| mean_attempts | 2.48 |
| completion_tokens | 6711 |
| prompt_tokens | 166100 |
| total_tokens | 172811 |
| gen_seconds | 429.8 |

| task | aix |
|---|---|
| reverse_words | ✓ 1× 4tok |
| vowel_count | ✗ 3× 99tok |
| palindrome | ✗ 3× 36tok |
| caesar | ✗ 3× 78tok |
| most_common_letter | ✗ 3× 120tok |
| capitalize | ✓ 2× 55tok |
| rle | ✗ 3× 64tok |
| longest_word | ✓ 2× 48tok |
| anagram | ✗ 3× 134tok |
| unique_chars | ✗ 3× 58tok |
| fizzbuzz | ✗ 3× 96tok |
| gcd_lcm | ✗ 3× 102tok |
| digit_sum | ✓ 1× 25tok |
| fib_n | ✓ 3× 102tok |
| binary | ✓ 1× 18tok |
| perfect_numbers | ✗ 3× 166tok |
| collatz_steps | ✓ 1× 38tok |
| is_prime | ✓ 3× 135tok |
| count_primes | ✗ 3× 90tok |
| collatz_longest | ✗ 3× 210tok |
| sum_sq_mod | ✓ 1× 24tok run 0.0347s |
| two_sum | ✓ 1× 52tok |
| dedupe | ✗ 3× 85tok |
| second_largest | ✗ 3× 78tok |
| rotate | ✓ 1× 16tok |
| max_subarray | ✓ 1× 4tok |
| prefix_sums | ✗ 3× 41tok |
| merge_sorted | ✗ 3× 105tok |
| moving_avg | ✗ 3× 104tok |
| binary_search | ✓ 2× 44tok |
| transpose | ✗ 3× 168tok |
| row_sums | ✗ 3× 83tok |
| word_freq | ✓ 1× 36tok |
| group_first_letter | ✗ 3× 120tok |
| median | ✗ 3× 132tok |
| mode | ✗ 3× 94tok |
| sort_by_len | ✗ 3× 48tok |
| histogram | ✗ 3× 136tok |
| range_stats | ✗ 3× 63tok |
| dot_product | ✗ 3× 3600tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
