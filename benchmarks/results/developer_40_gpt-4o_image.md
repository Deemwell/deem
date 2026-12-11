# Benchmark C — LLM writes AIX vs Python vs Rust (gpt-4o)

Endpoint `https://api.openai.com/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.075 |
| solved_dev | 1/20 |
| solved_test | 2/20 |
| first_try_success | 0.0 |
| mean_attempts | 2.95 |
| completion_tokens | 3000 |
| prompt_tokens | 73416 |
| total_tokens | 76416 |
| gen_seconds | 130.6 |

| task | aix |
|---|---|
| reverse_words | ✗ 3× 34tok |
| vowel_count | ✗ 3× 106tok |
| palindrome | ✗ 3× 48tok |
| caesar | ✗ 3× 127tok |
| most_common_letter | ✗ 3× 58tok |
| capitalize | ✓ 2× 13tok |
| rle | ✗ 3× 119tok |
| longest_word | ✗ 3× 38tok |
| anagram | ✗ 3× 68tok |
| unique_chars | ✗ 3× 27tok |
| fizzbuzz | ✗ 3× 122tok |
| gcd_lcm | ✗ 3× 69tok |
| digit_sum | ✗ 3× 24tok |
| fib_n | ✓ 3× 78tok |
| binary | ✗ 3× 41tok |
| perfect_numbers | ✗ 3× 119tok |
| collatz_steps | ✗ 3× 111tok |
| is_prime | ✗ 3× 51tok |
| count_primes | ✓ 2× 37tok run 0.0481s |
| collatz_longest | ✗ 3× 166tok |
| sum_sq_mod | ✗ 3× 73tok |
| two_sum | ✗ 3× 155tok |
| dedupe | ✗ 3× 51tok |
| second_largest | ✗ 3× 46tok |
| rotate | ✗ 3× 116tok |
| max_subarray | ✗ 3× 58tok |
| prefix_sums | ✗ 3× 67tok |
| merge_sorted | ✗ 3× 61tok |
| moving_avg | ✗ 3× 92tok |
| binary_search | ✗ 3× 62tok |
| transpose | ✗ 3× 91tok |
| row_sums | ✗ 3× 62tok |
| word_freq | ✗ 3× 76tok |
| group_first_letter | ✗ 3× 94tok |
| median | ✗ 3× 64tok |
| mode | ✗ 3× 41tok |
| sort_by_len | ✗ 3× 53tok |
| histogram | ✗ 3× 151tok |
| range_stats | ✗ 3× 56tok |
| dot_product | ✗ 3× 75tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
