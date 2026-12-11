# Deem

**A programming language designed for large language models to write.**

Deem is a small, statically typed language whose syntax and standard library were shaped by measurements of what real LLM tokenizers and real LLMs produce, not by what humans find pleasant to type. A model writes a short Deem program, the compiler checks it before it runs, and an optimizing SSA backend (interpreter, Cranelift JIT/AOT, optional LLVM path) executes it at native-like speed.

```
sq(x)=x*x
print(1..<11|:sq(_)|sum)          // 385

c=freq(ws)                          // word frequency, top 3
[[k,c[k]] @k:top(c,3)]
```

Version 1 targets **console programs and algorithms** (read text from stdin, compute, print). Servers, web, GUI and foreign-library access are on the roadmap, not in v1.

<!-- Every number below is measured and comes from a file in this repository; the source is named after each claim. -->

## Measured results

The yardstick is a hidden-test benchmark: 80 tasks per model (suite of 40, a held-out suite of 20 written after the library was frozen, an independent suite of 20 Rosetta Code tasks picked by a fixed rule). Models see the statement only, never the tests; up to 3 attempts with the error shown. Source: [`benchmarks/results/final_run.md`](benchmarks/results/final_run.md).

**Code tokens of the first attempt, 80 tasks per model** (o200k tokenizer; `final_run.md`, table "All three suites together"):

| model | Deem | plain Python | Python with the same brevity rules and library | Rust |
|---|---|---|---|---|
| Haiku | 4180 (-47%) | 7836 | 3816 (Deem +10%) | 18047 (+130%) |
| Sonnet | 3390 (-54%) | 7315 | 3550 (Deem -5%) | 15552 (+113%) |
| Opus | 3476 (-58%) | 8221 | 3783 (Deem -8%) | 20206 (+146%) |

All arms solve 80/80 within three attempts. First-try success is 77-79/80 for Deem against 79-80/80 for Python (same file).

**Read this honestly.** Most of the gain over plain Python comes from the brevity rules and the library placed in the prompt, not from the syntax: a Python prompt given the same rules and the same library is almost as short (the "Deem vs best Python" column; [`docs/HYPOTHESES.md`](docs/HYPOTHESES.md), final-run section). The language's own contribution is about 0-10% of tokens, visible on short tasks and absent on the independent suite.

**Errors caught before the program runs.** Typical bugs (a typo, a swapped variable, a number replaced by a string, a dropped argument) injected into programs Sonnet solved on suite 40 ([`benchmarks/results/errors_before_run.json`](benchmarks/results/errors_before_run.json), Deem after the lint step in [`errors_before_run_silent_v2.json`](benchmarks/results/errors_before_run_silent_v2.json), analysis in [`docs/SILENT_WRONG.md`](docs/SILENT_WRONG.md)):

| | rejected before run | wrong answer, silently |
|---|---|---|
| Deem | 95.9% | 2.5% |
| Rust | 96.1% | 3.6% |
| Python | 0.0% | 17.6% |

**Run speed.** Best Deem variant (interpreter, JIT, AOT or LLVM) against Rust `-O`; less than 1 means Deem is faster. Median of 11 warm runs, measured 2026-12-09 after speed steps D1–D5; then re-measured after D6–D9, when the LLVM path learned strings, maps, nested arrays and closures ([`docs/SPEED_D8.md`](docs/SPEED_D8.md), [`docs/SPEED_D9.md`](docs/SPEED_D9.md), [`docs/SPEED_D10.md`](docs/SPEED_D10.md), [`docs/SPEED_D11.md`](docs/SPEED_D11.md); measured with a second build running, ±10–20%) ([`benchmarks/results/execution.md`](benchmarks/results/execution.md); one Windows laptop, expect ±5–10% noise):

| fib | Monte Carlo | array 2M | sort 300k | parallel | file 200k lines | strings | sieve 3M | matmul 120x120 |
|---|---|---|---|---|---|---|---|---|
| 0.56 | 1.04 (LLVM) | 1.00 (LLVM) | 1.35 | 1.16 (LLVM) | 0.64 (LLVM) | 0.55 (LLVM) | 1.04 (LLVM) | 1.10 (LLVM) |

