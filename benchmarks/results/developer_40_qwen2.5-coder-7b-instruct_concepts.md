# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.225 |
| first_try_success | 0.175 |
| mean_attempts | 2.6 |
| completion_tokens | 4211 |
| prompt_tokens | 105074 |
| total_tokens | 109285 |
| gen_seconds | 717.3 |

| task | aix |
|---|---|
| reverse_words | ✓ 1× 24tok |
| vowel_count | ✗ 3× 153tok |
| palindrome | ✗ 3× 69tok |
| caesar | ✗ 3× 195tok |
| most_common_letter | ✗ 3× 166tok |
| capitalize | ✓ 1× 8tok |
| rle | ✗ 3× 170tok |
| longest_word | ✗ 3× 42tok |
| anagram | ✗ 3× 117tok |
| unique_chars | ✓ 1× 24tok |
| fizzbuzz | ✓ 2× 78tok |
| gcd_lcm | ✗ 3× 75tok |
| digit_sum | ✗ 3× 48tok |
| fib_n | ✓ 1× 31tok |
| binary | ✗ 3× 95tok |
| perfect_numbers | ✗ 3× 143tok |
| collatz_steps | ✓ 1× 40tok |
| is_prime | ✗ 3× 114tok |
| count_primes | ✗ 3× 78tok |
| collatz_longest | ✗ 3× 219tok |
| sum_sq_mod | ✗ 3× 76tok |
| two_sum | ✗ 3× 159tok |
| dedupe | ✓ 1× 30tok |
| second_largest | ✗ 3× 132tok |
| rotate | ✗ 3× 159tok |
| max_subarray | ✓ 2× 32tok |
| prefix_sums | ✗ 3× 73tok |
| merge_sorted | ✗ 3× 123tok |
| moving_avg | ✗ 3× 144tok |
| binary_search | ✗ 3× 222tok |
| transpose | ✗ 3× 189tok |
| row_sums | ✗ 3× 108tok |
| word_freq | ✗ 3× 126tok |
| group_first_letter | ✗ 3× 132tok |
| median | ✗ 3× 147tok |
| mode | ✗ 3× 149tok |
| sort_by_len | ✗ 3× 54tok |
| histogram | ✗ 3× 189tok |
| range_stats | ✓ 1× 21tok |
| dot_product | ✗ 3× 57tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
