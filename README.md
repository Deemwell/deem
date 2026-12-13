<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.svg">
  <img src="docs/img/hero-light.svg" alt="Deem: Short like Python. Fast like Rust. Designed for code written by AI models. The primes program is 30 tokens in Deem and 115 in Python." width="100%">
</picture>

[![CI](https://github.com/Deemwell/deem/actions/workflows/ci.yml/badge.svg)](https://github.com/Deemwell/deem/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-338ced)](#license)
[![Version 0.1.0](https://img.shields.io/badge/version-0.1.0-338ced)](CHANGELOG.md)

**[Website](https://deemwell.ru/deem)** · **[Download v0.1.0](https://github.com/Deemwell/deem/releases/latest)** · **[Quickstart](docs/QUICKSTART.md)**

</div>

**Deem is a small, statically typed programming language designed for large language models to write.** Its syntax and standard library were shaped by measurements of what real LLM tokenizers and real LLMs produce, not by what humans find pleasant to type. A model writes a short Deem program, the compiler checks it before it runs, and an optimizing SSA backend (interpreter, Cranelift JIT/AOT, optional LLVM path) executes it at native-like speed. Version 1 targets **console programs and algorithms** (read text from stdin, compute, print); servers, web, GUI and foreign-library access are on the roadmap, not in v1.

<!-- Every number below is measured and comes from a file in this repository; the source is named after each claim. -->

## Why Deem

1. **Fewer tokens.** Models write 47-58% fewer code tokens than with plain Python. With a cached prompt, a request costs 7-18% less than the best Python setup we measured ([docs/COMPARISON.md](docs/COMPARISON.md), sections 1-2).
2. **Errors before running.** The checker rejects 95.9% of typical injected bugs before the program runs; Python catches 0% before run. Errors come as structured JSON (`deem check --json`) so a model can repair code in one step ([docs/SILENT_WRONG.md](docs/SILENT_WRONG.md)).
3. **Native speed.** Compiled through LLVM, Deem runs at 0.4-1.35x the time of idiomatic Rust on our benchmark tasks, and 1.5-200x faster than CPython ([docs/SPEED_FAIR.md](docs/SPEED_FAIR.md)).

## Deem next to Python

Primes below `n`: count, last three, twin pairs. Same output, 30 tokens against 115 (o200k).

```
p=primes(nums[0])
print(len(p),p[-3:],len(pairs(p)|?_[1]-_[0]==2))
```

```python
n = int(input())
sieve = [True] * n
sieve[:2] = [False, False]
for i in range(2, int(n ** 0.5) + 1):
    if sieve[i]:
        for j in range(i * i, n, i):
            sieve[j] = False
p = [i for i in range(n) if sieve[i]]
print(len(p), p[-3:], sum(1 for a, b in zip(p, p[1:]) if b - a == 2))
```

These are hand-written examples, not model output. Across 8 programs Deem is 23% shorter (442 against 574 tokens); in 2 of 8 Python is shorter ([examples/showcase](examples/showcase/README.md)).

## Measured results

The yardstick is a hidden-test benchmark: 80 tasks per model (a suite of 40, a held-out suite of 20, an independent suite of 20 Rosetta Code tasks), models Claude Haiku, Sonnet and Opus, up to 3 attempts, one Windows laptop. Models see the statement only, never the tests. Source: [`benchmarks/results/final_run.md`](benchmarks/results/final_run.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/tokens-dark.svg">
  <img src="docs/img/tokens-light.svg" alt="Code tokens written by Haiku, Sonnet and Opus on 80 tasks. Deem 4180, 3390, 3476; Python with the same brevity rules 3816, 3550, 3783; plain Python 7836, 7315, 8221; Rust 18047, 15552, 20206." width="100%">
</picture>

**Read this honestly.** Most of the gap against plain Python comes from the brevity rules and the library placed in the prompt, not from the syntax. A Python prompt given the same rules and library lands within 10% of Deem; the language's own contribution is about 0-10% of tokens ([docs/COMPARISON.md](docs/COMPARISON.md), section 1).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/speed-dark.svg">
  <img src="docs/img/speed-light.svg" alt="Deem run time divided by Rust time per task: fib 0.56, Monte Carlo 1.04, array 1.00, sort 1.35, parallel 1.16, file 0.64, strings 0.55, sieve 1.04, matmul 1.10." width="100%">
</picture>

The Rust references are idiomatic `rustc -O` programs with bounds checks and the default allocator; hand-tuned Rust would close the gap. Against CPython 3.12 the best Deem variant is faster on all 10 benchmark tasks. Details: [`benchmarks/results/execution.md`](benchmarks/results/execution.md), [docs/SPEED_D10.md](docs/SPEED_D10.md), [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/stats-dark.svg">
  <img src="docs/img/stats-light.svg" alt="Cost per request 7 to 18 percent lower with a cached prompt; first try 77 to 79 of 80 against Python 79 to 80; 95.9 percent of injected bugs caught before run against 0 percent for Python." width="100%">
</picture>

Cost needs the prompt cache; without it Deem is not cheaper ([docs/COST.md](docs/COST.md), [docs/USING_WITH_AI.md](docs/USING_WITH_AI.md)). The full numbers, the error-injection table, generation speed, the per-task retrieval pack and every caveat are in **[docs/BENCHMARKS.md](docs/BENCHMARKS.md)**; the cross-language summary is **[docs/COMPARISON.md](docs/COMPARISON.md)**.

## Where Deem loses

* **Unfamiliar tasks.** Python is 10-16% shorter on the independent suite (regular expressions, calendars, fractions, formatted numbers) and Deem is not cheaper per request there ([docs/GAP_SEARCH.md](docs/GAP_SEARCH.md), [docs/R2_INDEP.md](docs/R2_INDEP.md)).
* **Tiny tasks without a prompt cache.** The language pack is 1692 tokens, so a one-off one-line task is cheaper in Python ([docs/COST.md](docs/COST.md)).
* **The language is new.** First try is 77-79 of 80 against 79-80 for Python, and small local models write it poorly (Qwen2.5-7B solved 6-13 of 40 tasks against 35-38 for Python). Generation is slower on hosted models (Sonnet, 80 tasks: 181.5 s against 79.0 s).
* **`json` programs do not compile on the LLVM path**; native compilation covers a subset of the language.
* **Only Anthropic models were measured.** GPT and Gemini were not ([docs/RUN_OTHER_MODELS.md](docs/RUN_OTHER_MODELS.md)).
* **Scope.** No servers, sockets, web, GUI or foreign-library calls yet; one machine, one run per cell.

## Install

Prebuilt binaries will be published on the Releases page soon. For now, build from source with a stable Rust toolchain:

```bash
git clone https://github.com/Deemwell/deem && cd deem
cargo build --release          # binary: target/release/deem
```

Using a built `deem` does not require Rust: the Rust toolchain is optional and needed only for maximum speed. `deem build` uses `rustc` (LLVM path) when it finds one, otherwise it writes a self-contained Cranelift-JIT runner; `deem doctor` shows which backends are available ([docs/CLI.md](docs/CLI.md)).

## Quickstart

```bash
target/release/deem run examples/hello.deem             # hello, world!
target/release/deem run -e "print(1+2)"                # 3
echo "3 4 5" | target/release/deem run -e 'print(sum(nums))'   # 12
target/release/deem check examples/hello.deem --json    # structured errors
target/release/deem test examples/hello.deem            # runs the //> examples
```

Five minutes, step by step: **[docs/QUICKSTART.md](docs/QUICKSTART.md)**. All commands and the repository layout: [docs/CLI.md](docs/CLI.md).

## Using with AI

1. `deem prompt` prints the language pack; put it first in the system prompt and cache it.
2. `deem run program.deem` runs what the model wrote.
3. `deem check --json` returns the structured error (with a fix, where one exists) to show the model if the first try fails.

Two ways to build the prompt, with measured trade-offs: **[docs/USING_WITH_AI.md](docs/USING_WITH_AI.md)**. Prompt design: [docs/PROMPT_PACK.md](docs/PROMPT_PACK.md); agent tools: [docs/AI_TOOLS.md](docs/AI_TOOLS.md).

## Documentation

* [docs/QUICKSTART.md](docs/QUICKSTART.md): five minutes with Deem
* [docs/COMPARISON.md](docs/COMPARISON.md): Deem against Python and Rust, with sources and where Deem loses
* [docs/BENCHMARKS.md](docs/BENCHMARKS.md): the full measured results
* [docs/CLI.md](docs/CLI.md): commands and repository layout
* [examples/showcase](examples/showcase/README.md): eight programs next to their Python equivalents, with token counts
* [docs/LANGUAGE_SPEC.md](docs/LANGUAGE_SPEC.md), [docs/GRAMMAR.md](docs/GRAMMAR.md), [spec/deem.ebnf](spec/deem.ebnf), [spec/deem.gbnf](spec/deem.gbnf): the language and its grammar
* [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): compiler, IR, optimizer, runtime, backends
* [docs/PROMPT_PACK.md](docs/PROMPT_PACK.md), [docs/USING_WITH_AI.md](docs/USING_WITH_AI.md), [docs/AI_TOOLS.md](docs/AI_TOOLS.md): working with models
* [docs/LIBRARY_CATALOG.md](docs/LIBRARY_CATALOG.md), [docs/COOKBOOK.md](docs/COOKBOOK.md): the concept library and tested recipes
* [docs/HYPOTHESES.md](docs/HYPOTHESES.md), [docs/ROADMAP.md](docs/ROADMAP.md), [benchmarks/results/](benchmarks/results/): every tested hypothesis and the raw results

## Roadmap

No dates.

* **Done (v0.1.0):** language, compiler, interpreter, JIT, LLVM builds, AI tools (`fix`, `check --json`, `prompt`), benchmarks with three Claude models.
* **Now:** prebuilt binaries for Windows, Linux and macOS; measurements with GPT and Gemini; a suite of larger, realistic tasks.
* **Next:** full speed without a Rust toolchain (Cranelift backend), `json` on the native path, Apple Silicon JIT, an editor extension, a package registry. Later goals (server runtime, web, GUI, FFI, application benchmark): [docs/ROADMAP.md](docs/ROADMAP.md).

## Links

- Website: [deemwell.ru/deem](https://deemwell.ru/deem)
- Releases: [github.com/Deemwell/deem/releases](https://github.com/Deemwell/deem/releases)
- Issues and feedback: [github.com/Deemwell/deem/issues](https://github.com/Deemwell/deem/issues)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option (`MIT OR Apache-2.0`).
