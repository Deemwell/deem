# Benchmark C — LLM writes AIX vs Python vs Rust (gpt-4o)

Endpoint `https://api.openai.com/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.65 |
| solved_dev | 14/20 |
| solved_test | 12/20 |
| first_try_success | 0.425 |
| mean_attempts | 2.0 |
| completion_tokens | 2587 |
| prompt_tokens | 78064 |
| total_tokens | 80651 |
| gen_seconds | 85.2 |

| task | aix |
|---|---|
| reverse_words | ✓ 1× 11tok |
| vowel_count | ✓ 1× 30tok |
| palindrome | ✓ 2× 35tok |
| caesar | ✗ 3× 160tok |
| most_common_letter | ✗ 3× 79tok |
| capitalize | ✓ 1× 4tok |
| rle | ✗ 3× 168tok |
| longest_word | ✗ 3× 39tok |
| anagram | ✗ 3× 94tok |
| unique_chars | ✓ 1× 23tok |
| fizzbuzz | ✓ 1× 39tok |
| gcd_lcm | ✓ 1× 17tok |
| digit_sum | ✓ 1× 9tok |
| fib_n | ✗ 3× 75tok |
| binary | ✓ 3× 35tok |
| perfect_numbers | ✗ 3× 155tok |
| collatz_steps | ✓ 1× 33tok |
| is_prime | ✓ 2× 31tok |
| count_primes | ✓ 1× 18tok run 0.0487s |
| collatz_longest | ✓ 2× 186tok run 0.1837s |
| sum_sq_mod | ✓ 1× 20tok run 0.0415s |
| two_sum | ✗ 3× 138tok |
| dedupe | ✓ 1× 28tok |
| second_largest | ✓ 1× 23tok |
| rotate | ✗ 3× 132tok |
| max_subarray | ✓ 1× 9tok |
| prefix_sums | ✓ 3× 76tok |
| merge_sorted | ✗ 3× 84tok |
| moving_avg | ✗ 3× 75tok |
| binary_search | ✓ 2× 134tok |
| transpose | ✓ 3× 117tok |
| row_sums | ✓ 2× 40tok |
| word_freq | ✓ 2× 121tok |
| group_first_letter | ✓ 1× 30tok |
| median | ✓ 1× 8tok |
| mode | ✗ 3× 83tok |
| sort_by_len | ✗ 3× 57tok |
| histogram | ✓ 1× 46tok |
| range_stats | ✓ 1× 16tok |
| dot_product | ✗ 3× 109tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
