# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | python | rust | aix |
|---|---|---|---|
| success_rate | 0.95 | 0.825 | 0.3 |
| first_try_success | 0.875 | 0.225 | 0.175 |
| mean_attempts | 1.2 | 2.05 | 2.52 |
| completion_tokens | 3050 | 10616 | 5125 |
| prompt_tokens | 7565 | 33148 | 182531 |
| total_tokens | 10615 | 43764 | 187656 |
| gen_seconds | 343.2 | 1051.2 | 637.8 |

| task | python | rust | aix |
|---|---|---|---|
| reverse_words | ✓ 1× 39tok | ✓ 2× 151tok | ✓ 1× 17tok |
| vowel_count | ✓ 1× 47tok | ✓ 1× 106tok | ✗ 3× 183tok |
| palindrome | ✓ 1× 30tok | ✓ 1× 79tok | ✓ 2× 55tok |
| caesar | ✗ 3× 240tok | ✗ 3× 435tok | ✗ 3× 168tok |
| most_common_letter | ✓ 1× 66tok | ✓ 1× 173tok | ✗ 3× 207tok |
| capitalize | ✓ 1× 51tok | ✓ 1× 113tok | ✗ 3× 104tok |
| rle | ✓ 1× 97tok | ✓ 1× 133tok | ✗ 3× 166tok |
| longest_word | ✓ 1× 33tok | ✓ 2× 173tok | ✓ 2× 74tok |
| anagram | ✓ 1× 51tok | ✓ 1× 131tok | ✗ 3× 155tok |
| unique_chars | ✓ 1× 44tok | ✓ 1× 95tok | ✗ 3× 88tok |
| fizzbuzz | ✓ 1× 83tok | ✓ 2× 232tok | ✗ 3× 138tok |
| gcd_lcm | ✓ 1× 44tok | ✓ 2× 307tok | ✗ 3× 179tok |
| digit_sum | ✓ 1× 16tok | ✓ 2× 125tok | ✗ 3× 48tok |
| fib_n | ✓ 1× 40tok | ✓ 2× 195tok | ✓ 1× 26tok |
| binary | ✓ 1× 13tok | ✓ 2× 100tok | ✗ 3× 48tok |
| perfect_numbers | ✓ 2× 130tok | ✓ 3× 412tok | ✓ 2× 137tok |
| collatz_steps | ✓ 1× 62tok | ✓ 2× 214tok | ✓ 1× 39tok |
| is_prime | ✓ 1× 74tok | ✓ 2× 318tok | ✗ 3× 87tok |
| count_primes | ✓ 1× 113tok run 13.2566s | ✓ 2× 342tok run 0.5292s | ✓ 2× 123tok run 36.0362s |
| collatz_longest | ✗ 3× 348tok | ✗ 3× 499tok | ✗ 3× 217tok |
| sum_sq_mod | ✓ 1× 29tok run 3.5937s | ✓ 2× 142tok run 0.0503s | ✗ 3× 85tok |
| two_sum | ✓ 2× 139tok | ✓ 3× 468tok | ✗ 3× 180tok |
| dedupe | ✓ 1× 43tok | ✓ 3× 389tok | ✓ 1× 34tok |
| second_largest | ✓ 1× 62tok | ✓ 2× 278tok | ✗ 3× 192tok |
| rotate | ✓ 1× 45tok | ✗ 3× 372tok | ✗ 3× 118tok |
| max_subarray | ✓ 1× 92tok | ✓ 2× 257tok | ✗ 3× 169tok |
| prefix_sums | ✓ 1× 53tok | ✓ 2× 173tok | ✗ 3× 64tok |
| merge_sorted | ✓ 3× 176tok | ✓ 2× 520tok | ✗ 3× 480tok |
| moving_avg | ✓ 1× 113tok | ✓ 2× 287tok | ✗ 3× 246tok |
| binary_search | ✓ 1× 34tok | ✗ 3× 353tok | ✓ 1× 80tok |
| transpose | ✓ 1× 116tok | ✗ 3× 447tok | ✗ 3× 204tok |
| row_sums | ✓ 1× 52tok | ✓ 2× 199tok | ✗ 3× 75tok |
| word_freq | ✓ 1× 64tok | ✗ 3× 579tok | ✗ 3× 153tok |
| group_first_letter | ✓ 1× 54tok | ✓ 3× 360tok | ✓ 2× 96tok |
| median | ✓ 1× 31tok | ✓ 2× 271tok | ✓ 1× 50tok |
| mode | ✓ 1× 68tok | ✓ 1× 191tok | ✗ 3× 138tok |
| sort_by_len | ✓ 1× 37tok | ✓ 1× 80tok | ✗ 3× 111tok |
| histogram | ✓ 1× 92tok | ✗ 3× 429tok | ✗ 3× 200tok |
| range_stats | ✓ 1× 55tok | ✓ 2× 207tok | ✓ 1× 52tok |
| dot_product | ✓ 1× 74tok | ✓ 2× 281tok | ✗ 3× 139tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
