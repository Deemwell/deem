# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - unreleased

First public version. Renamed from the working name AIX to Deem (formerly AIX): CLI `aix` -> `deem`, files `.aix` -> `.deem` and `.aixb` -> `.deemb`, env vars `AIX_*` -> `DEEM_*`, crates `aix_*` -> `deem_*`. Benchmark scripts still accept `--lang aix` and read the old `*_batch_aix.json` result files.

### Language
- Deem: a small, statically typed language for console programs and algorithms, with a syntax and standard library chosen by measuring LLM tokenizers and LLM output (see `docs/LANGUAGE_SPEC.md`, `docs/RESEARCH.md`).
- Type inference, pipelines, lambdas, arrays, maps, strings, JSON, file and stdin builtins, effects tracking, modules (`#name`), executable examples (`//> expr`).
- Standard library modules in `std/` (collections, text, math, stats, csv, concepts).
- Compiler diagnostics with stable error codes (`spec/errors.json`) and machine-applicable fixes.

### Tooling (`deem` CLI)
- `run`, `check`, `compile`, `build` (Cranelift AOT, or `--llvm` through `rustc`), `format`, `inspect`, `tokens`, `init`, `test`, `benchmark`.
- Tools for AI agents: `outline`, `query`, `slice`, `grep`, `view`, `index`, `fix`, `patch`, `check --prefix` (streaming validity check), `synth` (fill holes or repair a program from examples), `prompt` (print the language pack for a model; `--full`, `--core`, `--cache-hint`).
- Safe execution of model-written code: `--sandbox`, `--untrusted`, resource limits (`--timeout`, `--max-mem`, `--max-out`), `--allow-path`, effects manifest (`--manifest`).
- Machine-readable diagnostics: `--json`, `--ai`.
- Execution engines: interpreter (with automatic parallelism), optional Cranelift JIT (`--jit`), Cranelift AOT and LLVM (via `rustc`) native builds.

### Performance (speed steps D1-D11, details in `docs/SPEED_D1.md` ... `docs/SPEED_D11.md`)
- D1, D7: strings and dictionaries, string and I/O paths in the runtime.
- D2, D4, D5, D6: nested loops, shared bounds checks, loop-invariant array hoisting, nested arrays and `map`/`filter` in native code.
- D3: start-up cost of `deem run` measured by phase.
- D8, D10, D11: LLVM path (`deem build --llvm`): strings, nested arrays, maps, closures; array views and loop versioning; runtime allocator and I/O.
- D9: loop versioning by array length, if-conversion and pointer prefetch in the Cranelift JIT.
- Resulting speed against Rust `-O` and CPython: see the README and `docs/SPEED_FAIR.md`. Numbers are per task and per variant; some tasks are slower than Rust.

### AI benchmarks
- Hidden-test benchmark of 80 tasks per model (three suites) on Haiku, Sonnet and Opus against plain Python, Python with the same brevity rules and library, and Rust: output-token counts, first-try success, errors caught before run (`benchmarks/results/`, `docs/HYPOTHESES.md`, `docs/HYPOTHESES_V2.md`).
- Cost per request with a cached language description: `docs/COST.md`.
- Per-task retrieval pack (R4), experimental: `docs/USING_WITH_AI.md`.

### Known limitations
- Console programs only; no servers, GUI or foreign-library access.
- The Cranelift JIT and AOT paths target x86-64 Windows/Linux; see `docs/RELEASE_CHECKLIST.md` for non-Windows caveats.
- `deem build` needs `rustc` on `PATH` at build time.
- `std/` is read from disk at run time (next to the binary, or `DEEM_STD`).
