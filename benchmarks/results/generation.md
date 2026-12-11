# Benchmark A — Generation efficiency (tokens)

Same programs written in Python, Rust and AIX; each AIX/Rust version is verified to print exactly what the Python version prints (column *eq*). Token counts are the mean over tokenizers: GPT-4 (cl100k), GPT-4o (o200k), Qwen2.5-Coder, DeepSeek-V3, Phi-3.5 (Llama-2 SP).

| task | eq (aix/rs) | Python | Rust | AIX compact | AIX pretty | AIX vs Python |
|---|---|---|---|---|---|---|
| fizzbuzz | ✓/✓ | 67 | 82 | 40 | 42 | -40% |
| reverse_words | ✓/✓ | 28 | 50 | 24 | 24 | -14% |
| palindromes | ✓/✓ | 74 | 128 | 44 | 48 | -40% |
| word_freq | ✓/✓ | 76 | 149 | 61 | 66 | -20% |
| two_sum | ✓/✓ | 87 | 149 | 62 | 70 | -29% |
| binary_search | ✓/✓ | 127 | 177 | 82 | 105 | -35% |
| gcd_lcm | ✓/✓ | 71 | 119 | 52 | 54 | -27% |
| transpose | ✓/✓ | 50 | 83 | 41 | 44 | -19% |
| temperature_table | ✓/✓ | 42 | 65 | 37 | 42 | -11% |
| count_vowels | ✓/✓ | 53 | 77 | 40 | 41 | -25% |
| moving_average | ✓/✓ | 73 | 110 | 57 | 57 | -22% |
| points_struct | ✓/✓ | 109 | 169 | 59 | 61 | -46% |
| json_users | ✓/— | 88 | nan | 81 | 82 | -8% |
| merge_sorted | ✓/✓ | 108 | 170 | 89 | 109 | -17% |
| dedupe | ✓/✓ | 69 | 91 | 51 | 65 | -26% |
| caesar | ✓/✓ | 90 | 111 | 53 | 54 | -41% |
| exec_array | ✓/✓ | 61 | 101 | 47 | 50 | -24% |
| exec_fib | ✓/✓ | 34 | 53 | 27 | 27 | -22% |
| exec_file | ✓/✓ | 133 | 217 | 89 | 102 | -33% |
| exec_json | ✓/— | 123 | nan | 101 | 103 | -18% |
| exec_matmul | ✓/✓ | 181 | 306 | 155 | 182 | -14% |
| exec_montecarlo | ✓/✓ | 150 | 200 | 120 | 138 | -20% |
| exec_parallel | ✓/✓ | 67 | 254 | 51 | 62 | -23% |
| exec_primes | ✓/✓ | 123 | 170 | 90 | 118 | -27% |
| exec_sort | ✓/✓ | 90 | 127 | 75 | 82 | -17% |
| exec_strings | ✓/✓ | 142 | 281 | 118 | 123 | -17% |

**Totals** (all 26 tasks): Python 2317, AIX compact 1746 tokens → AIX needs **-24.6%** tokens vs Python.
Median per-task ratio AIX/Python = 0.77; AIX/Rust (tasks with a Rust version, 24) = 0.48.

Per tokenizer (sum over tasks, AIX compact ÷ Python):

| tokenizer | Python | Rust (subset) | AIX compact | AIX pretty | AIX/Python |
|---|---|---|---|---|---|
| GPT-4 (cl100k) | 2172 | 3201 | 1609 | 1795 | 0.74 |
| GPT-4o (o200k) | 2173 | 3221 | 1616 | 1803 | 0.74 |
| Qwen2.5-Coder | 2309 | 3388 | 1744 | 1930 | 0.76 |
| DeepSeek-V3 | 2214 | 3313 | 1688 | 1864 | 0.76 |
| Phi-3.5 (Llama-2 SP) | 2719 | 4060 | 2074 | 2371 | 0.76 |

Characters: Python 5749, AIX compact 3316 (-42%). Note that the character saving is larger than the token saving — tokens, not characters, are what a model pays for.

## Break-even with the AIX prompt pack

A model that has never seen AIX needs the language description in its context: the prompt pack costs **1179 tokens** (mean). Here a program saves on average **22.0 output tokens** vs Python (25%).
* Without prompt caching the pack is paid in full on every request and pays for itself only after ≈ **54 programs generated per request** (input and output priced equally) — for one-off small snippets AIX is *more* expensive.
* With provider-side prompt caching (cached input ≈ 0.1× and output ≈ 4× the price of fresh input) the pack costs ≈ 118 input-token-equivalents per request and an output token saved is worth 4. Break-even is at ≈ 29 saved output tokens, i.e. a program of ≈ **120 Python tokens**. Small snippets (median here 82 tokens) do not pay off; programs of a few hundred tokens and more do.
* For a model fine-tuned on AIX (no pack in context) the saving is pure gain. Fewer output tokens also mean proportionally lower generation latency.
