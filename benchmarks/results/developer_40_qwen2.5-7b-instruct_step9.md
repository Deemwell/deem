# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix | python | rust |
|---|---|---|---|
| success_rate | 0.15 | 0.875 | 0.6 |
| solved_dev | 4/20 | 19/20 | 14/20 |
| solved_test | 2/20 | 16/20 | 10/20 |
| first_try_success | 0.125 | 0.8 | 0.4 |
| mean_attempts | 2.75 | 1.35 | 2.08 |
| completion_tokens | 3760 | 3655 | 11451 |
| prompt_tokens | 181729 | 9753 | 32350 |
| total_tokens | 185489 | 13408 | 43801 |
| gen_seconds | 312.4 | 183.9 | 372.6 |

| task | aix | python | rust |
|---|---|---|---|
| reverse_words | ✗ 3× 27tok | ✓ 1× 21tok | ✓ 1× 80tok |
| vowel_count | ✗ 3× 113tok | ✓ 1× 73tok | ✗ 3× 279tok |
| palindrome | ✗ 3× 72tok | ✓ 1× 26tok | ✓ 3× 232tok |
| caesar | ✗ 3× 164tok | ✗ 3× 168tok | ✗ 3× 560tok |
| most_common_letter | ✗ 3× 140tok | ✓ 2× 149tok | ✓ 2× 355tok |
| capitalize | ✗ 3× 68tok | ✓ 1× 16tok | ✓ 1× 123tok |
| rle | ✗ 3× 161tok | ✓ 1× 117tok | ✗ 3× 484tok |
| longest_word | ✗ 3× 90tok | ✓ 1× 31tok | ✗ 3× 243tok |
| anagram | ✗ 3× 195tok | ✓ 1× 43tok | ✓ 1× 123tok |
| unique_chars | ✗ 3× 63tok | ✓ 1× 44tok | ✗ 3× 285tok |
| fizzbuzz | ✗ 3× 147tok | ✓ 1× 82tok | ✓ 1× 141tok |
| gcd_lcm | ✗ 3× 159tok | ✓ 1× 43tok | ✓ 1× 155tok |
| digit_sum | ✓ 1× 31tok | ✓ 1× 20tok | ✗ 3× 204tok |
| fib_n | ✗ 3× 85tok | ✓ 1× 86tok | ✗ 3× 274tok |
| binary | ✗ 3× 51tok | ✓ 1× 25tok | ✓ 1× 70tok |
| perfect_numbers | ✗ 3× 109tok | ✓ 3× 358tok | ✓ 3× 712tok |
| collatz_steps | ✗ 3× 117tok | ✓ 1× 77tok | ✓ 2× 303tok |
| is_prime | ✗ 3× 117tok | ✓ 1× 78tok | ✓ 2× 220tok |
| count_primes | ✗ 3× 95tok | ✓ 1× 132tok run 12.9638s | ✓ 2× 337tok run 0.7063s |
| collatz_longest | ✗ 3× 145tok | ✓ 1× 139tok run 4.3396s | ✗ 3× 588tok |
| sum_sq_mod | ✓ 1× 27tok run 0.0376s | ✓ 1× 32tok run 1.4927s | ✓ 1× 91tok run 0.0238s |
| two_sum | ✓ 1× 52tok | ✓ 1× 62tok | ✓ 1× 156tok |
| dedupe | ✗ 3× 73tok | ✓ 1× 47tok | ✓ 1× 124tok |
| second_largest | ✗ 3× 87tok | ✗ 3× 284tok | ✓ 1× 150tok |
| rotate | ✓ 1× 23tok | ✓ 1× 37tok | ✗ 3× 368tok |
| max_subarray | ✓ 1× 4tok | ✓ 1× 87tok | ✓ 1× 147tok |
| prefix_sums | ✗ 3× 55tok | ✓ 1× 27tok | ✓ 1× 108tok |
| merge_sorted | ✗ 3× 76tok | ✓ 1× 66tok | ✗ 3× 487tok |
| moving_avg | ✗ 3× 94tok | ✗ 3× 321tok | ✗ 3× 485tok |
| binary_search | ✗ 3× 44tok | ✗ 3× 164tok | ✓ 3× 443tok |
| transpose | ✗ 3× 136tok | ✓ 1× 72tok | ✗ 3× 460tok |
| row_sums | ✗ 3× 72tok | ✓ 1× 49tok | ✓ 1× 113tok |
| word_freq | ✗ 3× 104tok | ✓ 1× 46tok | ✗ 3× 530tok |
| group_first_letter | ✗ 3× 114tok | ✓ 1× 63tok | ✗ 3× 477tok |
| median | ✗ 3× 101tok | ✓ 1× 31tok | ✓ 1× 167tok |
| mode | ✗ 3× 70tok | ✓ 1× 92tok | ✓ 1× 204tok |
| sort_by_len | ✗ 3× 177tok | ✓ 1× 42tok | ✓ 2× 219tok |
| histogram | ✗ 3× 181tok | ✗ 3× 234tok | ✗ 3× 395tok |
| range_stats | ✓ 3× 35tok | ✓ 1× 59tok | ✓ 1× 127tok |
| dot_product | ✗ 3× 86tok | ✓ 2× 112tok | ✗ 3× 432tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
