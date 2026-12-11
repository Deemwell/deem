# Roadmap (agreed 2026-11-16)

Order of work. After every item: tests, measurements, a commit. After all items: a comparative
run on several models (Deem vs Python vs Rust, all metrics), then the results go to GitHub.

| # | Item | Status |
|---|---|---|
| H | Hidden-argument bug: a function reading global `x`, called from a function with its own local `x`, received the local value | done: hidden parameters have their own names (`deem__g_x`); test hidden_args |
| A | Local model on the GPU (llama.cpp): hypotheses 21 (grammar-constrained decoding) and 22 (share of near-certain tokens) | done: 21 refuted (14/40 vs 13/40, runaway repeats); 22: near-certain tokens Deem 60%, Python 79%, Rust 87% |
| B | Baseline on several models: local Qwen2.5-Coder-7B, Qwen2.5-7B, Sonnet; commands prepared for GPT / Gemini (run by the user) | done: suite 40 — Qwen-Coder Deem 13/40, Python 38, Rust 34; Qwen-Instruct Deem 6/40, Python 35, Rust 24; commands in docs/RUN_OTHER_MODELS.md |
| J | Python with the same library: is the token gain the language or the library? | done: Python+library+examples -40% vs Python; Deem -66% (-43% vs Python+library). **Revised by the final run:** that control had no brevity rules; with them Python is as short as Deem |
| C | Independent tasks from a third-party list | done: 20 Rosetta Code tasks by a fixed rule; Deem -40% vs Python, Rust +157%; Deem 19/20 (integer overflow) |
| K | Integers wrap silently at 64 bits (wrong answer, no error); Python integers are unbounded: big integers or at least an overflow error | done: ints are unbounded in `deem run` (64-bit fast path, big only past the range; literals, `int(text)`, map keys); `--jit` replays in the interpreter on overflow; compiled programs stop with R0112 (checks merged per block, range analysis; +17-35% on montecarlo/array/primes); lucas_lehmer now passes |
| E | Generation time (Deem code is shorter but takes ~2x longer to write): familiar names, shorter prompt, more examples | measured: shorter prompt and Python-relative prompt do not help (36-47 s vs 34-38 s, worse tokens or quality); ~2x remains |
| F | Variables that hold a text in one place and an array or number in another | done: `x=value of another type` in the scope where x was declared starts a new variable of that name (static types kept); `gcd=gcd(a,b)` reads the function; of 26 saved model programs that failed with "cannot assign", 10 compile now and 6 pass the hidden tests (the rest are real bugs or type changes inside a branch/loop); prompt A/B (rule "a variable keeps one type" removed, suite 40, Sonnet, 2+2 runs): no difference beyond noise, step 9 kept |
| D | Prototype "intent + search": the model writes what is needed, the system assembles and checks how | done: `deem synth` fills `$` holes and repairs programs by 1-2 token edits against the statement example; fixes 9 of 242 saved final failures (3.7%, 4 more only fit the example), 0 of 34 in a live Qwen-7B run: 75% of failures are compile errors from not knowing Deem. Weak lever; `llm_bench --synth` kept for the final run; no further tuning for 7B models |
| G | Speed: texts, user functions inside library algorithms, LLVM path in Benchmark B | done (partly): interpreter -O2 primes 7.2 s -> 1.7 s (arrays passed on both edges of a branch were copied); JIT kernels get dying arrays moved (matmul run 31 -> 22 ms); one-byte `split` without substring search; LLVM path in Benchmark B (montecarlo 0.93x Rust, fib 0.56x). Best Deem / Rust now: fib 0.56, montecarlo 0.93, array 1.3, sort 1.4, parallel 2.0, file 2.6, strings 2.7, primes 3.0, matmul 3.3. Left: texts need a cheaper string representation (two allocations per piece), matmul/primes need nested arrays in native code and structured loops in the LLVM path |
| I | Documentation: LANGUAGE_SPEC, PROMPT_PACK, catalog | done: LANGUAGE_SPEC (destructuring loops, 3-argument join, the whole concept library, builtins by module incl. algo, run modes incl. LLVM/replay/synth), PROMPT_PACK (working pack step 9 and its measured results; int is unbounded), README (current results of Benchmarks A/B/C, honest weak spots), ARCHITECTURE (big ints, JIT replay, overflow checks, LLVM path), AI_TOOLS (`deem synth`); examples and doc-tests re-run: 25 examples, 101 `//>` examples, cookbook unchanged |
| Final | Comparative run on several models, all metrics: output and input tokens, generation time, first-try and final quality, program speed; Deem vs Python vs Rust | done (Haiku, Sonnet, Opus; 80 tasks; 6 prompt arms incl. fair controls): Deem -47..-58% code tokens vs plain Python, but Python with the same brevity rules and library is as short (Deem vs best Python: +10% Haiku, -5% Sonnet, -8% Opus); quality 80/80 everywhere; Deem programs 4.4x faster than CPython. The token gain is mostly the prompt, not the syntax (HYPOTHESES.md, final run). GPT/Gemini not run |
| Publish | Push the branch to GitHub (only with the user's go-ahead at that moment) | |

Metrics of the final run: output code tokens (first attempt), hidden/total generated tokens
where the API reports them, input tokens, wall-clock generation time, tokens per second,
first-try and final success on hidden tests (dev/test halves and held-out suites), attempts,
retry tokens, run time of the programs, compile time.

## Later goals (moved from the README)

Goals 1-12 (language, tokens, errors, speed, benchmarks) are the v1 content. Next:

13. Server runtime (an HTTP server from a few tokens)
14. Web backend
15. Web frontend
16. GUI applications
17. Networking and concurrency
18. Foreign libraries (FFI)
19. Application benchmark: the same measurement method (hidden tests, tokens, errors before run, speed) applied to apps instead of console tasks

Design notes for the web layer: [WEB_LAYER.md](WEB_LAYER.md) (a proposal; nothing is implemented).
