# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.275 |
| first_try_success | 0.2 |
| mean_attempts | 2.55 |
| completion_tokens | 7667 |
| prompt_tokens | 92022 |
| total_tokens | 99689 |
| gen_seconds | 39716.4 |

| task | aix |
|---|---|
| reverse_words | ✓ 1× 16tok |
| vowel_count | ✗ 3× 128tok |
| palindrome | ✓ 3× 86tok |
| caesar | ✗ 3× 141tok |
| most_common_letter | ✗ 3× 186tok |
| capitalize | ✗ 3× 61tok |
| rle | ✗ 3× 84tok |
| longest_word | ✓ 2× 68tok |
| anagram | ✗ 3× 108tok |
| unique_chars | ✓ 1× 24tok |
| fizzbuzz | ✓ 2× 78tok |
| gcd_lcm | ✗ 3× 162tok |
| digit_sum | ✗ 3× 48tok |
| fib_n | ✓ 1× 34tok |
| binary | ✗ 3× 66tok |
| perfect_numbers | ✗ 3× 127tok |
| collatz_steps | ✓ 1× 40tok |
| is_prime | ✗ 3× 96tok |
| count_primes | ✗ 3× 176tok |
| collatz_longest | ✗ 3× 219tok |
| sum_sq_mod | ✗ 3× 78tok |
| two_sum | ✗ 3× 151tok |
| dedupe | ✓ 1× 34tok |
| second_largest | ✗ 3× 141tok |
| rotate | ✗ 3× 93tok |
| max_subarray | ✓ 1× 57tok |
| prefix_sums | ✗ 3× 59tok |
| merge_sorted | ✗ 3× 3600tok |
| moving_avg | ✗ 3× 150tok |
| binary_search | ✗ 3× 249tok |
| transpose | ✗ 3× 168tok |
| row_sums | ✗ 3× 81tok |
| word_freq | ✗ 3× 126tok |
| group_first_letter | ✗ 3× 132tok |
| median | ✓ 1× 50tok |
| mode | ✗ 3× 152tok |
| sort_by_len | ✗ 3× 66tok |
| histogram | ✗ 3× 179tok |
| range_stats | ✓ 1× 21tok |
| dot_product | ✗ 3× 132tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
