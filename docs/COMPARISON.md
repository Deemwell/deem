# Deem, Python and Rust: what the measurements show

One page, numbers only from files in this repository (named after each claim). Setup: console programs, models Haiku, Sonnet and Opus, 80 tasks per model (suite of 40, a held-out suite of 20, an independent suite of 20 Rosetta Code tasks), hidden tests, up to 3 attempts ([`benchmarks/results/final_run.md`](../benchmarks/results/final_run.md)). One Windows laptop, one run per cell. Only Anthropic models were run.

## Summary

| | Deem | Python | Rust |
|---|---|---|---|
| Code tokens written by a model | shortest or near-shortest | 1.9x to 2.4x of Deem when plain; 0.9x to 1.1x with the same brevity rules and library | about 2.1x to 2.5x of plain Python |
| Prompt the model needs | 1692 tokens (full pack, current) | about 816 with the same brevity rules and library, none for plain Python | none |
| Cost per request, cached | -7% to -18% against best Python | baseline | not priced |
| First-try correct (80 tasks) | 77-79 | 79-80 | 78-80 |
| Typical injected bug caught before run | 95.9% | 0.0% | 96.1% |
| Run speed | 0.4x to 1.35x of Rust, 1.5x to 200x faster than CPython | CPython 3.12 | reference (`rustc -O`) |

Details and caveats follow; read them before quoting a cell.

## 1. Tokens written by the model

Code tokens of the first attempt, all 80 tasks per model, o200k tokenizer ([`final_run.md`](../benchmarks/results/final_run.md), table "All three suites together"; same table in [`HYPOTHESES.md`](HYPOTHESES.md), final-run section):

| model | Deem | plain Python | Python, same brevity rules and library | Rust |
|---|---|---|---|---|
| Haiku | 4180 | 7836 | 3816 | 18047 |
| Sonnet | 3390 | 7315 | 3550 | 15552 |
| Opus | 3476 | 8221 | 3783 | 20206 |

* Against plain Python Deem is 47-58% shorter, Rust is 113-146% longer than plain Python.
* Most of that gap comes from the prompt, not the syntax. Python given the same brevity rules and library is within +10% (Haiku: Deem 10% longer) to -8% (Opus: Deem 8% shorter) of Deem. The language's own contribution is about 0-10% of tokens, visible on short tasks and absent on the independent suite ([`HYPOTHESES.md`](HYPOTHESES.md)).
* By suite, Sonnet, best arm per task: independent suite Deem 1628 tokens against 1339 for Python; Opus 1747 against 1413 ([`GAP_SEARCH.md`](GAP_SEARCH.md), [`R2_INDEP.md`](R2_INDEP.md)).
* Hand-written programs, no model involved: eight small programs total 442 Deem tokens against 574 Python (-23%), but two of the eight are longer in Deem (+15%, +50%) ([`examples/showcase/`](../examples/showcase/README.md), `verify.py`).

## 2. Cost per request, with the prompt cache

Token counts are not price. Cached input at 0.1x, output at 5x, all tasks of a suite in one request, units are input-token equivalents ([`COST.md`](COST.md), section "Добавлено: цена одного запроса с пакетом задач"):

| suite, model | Deem full pack, cached | best Python, cached | difference |
|---|---|---|---|
| 40, Sonnet | 6788 | 8292 | -18% |
| 40, Opus | 7287 | 8832 | -17.5% |
| fresh, Sonnet | 6377 | 6882 | -7% |
| fresh, Opus | 6697 | 7212 | -7% |

* Break-even: Deem is cheaper when one request produces more than about 100 tokens of Python code (5-8 lines) (`COST.md`).
* Without the cache Deem is not cheaper: per-task requests cost 1.7-5.2x (`COST.md`, cited in [`USING_WITH_AI.md`](USING_WITH_AI.md), section 4). The cost claim depends on caching.
* No price comparison against Rust was made; Rust is 2.1-2.5x longer than plain Python in output tokens, which are priced at 5x, so it would be the most expensive arm on output, but that is arithmetic on token counts and not a measured price.

## 3. First-try correctness

All arms solve 80/80 within three attempts. On the first try: Deem 77-79 of 80, Python 79-80, Rust 78-80 ([`final_run.md`](../benchmarks/results/final_run.md)). Deem needs slightly more retries, and the prompt is the main reason: the model has not seen the language in training.

Before the program runs ([`benchmarks/results/errors_before_run.json`](../benchmarks/results/errors_before_run.json), [`SILENT_WRONG.md`](SILENT_WRONG.md); injected typical bugs in programs Sonnet solved on suite 40):

| | rejected before run | silently wrong answer |
|---|---|---|
| Deem | 95.9% | 2.5% |
| Rust | 96.1% | 3.6% |
| Python | 0.0% | 17.6% |

## 4. Run speed

Median of 11 warm runs, best Deem variant (interpreter, JIT, AOT or LLVM) divided by Rust `-O`; below 1 means Deem is faster ([`README.md`](../README.md) speed table; [`benchmarks/results/execution.md`](../benchmarks/results/execution.md), [`SPEED_D10.md`](SPEED_D10.md), [`SPEED_D11.md`](SPEED_D11.md)):

