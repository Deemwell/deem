# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix | python |
|---|---|---|
| success_rate | 0.375 | 0.95 |
| solved_dev | 8/20 | 20/20 |
| solved_test | 7/20 | 18/20 |
| first_try_success | 0.225 | 0.875 |
| mean_attempts | 2.48 | 1.2 |
| completion_tokens | 3196 | 3043 |
| prompt_tokens | 162826 | 7559 |
| total_tokens | 166022 | 10602 |
| gen_seconds | 293.5 | 170.2 |

| task | aix | python |
|---|---|---|
| reverse_words | ✓ 1× 4tok | ✓ 1× 39tok |
| vowel_count | ✗ 3× 113tok | ✓ 1× 47tok |
| palindrome | ✗ 3× 36tok | ✓ 1× 30tok |
| caesar | ✗ 3× 78tok | ✗ 3× 240tok |
| most_common_letter | ✗ 3× 120tok | ✓ 1× 66tok |
| capitalize | ✓ 2× 55tok | ✓ 1× 51tok |
| rle | ✗ 3× 64tok | ✓ 1× 55tok |
| longest_word | ✓ 2× 39tok | ✓ 1× 33tok |
| anagram | ✓ 3× 135tok | ✓ 1× 82tok |
| unique_chars | ✗ 3× 58tok | ✓ 1× 44tok |
| fizzbuzz | ✗ 3× 96tok | ✓ 1× 83tok |
| gcd_lcm | ✗ 3× 78tok | ✓ 1× 44tok |
| digit_sum | ✓ 1× 25tok | ✓ 1× 16tok |
| fib_n | ✓ 3× 102tok | ✓ 1× 40tok |
| binary | ✓ 1× 18tok | ✓ 1× 13tok |
| perfect_numbers | ✗ 3× 166tok | ✓ 2× 130tok |
| collatz_steps | ✓ 1× 38tok | ✓ 1× 62tok |
| is_prime | ✓ 3× 135tok | ✓ 1× 74tok |
| count_primes | ✗ 3× 87tok | ✓ 1× 113tok run 13.9144s |
| collatz_longest | ✗ 3× 222tok | ✗ 3× 348tok |
| sum_sq_mod | ✓ 1× 24tok run 0.05s | ✓ 1× 29tok run 1.5502s |
| two_sum | ✓ 1× 52tok | ✓ 2× 139tok |
| dedupe | ✗ 3× 85tok | ✓ 1× 43tok |
| second_largest | ✗ 3× 57tok | ✓ 1× 62tok |
| rotate | ✓ 1× 16tok | ✓ 1× 45tok |
| max_subarray | ✓ 1× 4tok | ✓ 1× 92tok |
| prefix_sums | ✗ 3× 41tok | ✓ 1× 53tok |
| merge_sorted | ✗ 3× 105tok | ✓ 3× 176tok |
| moving_avg | ✗ 3× 123tok | ✓ 1× 113tok |
| binary_search | ✓ 2× 42tok | ✓ 1× 34tok |
| transpose | ✗ 3× 168tok | ✓ 1× 116tok |
| row_sums | ✗ 3× 83tok | ✓ 1× 52tok |
| word_freq | ✓ 1× 36tok | ✓ 1× 64tok |
| group_first_letter | ✗ 3× 120tok | ✓ 1× 54tok |
| median | ✗ 3× 123tok | ✓ 1× 31tok |
| mode | ✗ 3× 94tok | ✓ 1× 72tok |
| sort_by_len | ✗ 3× 45tok | ✓ 1× 37tok |
| histogram | ✗ 3× 136tok | ✓ 1× 92tok |
| range_stats | ✗ 3× 63tok | ✓ 1× 55tok |
| dot_product | ✗ 3× 110tok | ✓ 1× 74tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
