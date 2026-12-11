# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-coder-7b-instruct)

Endpoint `http://127.0.0.1:1243/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.275 |
| solved_dev | 8/20 |
| solved_test | 3/20 |
| first_try_success | 0.15 |
| mean_attempts | 2.6 |
| completion_tokens | 2859 |
| prompt_tokens | 70807 |
| total_tokens | 73666 |
| gen_seconds | 69.7 |

| task | aix |
|---|---|
| reverse_words | ✗ 3× 10tok |
| vowel_count | ✗ 3× 123tok |
| palindrome | ✓ 2× 30tok |
| caesar | ✗ 3× 52tok |
| most_common_letter | ✗ 3× 51tok |
| capitalize | ✗ 3× 27tok |
| rle | ✗ 3× 72tok |
| longest_word | ✗ 3× 42tok |
| anagram | ✓ 2× 80tok |
| unique_chars | ✗ 3× 52tok |
| fizzbuzz | ✓ 1× 59tok |
| gcd_lcm | ✗ 3× 39tok |
| digit_sum | ✓ 1× 11tok |
| fib_n | ✓ 3× 106tok |
| binary | ✓ 2× 14tok |
| perfect_numbers | ✗ 3× 166tok |
| collatz_steps | ✗ 3× 116tok |
| is_prime | ✓ 1× 12tok |
| count_primes | ✓ 1× 38tok run 0.4315s |
| collatz_longest | ✗ 3× 138tok |
| sum_sq_mod | ✗ 3× 81tok |
| two_sum | ✗ 3× 133tok |
| dedupe | ✗ 3× 60tok |
| second_largest | ✗ 3× 87tok |
| rotate | ✗ 3× 79tok |
| max_subarray | ✗ 3× 68tok |
| prefix_sums | ✗ 3× 28tok |
| merge_sorted | ✗ 3× 47tok |
| moving_avg | ✗ 3× 97tok |
| binary_search | ✗ 3× 101tok |
| transpose | ✗ 3× 96tok |
| row_sums | ✓ 1× 22tok |
| word_freq | ✓ 1× 36tok |
| group_first_letter | ✗ 3× 108tok |
| median | ✓ 2× 105tok |
| mode | ✗ 3× 67tok |
| sort_by_len | ✗ 3× 39tok |
| histogram | ✗ 3× 192tok |
| range_stats | ✗ 3× 34tok |
| dot_product | ✗ 3× 141tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
