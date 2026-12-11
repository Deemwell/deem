# Benchmark C — LLM writes AIX vs Python vs Rust (gpt-4o)

Endpoint `https://api.openai.com/v1`, temperature 0.0, up to 3 attempts with error feedback (human format).

| metric | python | rust | aix |
|---|---|---|---|
| success_rate | 1.0 | 1.0 | 0.675 |
| solved_dev | 20/20 | 20/20 | 15/20 |
| solved_test | 20/20 | 20/20 | 12/20 |
| first_try_success | 0.975 | 0.825 | 0.45 |
| mean_attempts | 1.02 | 1.2 | 1.95 |
| completion_tokens | 3390 | 6786 | 3357 |
| prompt_tokens | 4856 | 8007 | 138043 |
| total_tokens | 8246 | 14793 | 141400 |
| gen_seconds | 52.7 | 69.0 | 79.4 |

| task | python | rust | aix |
|---|---|---|---|
| reverse_words | ✓ 1× 33tok | ✓ 1× 83tok | ✓ 1× 15tok |
| vowel_count | ✓ 1× 88tok | ✓ 1× 95tok | ✓ 3× 81tok |
| palindrome | ✓ 1× 33tok | ✓ 1× 88tok | ✓ 2× 35tok |
| caesar | ✓ 1× 124tok | ✓ 1× 157tok | ✗ 3× 174tok |
| most_common_letter | ✓ 1× 100tok | ✓ 1× 192tok | ✓ 3× 139tok |
| capitalize | ✓ 1× 31tok | ✓ 1× 129tok | ✓ 3× 78tok |
| rle | ✓ 1× 129tok | ✓ 1× 153tok | ✓ 2× 100tok |
| longest_word | ✓ 1× 37tok | ✓ 3× 223tok | ✗ 3× 50tok |
| anagram | ✓ 1× 71tok | ✓ 1× 160tok | ✓ 1× 27tok |
| unique_chars | ✓ 1× 52tok | ✓ 1× 92tok | ✓ 1× 33tok |
| fizzbuzz | ✓ 1× 84tok | ✓ 1× 131tok | ✓ 1× 39tok |
| gcd_lcm | ✓ 1× 58tok | ✓ 1× 201tok | ✓ 1× 49tok |
| digit_sum | ✓ 1× 17tok | ✓ 1× 72tok | ✓ 2× 29tok |
| fib_n | ✓ 1× 53tok | ✓ 1× 108tok | ✓ 1× 39tok |
| binary | ✓ 1× 17tok | ✓ 1× 64tok | ✗ 3× 59tok |
| perfect_numbers | ✓ 2× 313tok | ✓ 2× 340tok | ✓ 2× 115tok |
| collatz_steps | ✓ 1× 63tok | ✓ 1× 112tok | ✓ 1× 33tok |
| is_prime | ✓ 1× 130tok | ✓ 1× 195tok | ✗ 3× 129tok |
| count_primes | ✓ 1× 171tok run 0.3702s | ✓ 1× 228tok run 0.1924s | ✗ 3× 162tok |
| collatz_longest | ✓ 1× 157tok run 4.0336s | ✓ 2× 412tok run 0.0501s | ✗ 3× 271tok |
| sum_sq_mod | ✓ 1× 31tok run 1.3303s | ✓ 2× 202tok run 0.0209s | ✓ 1× 20tok run 0.0458s |
| two_sum | ✓ 1× 106tok | ✓ 1× 144tok | ✓ 1× 80tok |
| dedupe | ✓ 1× 57tok | ✓ 1× 103tok | ✓ 1× 35tok |
| second_largest | ✓ 1× 112tok | ✓ 1× 119tok | ✓ 1× 41tok |
| rotate | ✓ 1× 86tok | ✓ 1× 155tok | ✓ 2× 87tok |
| max_subarray | ✓ 1× 93tok | ✓ 2× 272tok | ✓ 1× 44tok |
| prefix_sums | ✓ 1× 77tok | ✓ 1× 126tok | ✓ 1× 31tok |
| merge_sorted | ✓ 1× 175tok | ✓ 1× 298tok | ✗ 3× 235tok |
| moving_avg | ✓ 1× 84tok | ✓ 1× 166tok | ✗ 3× 114tok |
| binary_search | ✓ 1× 76tok | ✓ 2× 219tok | ✗ 3× 232tok |
| transpose | ✓ 1× 93tok | ✓ 1× 206tok | ✗ 3× 162tok |
| row_sums | ✓ 1× 69tok | ✓ 1× 112tok | ✗ 3× 88tok |
| word_freq | ✓ 1× 79tok | ✓ 2× 438tok | ✓ 1× 58tok |
| group_first_letter | ✓ 1× 61tok | ✓ 1× 134tok | ✓ 1× 50tok |
| median | ✓ 1× 107tok | ✓ 1× 146tok | ✓ 1× 41tok |
| mode | ✓ 1× 57tok | ✓ 1× 190tok | ✓ 2× 89tok |
| sort_by_len | ✓ 1× 35tok | ✓ 1× 90tok | ✗ 3× 73tok |
| histogram | ✓ 1× 111tok | ✓ 1× 159tok | ✓ 1× 53tok |
| range_stats | ✓ 1× 24tok | ✓ 1× 116tok | ✓ 1× 20tok |
| dot_product | ✓ 1× 96tok | ✓ 1× 156tok | ✗ 3× 147tok |

Cells: ok / attempts / output tokens over all attempts / run time of the final program (performance tasks; AIX runs with --jit, Rust with rustc -O, median of 3).
