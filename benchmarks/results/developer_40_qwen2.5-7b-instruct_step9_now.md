# Benchmark C — LLM writes AIX vs Python vs Rust (qwen2.5-7b-instruct)

Endpoint `http://localhost:1234/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | aix |
|---|---|
| success_rate | 0.15 |
| solved_dev | 4/20 |
| solved_test | 2/20 |
| first_try_success | 0.125 |
| mean_attempts | 2.75 |
| completion_tokens | 3699 |
| prompt_tokens | 181823 |
| total_tokens | 185522 |
| gen_seconds | 315.5 |

| task | aix |
|---|---|
| reverse_words | ✗ 3× 28tok |
| vowel_count | ✗ 3× 95tok |
| palindrome | ✗ 3× 75tok |
| caesar | ✗ 3× 122tok |
| most_common_letter | ✗ 3× 136tok |
| capitalize | ✗ 3× 62tok |
| rle | ✗ 3× 133tok |
| longest_word | ✗ 3× 115tok |
| anagram | ✗ 3× 195tok |
| unique_chars | ✗ 3× 63tok |
| fizzbuzz | ✗ 3× 147tok |
| gcd_lcm | ✗ 3× 159tok |
| digit_sum | ✓ 1× 31tok |
| fib_n | ✗ 3× 85tok |
| binary | ✗ 3× 51tok |
| perfect_numbers | ✗ 3× 109tok |
| collatz_steps | ✗ 3× 117tok |
| is_prime | ✗ 3× 117tok |
| count_primes | ✗ 3× 95tok |
| collatz_longest | ✗ 3× 148tok |
| sum_sq_mod | ✓ 1× 27tok run 0.0422s |
| two_sum | ✓ 1× 52tok |
| dedupe | ✗ 3× 73tok |
| second_largest | ✗ 3× 87tok |
| rotate | ✓ 1× 23tok |
| max_subarray | ✓ 1× 4tok |
| prefix_sums | ✗ 3× 55tok |
| merge_sorted | ✗ 3× 76tok |
| moving_avg | ✗ 3× 94tok |
| binary_search | ✗ 3× 44tok |
| transpose | ✗ 3× 136tok |
| row_sums | ✗ 3× 72tok |
| word_freq | ✗ 3× 104tok |
| group_first_letter | ✗ 3× 114tok |
| median | ✗ 3× 106tok |
| mode | ✗ 3× 70tok |
| sort_by_len | ✗ 3× 177tok |
| histogram | ✗ 3× 181tok |
| range_stats | ✓ 3× 35tok |
| dot_product | ✗ 3× 86tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