Against CPython 3.12 the best Deem variant is faster on all 10 benchmark tasks (1.5x on string processing up to 200x on Monte Carlo; same file). Across the programs the models wrote in the final run, Deem ran 4.4x faster than CPython ([`docs/HYPOTHESES.md`](docs/HYPOTHESES.md), final-run section). `deem build --llvm` now compiles 9 of the 10 tasks (all but json), and every one of them is within 1.5x of Rust. With large inputs the LLVM build is at 0.39x Rust on matmul, 0.97x on the sieve and 0.62x on file processing ([`docs/SPEED_FAIR.md`](docs/SPEED_FAIR.md), [`docs/SPEED_D10.md`](docs/SPEED_D10.md)). Read these wins with care: the Rust references are idiomatic `rustc -O` code with bounds checks and the default Windows allocator, while the Deem runtime proves bounds away in hot loops and ships its own size-class allocator. A hand-tuned Rust program would close that gap. The gap to Rust that remains is the sieve and file reading, and matmul on large inputs, where per-element ownership checks in `row[j]+=…` still cost time ([`docs/SPEED_D1.md`](docs/SPEED_D1.md) to [`docs/SPEED_D9.md`](docs/SPEED_D9.md), [`docs/SPEED_FAIR.md`](docs/SPEED_FAIR.md)).

**Generation speed with a prompt cache.** The Deem pack is about 1500 tokens, so it is worth caching. On a local Qwen2.5-Coder-7B (a timing measurement only, not a quality claim), 40 tasks, the same pack: 1.261 s per program without the cache, 0.56 s with it; prompt processing fell from 32.1 s to 2.4 s in total ([`benchmarks/results/cache_local.json`](benchmarks/results/cache_local.json)). With hosted models, Deem generation took longer than Python in the final run (for example Sonnet, 80 tasks: 181.5 s against 79.0 s for plain Python, [`final_run.md`](benchmarks/results/final_run.md)).

**Cost per request.** With the Deem description cached, a request covering a whole suite costs about 18% less than with the best Python arm on suite 40 (Sonnet and Opus) and about 7% less on the fresh suite; break-even is about 100 tokens of Python code per request. Without caching Deem is not cheaper (`docs/COST.md`, section "Добавлено: цена одного запроса"; details in [docs/USING_WITH_AI.md](docs/USING_WITH_AI.md)). The recommended way to give Deem to a model is the full pack with prompt caching.

**Per-task retrieval pack (optional, experimental).** Instead of the full pack, a 300-token core plus only the library functions that match the task statement (mode `r4`, see [docs/USING_WITH_AI.md](docs/USING_WITH_AI.md)). Sonnet, suite 40: 786 code tokens against 706 with the full pack, input 38,945 tokens against 62,442 for the 40 tasks, 40/40 on the first try (`benchmarks/results/developer_40_step7_r4_batch_aix.json` and `developer_40_step7_fullgap_batch_aix.json`; best Python on the same suite: 1031, `final_run.md`). The retrieval table is built from this repository's own benchmark tasks (leave-one-out), so treat it as a method, not a transferable score.

## Quick start

Building Deem itself needs a stable Rust toolchain. Using a built `deem` does not: the Rust toolchain is optional and is needed only for maximum speed. `deem build` uses `rustc` (LLVM path) when it finds one (`PATH`, `~/.cargo/bin` or `DEEM_RUSTC`); otherwise it writes a self-contained Cranelift-JIT runner executable and prints a note. `deem build --llvm` requires `rustc`; `deem doctor` shows which backends are available.

```bash
cargo build --release
target/release/deem run examples/hello.deem
```

A program with an executable example (`//>` lines are documentation and test at once):

```
//> sq(3)==9 && sq(-2)==4
sq(x)=x*x
print(1..<11|:sq(_)|sum)
```

```bash
target/release/deem run square.deem       # prints 385
target/release/deem test square.deem      # checks the //> examples
cargo test --release                    # the whole test suite
```

| command | what it does |
|---|---|
| `deem run file.deem [-O0\|-O1\|-O2] [--jit] [--no-par] [--time]` | run: interpreter, optionally with the JIT |
| `deem run -e "print(1+2)"` | code from the command line |
| `deem check file.deem [--json]` | parse and type-check, structured errors |
| `deem test file\|dir` | run the `//>` examples |
| `deem format file.deem [--pretty] [--write]` | canonical compact or readable form |
| `deem build file.deem -o file.exe [--llvm]` | native executable; LLVM through `rustc -O` when available, else a Cranelift runner; `--llvm` requires `rustc` |
| `deem doctor` | which build backends are available (rustc, Cranelift, OS/arch) |
| `deem inspect file.deem --tokens\|--ast\|--types\|--ir\|--opt-ir\|--graph` | internal representations |
| `deem fix / patch / outline / query / slice / grep` | tools for AI agents ([docs/AI_TOOLS.md](docs/AI_TOOLS.md)) |
| `deem synth file.deem --examples=ex.json` | fill `$` holes or repair a program from examples |

## Using Deem with an AI model