| fib | Monte Carlo | array 2M | sort 300k | parallel | file 200k lines | strings | sieve 3M | matmul 120x120 |
|---|---|---|---|---|---|---|---|---|
| 0.56 | 1.04 | 1.00 | 1.35 | 1.16 | 0.64 | 0.55 | 1.04 | 1.10 |

* Against CPython 3.12 the best Deem variant is faster on all 10 tasks (1.5x on string processing up to 200x on Monte Carlo); on the programs the models wrote in the final run Deem ran 4.4x faster than CPython ([`HYPOTHESES.md`](HYPOTHESES.md), [`README.md`](../README.md)).
* With large inputs the LLVM build is at 0.39x Rust on matmul, 0.97x on the sieve and 0.62x on file processing ([`SPEED_D10.md`](SPEED_D10.md), [`SPEED_D11.md`](SPEED_D11.md)).
* **Caveat on the Rust references.** They are idiomatic `rustc -O` programs with bounds checks and the default Windows allocator. The Deem runtime proves bounds away in hot loops and ships its own size-class allocator ([`SPEED_D11.md`](SPEED_D11.md)). A hand-tuned Rust program (unchecked indexing, a custom allocator, SIMD) would close or reverse these gaps, so "faster than Rust" cells say little about the language.
* `fib` is not comparable: Deem memoises pure recursive functions automatically, so it computes a different algorithm than the Rust reference ([`SPEED_FAIR.md`](SPEED_FAIR.md)).
* `deem build --llvm` compiles 9 of the 10 tasks; `json` does not build on the LLVM path. The AOT (Cranelift) build covers only the numeric subset ([`SPEED_FAIR.md`](SPEED_FAIR.md)).
* Measured with a second build running; expect +-10-20% (README, D9-D11 notes). Rust compile times are 0.3-1.3 s against 1.3-2.8 s for the Deem AOT path ([`SPEED_FAIR.md`](SPEED_FAIR.md), under load).

## 5. Generation time

With hosted models Deem generation took longer than Python in the final run (Sonnet, 80 tasks: 181.5 s against 79.0 s for plain Python, [`final_run.md`](../benchmarks/results/final_run.md)); the agents ran concurrently, so only the direction is meaningful ([`HYPOTHESES.md`](HYPOTHESES.md)). On a local Qwen2.5-Coder-7B (a timing measurement only) the cache cuts the cost of the Deem pack from 1.261 s to 0.56 s per program ([`cache_local.json`](../benchmarks/results/cache_local.json)).

## Where Deem loses

* **Tiny tasks without the cache.** The description is 1692 tokens now (1466 for the pack measured in the final run, against 816 for Python with the same rules, [`HYPOTHESES.md`](HYPOTHESES.md)); a few lines of saved code do not pay for it. One-line tasks, one request each, are cheaper in Python even with the cache ([`COST.md`](COST.md)).
* **Unfamiliar tasks.** On the independent suite Python code is 10-16% shorter and Deem is not cheaper per request ([`COST.md`](COST.md), [`GAP_SEARCH.md`](GAP_SEARCH.md)). The gap is in regular expressions, calendars, fractions and formatted numbers; library functions for these were added afterwards (`refind`, `fmtf`, dates, `frac`) and the gain is only partly re-measured. In the showcase, the exact-fractions program is 50% longer in Deem because Python overloads operators on `Fraction`.
* **The language is new.** Models have not seen it in training, so every request carries the pack, and first-try success is 77-79 of 80 against 79-80 for Python. Small local models write it poorly: Qwen2.5-7B solved 6-13 of 40 tasks against 35-38 for Python ([`HYPOTHESES.md`](HYPOTHESES.md)). GPT and Gemini were not run ([`RUN_OTHER_MODELS.md`](RUN_OTHER_MODELS.md)).
* **Slower generation** on hosted models (section 5).
* **`json` does not compile on the LLVM path**; AOT and LLVM builds cover a subset of the language (section 4).
* **Ecosystem and scope.** No servers, sockets, web, GUI or foreign-library calls in v1 ([`README.md`](../README.md), Limitations). Python and Rust have decades of libraries; Deem has its own small library.
* **Measurement scope.** One machine, one run per cell, console programs only; the retrieval-pack results come from this repository's own benchmark tasks and may not transfer.

## When each one makes sense, from these numbers

* Deem: many programs per request or session, prompt caching available, tasks that look like text/number/sequence processing, and you want errors before the run and a fast native or JIT run without writing Rust.
* Python: one-off tiny tasks, no caching, unfamiliar tasks that need regular expressions, calendars or other mature libraries, or any task where an existing Python ecosystem decides.
* Rust: when you need the last bit of control over performance and memory, or the code is long-lived and you want its mature tooling; models write about 2.1-2.5x more tokens for it ([`final_run.md`](../benchmarks/results/final_run.md)).
