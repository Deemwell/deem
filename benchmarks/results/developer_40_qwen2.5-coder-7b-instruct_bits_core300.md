# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://127.0.0.1:1243/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.125 |
| solved_dev | 3/20 |
| solved_test | 2/20 |
| first_try_success | 0.05 |
| mean_attempts | 2.85 |
| completion_tokens | 5558 |
| prompt_tokens | 56032 |
| total_tokens | 61590 |
| gen_seconds | 110.7 |

| task | aix |
|---|---|
| reverse_words | ✓ 2× 54tok |
| vowel_count | ✗ 3× 129tok |
| palindrome | ✗ 3× 90tok |
| caesar | ✗ 3× 144tok |
| most_common_letter | ✗ 3× 154tok |
| capitalize | ✗ 3× 84tok |
| rle | ✗ 3× 81tok |
| longest_word | ✗ 3× 82tok |
| anagram | ✗ 3× 136tok |
| unique_chars | ✗ 3× 93tok |
| fizzbuzz | ✓ 1× 78tok |
| gcd_lcm | ✗ 3× 193tok |
| digit_sum | ✗ 3× 108tok |
| fib_n | ✓ 3× 127tok |
| binary | ✗ 3× 48tok |
| perfect_numbers | ✗ 3× 131tok |
| collatz_steps | ✓ 2× 106tok |
| is_prime | ✗ 3× 135tok |
| count_primes | ✗ 3× 156tok |
| collatz_longest | ✗ 3× 297tok |
| sum_sq_mod | ✗ 3× 90tok |
| two_sum | ✗ 3× 168tok |
| dedupe | ✗ 3× 87tok |
| second_largest | ✓ 1× 44tok |
| rotate | ✗ 3× 108tok |
| max_subarray | ✗ 3× 504tok |
| prefix_sums | ✗ 3× 138tok |
| merge_sorted | ✗ 3× 150tok |
| moving_avg | ✗ 3× 147tok |
| binary_search | ✗ 3× 172tok |
| transpose | ✗ 3× 225tok |
| row_sums | ✗ 3× 105tok |
| word_freq | ✗ 3× 131tok |
| group_first_letter | ✗ 3× 150tok |
| median | ✗ 3× 165tok |
| mode | ✗ 3× 210tok |
| sort_by_len | ✗ 3× 96tok |
| histogram | ✗ 3× 197tok |
| range_stats | ✗ 3× 104tok |
| dot_product | ✗ 3× 141tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