Give the model one text file (the "pack"), run what it writes with `deem run`, show it the structured error from `deem check --json` if the first try fails. Two ways to build the prompt, with measured trade-offs, are in **[docs/USING_WITH_AI.md](docs/USING_WITH_AI.md)**. The rules text is in [`spec/`](spec/); the prompt design is in [docs/PROMPT_PACK.md](docs/PROMPT_PACK.md).

## Limitations

* **Python is still shorter on unfamiliar tasks.** On the independent suite the best Deem arm is longer than the best Python arm for Sonnet (1628 against 1339 tokens, best arm per task) and for Opus (1747 against 1413); the gap is concentrated in tasks needing regular expressions, calendars, fractions or formatted numbers ([`docs/GAP_SEARCH.md`](docs/GAP_SEARCH.md), [`docs/R2_INDEP.md`](docs/R2_INDEP.md)). On unfamiliar tasks Python code is still 10-16% shorter and Deem is not cheaper per request (`docs/COST.md`). Library functions for part of these cases were added afterwards (`refind`, `fmtf`, `monthgrid`, dates, fractions as library pairs); the gain on independent tasks is only partly re-measured.
* The Deem prompt is longer than a plain Python prompt (1466 against 816 tokens, [`docs/HYPOTHESES.md`](docs/HYPOTHESES.md)), and a few more first attempts need a retry.
* Small local models write Deem poorly: Qwen2.5-7B solved 6-13 of 40 tasks against 35-38 for Python ([`docs/HYPOTHESES.md`](docs/HYPOTHESES.md)).
* Only Anthropic models (Haiku, Sonnet, Opus) were run in the final comparison. GPT and Gemini were not ([docs/RUN_OTHER_MODELS.md](docs/RUN_OTHER_MODELS.md) explains how to repeat the benchmark).
* No servers, sockets, web, GUI or calls into foreign libraries (FFI) yet. Native compilation covers a numeric subset; other programs run in the interpreter or JIT.
* Measurements were taken on one Windows machine, one run per cell.

## Roadmap

Goals 1-12 (language, tokens, errors, speed, benchmarks) are the v1 content. Next:

13. Server runtime (an HTTP server from a few tokens)
14. Web backend
15. Web frontend
16. GUI applications
17. Networking and concurrency
18. Foreign libraries (FFI)
19. Application benchmark: the same measurement method (hidden tests, tokens, errors before run, speed) applied to apps instead of console tasks

Design notes for the web layer: [docs/WEB_LAYER.md](docs/WEB_LAYER.md) (a proposal; nothing is implemented).

## Documentation

* [docs/QUICKSTART.md](docs/QUICKSTART.md) — five minutes: build, run, check, fix, prompt, the repair loop
* [docs/COMPARISON.md](docs/COMPARISON.md) — Deem against Python and Rust, with sources and where Deem loses
* [examples/showcase/](examples/showcase/README.md) — eight programs next to their Python equivalents, with token counts
* [docs/LANGUAGE_SPEC.md](docs/LANGUAGE_SPEC.md), [docs/GRAMMAR.md](docs/GRAMMAR.md), [spec/deem.ebnf](spec/deem.ebnf), [spec/deem.gbnf](spec/deem.gbnf) — the language and its grammar
* [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — compiler, IR, optimizer, runtime, backends
* [docs/PROMPT_PACK.md](docs/PROMPT_PACK.md), [docs/USING_WITH_AI.md](docs/USING_WITH_AI.md) — prompts for models
* [docs/AI_TOOLS.md](docs/AI_TOOLS.md) — agent tools: outline/query/slice, `deem fix`, holes `$`, `deem patch`
* [docs/LIBRARY_CATALOG.md](docs/LIBRARY_CATALOG.md), [docs/COOKBOOK.md](docs/COOKBOOK.md) — the concept library and 16 tested recipes
* [docs/HYPOTHESES.md](docs/HYPOTHESES.md), [docs/ROADMAP.md](docs/ROADMAP.md), [benchmarks/results/](benchmarks/results/) — every tested hypothesis and the raw results

## Repository layout

```
compiler/   lexer, parser, AST, types, IR, lowering (SSA), optimizer passes, graph, binary format, lint
runtime/    values, IR interpreter, standard library, helpers for native code
backend/    Cranelift JIT and AOT
cli/        the `deem` binary; tests/programs.rs holds the end-to-end tests
std/        standard library modules written in Deem
spec/       prompt packs and grammars
tests/      programs/*.deem with expected output, errors/*.deem with expected error codes
benchmarks/ execution (B), generation (A), developer (C, with real LLMs)
examples/   example programs
```

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
* MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option (`MIT OR Apache-2.0`).
