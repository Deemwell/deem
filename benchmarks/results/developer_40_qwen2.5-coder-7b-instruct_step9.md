# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix | python | rust |
|---|---|---|---|
| success_rate | 0.325 | 0.95 | 0.85 |
| solved_dev | 7/20 | 20/20 | 17/20 |
| solved_test | 6/20 | 18/20 | 17/20 |
| first_try_success | 0.225 | 0.875 | 0.3 |
| mean_attempts | 2.5 | 1.2 | 1.98 |
| completion_tokens | 3219 | 3100 | 9926 |
| prompt_tokens | 164312 | 7556 | 31650 |
| total_tokens | 167531 | 10656 | 41576 |
| gen_seconds | 282.5 | 158.7 | 340.8 |

| task | aix | python | rust |
|---|---|---|---|
| reverse_words | ✓ 1× 4tok | ✓ 1× 39tok | ✓ 2× 151tok |
| vowel_count | ✗ 3× 102tok | ✓ 1× 47tok | ✓ 1× 106tok |
| palindrome | ✗ 3× 36tok | ✓ 1× 30tok | ✓ 1× 79tok |
| caesar | ✗ 3× 78tok | ✗ 3× 240tok | ✗ 3× 435tok |
| most_common_letter | ✗ 3× 120tok | ✓ 1× 81tok | ✓ 1× 153tok |
| capitalize | ✓ 2× 55tok | ✓ 1× 51tok | ✓ 1× 113tok |
| rle | ✗ 3× 64tok | ✓ 1× 97tok | ✓ 1× 133tok |
| longest_word | ✗ 3× 71tok | ✓ 1× 33tok | ✓ 1× 83tok |
| anagram | ✗ 3× 134tok | ✓ 1× 82tok | ✓ 1× 131tok |
| unique_chars | ✗ 3× 58tok | ✓ 1× 44tok | ✓ 1× 95tok |
| fizzbuzz | ✗ 3× 96tok | ✓ 1× 83tok | ✓ 2× 232tok |
| gcd_lcm | ✗ 3× 102tok | ✓ 1× 44tok | ✓ 2× 307tok |
| digit_sum | ✓ 1× 25tok | ✓ 1× 16tok | ✓ 2× 125tok |
| fib_n | ✓ 3× 102tok | ✓ 1× 40tok | ✓ 2× 195tok |
| binary | ✓ 1× 18tok | ✓ 1× 13tok | ✓ 2× 100tok |
| perfect_numbers | ✗ 3× 166tok | ✓ 2× 130tok | ✓ 3× 412tok |
| collatz_steps | ✓ 1× 38tok | ✓ 1× 62tok | ✓ 2× 214tok |
| is_prime | ✓ 3× 135tok | ✓ 1× 74tok | ✓ 1× 114tok |
| count_primes | ✗ 3× 87tok | ✓ 1× 113tok run 12.9222s | ✓ 2× 342tok run 0.4974s |
| collatz_longest | ✗ 3× 222tok | ✗ 3× 348tok | ✗ 3× 499tok |
| sum_sq_mod | ✓ 1× 24tok run 0.0345s | ✓ 1× 29tok run 1.3865s | ✓ 2× 142tok run 0.0233s |
| two_sum | ✓ 1× 52tok | ✓ 2× 139tok | ✓ 3× 468tok |
| dedupe | ✗ 3× 85tok | ✓ 1× 43tok | ✓ 3× 379tok |
| second_largest | ✗ 3× 57tok | ✓ 1× 62tok | ✓ 2× 278tok |
| rotate | ✓ 1× 16tok | ✓ 1× 45tok | ✗ 3× 372tok |
| max_subarray | ✓ 1× 4tok | ✓ 1× 92tok | ✓ 2× 257tok |
| prefix_sums | ✗ 3× 41tok | ✓ 1× 53tok | ✓ 2× 173tok |
| merge_sorted | ✗ 3× 105tok | ✓ 3× 176tok | ✓ 3× 446tok |
| moving_avg | ✗ 3× 104tok | ✓ 1× 113tok | ✓ 2× 287tok |
| binary_search | ✓ 2× 44tok | ✓ 1× 34tok | ✗ 3× 353tok |
| transpose | ✗ 3× 168tok | ✓ 1× 116tok | ✗ 3× 443tok |
| row_sums | ✗ 3× 83tok | ✓ 1× 52tok | ✓ 2× 199tok |
| word_freq | ✓ 1× 36tok | ✓ 1× 64tok | ✗ 3× 579tok |
| group_first_letter | ✗ 3× 120tok | ✓ 1× 54tok | ✓ 3× 360tok |
| median | ✗ 3× 132tok | ✓ 1× 31tok | ✓ 2× 271tok |
| mode | ✗ 3× 94tok | ✓ 1× 72tok | ✓ 1× 191tok |
| sort_by_len | ✗ 3× 30tok | ✓ 1× 37tok | ✓ 1× 76tok |
| histogram | ✗ 3× 136tok | ✓ 1× 92tok | ✓ 1× 145tok |
| range_stats | ✗ 3× 63tok | ✓ 1× 55tok | ✓ 2× 207tok |
| dot_product | ✗ 3× 112tok | ✓ 1× 74tok | ✓ 2× 281tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
