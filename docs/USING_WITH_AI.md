# Using Deem with an AI model

A model needs two things to write Deem: the **rules text** (a "pack") in its system prompt, and a loop that runs the program and returns errors. This page describes the two ways to build the pack, how to wire the loop, and what each costs, using only numbers from this repository's benchmark files.

**Recommendation: use the full pack with prompt caching.** The retrieval pack is optional and experimental: its per-task block is not cacheable, so with caching it costs more per request than the full pack (`docs/COST.md`, section "Добавлено: цена одного запроса", and the cost table below).

## 1. The two packs

| | Full pack | Retrieval pack |
|---|---|---|
| Files | `spec/prompt_step9_gap.txt` | `spec/prompt_core300_gap.txt` + `benchmarks/developer/retrieve.py`, mode `r4` |
| System prompt | the whole language, the whole library, style rules, examples (about 1500 tokens; `docs/PROMPT_PACK.md`) | a short core (about 300 tokens, the "core300" pack) and two example programs |
| Per task | nothing added; the system prompt is identical for every task, so it can be cached | the task statement plus 5-12 library functions chosen by statement words, each with a one-line usage example, plus the 4 nearest solved programs |
| Best when | many tasks per session, prompt caching available, tasks unlike the library's examples | input tokens matter more than a small loss in code length, tasks close to the solved examples |

`prompt_step9_gap.txt` is `prompt_step9.txt` plus the library gaps found in `docs/GAP_SEARCH.md` (named built-ins, regular expressions, formatted numbers, calendar, dates, fractions as pairs). The older `spec/prompt_step9.txt` is the pack used in the final comparative run (`benchmarks/results/final_run.md`).

**Rust toolchain is optional.** The model's code runs with `deem run` and builds with `deem build` on a machine without Rust: `deem build` then produces a self-contained executable that runs through the built-in Cranelift JIT. Installing Rust (https://rustup.rs) is needed only for maximum speed: with `rustc` found, `deem build` compiles through LLVM automatically. `deem doctor` shows what is available.

## 2. Building the prompt

### `deem prompt`: no file hunting

The compiler embeds both packs at build time:

```bash
deem prompt                # the recommended pack (same as --full): spec/prompt_step9_gap.txt
deem prompt --full         # explicit full pack
deem prompt --core         # the short core (about 300 tokens): spec/prompt_core300_gap.txt
deem prompt --cache-hint   # one line on prompt caching
```

Pipe it straight into your tooling, e.g. `deem prompt > system.txt`. The output is the pack text only (no banner), so it stays byte-identical between calls and can be cached. `--cache-hint` prints: put the pack first in the system prompt, keep it byte-identical, put only the task in the user message.

### Full pack

The system prompt is the file as is (or the output of `deem prompt`). The user message is the task statement.

```python
from pathlib import Path

SYSTEM = Path("spec/prompt_step9_gap.txt").read_text(encoding="utf-8").strip()

def build_full(statement: str) -> dict:
    return {"system": SYSTEM, "user": statement}
```

Keep `SYSTEM` byte-identical between calls so the provider's prompt cache (or llama.cpp's `cache_prompt`) can reuse it.

### Retrieval pack (mode r4)

`retrieve.py` selects the library functions and similar solved programs for a statement. Run from the repository root.

```python
import sys
sys.path.insert(0, "benchmarks/developer")
import retrieve as rv

rv.set_gap(True)                     # use the "_gap" copies of the packs
SYSTEM = rv.system_pack(gap=True)    # core300_gap + two example programs

def build_r4(statement: str) -> dict:
    sel = rv.select(statement, mode="r4")      # no exclude: this task is not in the table
    return {"system": SYSTEM, "user": statement + rv.block(sel)}
```

`rv.block(sel)` appends a "Useful functions:" paragraph (signature plus a usage example from `std/concepts.deem` for each function) and a "Similar solved tasks:" list with statement and program. The retrieval table is built from the dev tasks of this repository's three benchmark suites (`tasks40.py`, `tasks_fresh.py`, `tasks_indep.py`) and the programs that solved them, so the similar programs are benchmark programs. Tasks far from them get the function list but weak examples.

### The loop

Both packs end with the same step: run the answer, feed errors back.

```bash
deem check prog.deem --json     # structured errors with codes, before running
deem run prog.deem < input.txt  # run it
deem test prog.deem             # //> examples, if the program has them
```

On a failed check, send the JSON error back to the model and ask for the corrected program (the final run allowed up to 3 attempts, `final_run.md`). Error codes are catalogued in `spec/errors.json`. See `docs/PROMPT_PACK.md` for the correction protocol.

### The repair loop

Diagnostics are written for a model that reads them once and fixes the program. Every frequent error ends with one concrete repair in Deem syntax:

```
error[E0401]: unknown function `frq`
   = hint: did you mean `freq`?
   = fix (apply with `deem fix`): replace with `freq`
   = try: write `freq(xs)`
```

With `--json` the same text is the `repair` field (a string; the existing `fix` object, present only when the compiler can apply an edit itself, is unchanged). Runtime errors get it too: `{"ok":false,"runtime_error":{"code":"R0201","msg":...,"trace":[...],"repair":"..."}}`.

The repairs cover the errors that model-written programs hit most often in `benchmarks/results/*_batch_aix*.json`:

| error | repair line |
|---|---|
| E0314 branches of `?:` differ in type | give both branches one type, e.g. `c?[x]:[]`; use `if(c){..}else{..}` for side effects |
| E0304 variable changes type | write `r2=...` (a new name) and use it from there on |
| E0402 unknown variable | names made inside a loop, block or lambda are not visible outside: assign first (`w=0`) or fix the spelling |
| E0401/E0402 typo | `did you mean`: edit distance over variables, functions, built-ins and `std/concepts.deem` names, with the signature, e.g. `write `words(s:str)`` |
| E0303 wrong arity | the signature from the built-in table or the library line; `min`/`max` with 3+ arguments: `min([a,b,c])` |
| E0302 `n+s` | `"{a}{b}"` or `str(n)` |
| E0417 built-in as value | `len(x)` or `\x.len(x)` |
| E0105 unknown escape `\d` | `\\d` for a literal backslash |
| E0201 missing `,` or `)` | separate arguments with `,`, chain steps with `|` |
| R0201 cannot parse as int | `a,b=ints(s)` / `ints(s)` take every integer out of text |
| R0102 key not found | `m[k]??0` or `k in m?m[k]:0` |

Loop: run `deem check prog.deem --json`; if `ok` is false, send the `msg`, `line`/`col`, `repair` (and `fix`, which `deem fix --write` can apply with no model call) back, ask for the corrected whole program; then `deem run`, and on a runtime error send `runtime_error.msg` and `repair` the same way. Three attempts were enough in the final run.

## 3. Measured trade-offs

Sonnet, hidden tests, code tokens of the first attempt (o200k estimate; batch protocol, `protocol` field of the result files). All arms below solved every task. "Best Python" is the shorter of the two controlled Python arms (same brevity rules, with or without the same library) from `final_run.md`.

| suite (tasks) | full pack, code tokens | full pack, input tokens | retrieval, code tokens | retrieval, input tokens | best Python, code tokens |
|---|---|---|---|---|---|
| 40 | 706 | 62,442 | 786 (r4) | 38,945 | 1031 |
| fresh (20) | 887 | 35,859 | 836 (r4, with dates and fractions library) | 22,361 | 972 |
| independent (20) | 2017 | 39,093 | 1709 (r3, the predecessor of r4) | 17,169 | 1466 |

Sources: `benchmarks/results/developer_40_step7_fullgap_batch_aix.json`, `developer_40_step7_r4_batch_aix.json`, `developer_fresh_step7_fullgap_batch_aix.json`, `developer_fresh_step7_r4lib_batch_aix.json`, `developer_indep_step7_fullgap_batch_aix.json`, `developer_indep_step7_r3_batch_aix.json` (all in `benchmarks/results/`); Python numbers from `final_run.md`. Input tokens are the totals for all tasks of the suite as recorded in the files.

What the table says:

* Retrieval cuts the input by 38% on suite 40, 38% on fresh and 56% on independent (62,442 to 38,945; 35,859 to 22,361; 39,093 to 17,169). If you pay per input token and cannot cache, that is the saving.
* Code length is within about 10% of the full pack: longer on suite 40 (786 against 706), shorter on the two other suites. These are single runs on 20-40 tasks; do not read the sign of a small difference.
* Both packs beat best Python on suite 40 and fresh. Neither beats it on the independent suite: Python with a library and brevity rules is shorter (1466), which is the main limitation of Deem (`docs/GAP_SEARCH.md`, `docs/R2_INDEP.md`).
* The full pack is the same text for every task, so it caches well. On a local Qwen2.5-Coder-7B (timing only), 40 tasks: 1.261 s per program without cache, 0.56 s with it (`benchmarks/results/cache_local.json`). The retrieval pack changes per task, so only its short core is cacheable; on the same local model the core-only pack took 1.149 s per program without cache (same file).
* Generation time on hosted models is longer than for Python: Sonnet, 80 tasks, 181.5 s for Deem against 79.0 s for plain Python (`final_run.md`).
* Retrieval was measured with leave-one-out on benchmark tasks. Its advantage on tasks outside that distribution has not been measured.

## 4. Cost per request

Token counts are not price. Priced per request with the description cached (cached input at 0.1x, output at 5x; `docs/COST.md`, section "Добавлено: цена одного запроса", all tasks of a suite in one request, units are input-token equivalents):

| suite, model | Deem full pack, cached | best Python, cached | difference |
|---|---|---|---|
| 40, Sonnet | 6788 | 8292 (pystyle) | -18% |
| 40, Opus | 7287 | 8832 (pystyle) | -17.5% |
| fresh, Sonnet | 6377 | 6882 (pymax) | -7% |
| fresh, Opus | 6697 | 7212 (pymax) | -7% |

* Break-even: a cached Deem description costs about 65-135 token-equivalents more than the Python one, so Deem is cheaper when a request produces more than about 100 tokens of Python code (roughly 5-8 lines). Tiny one-line tasks, one request each, are cheaper in Python.
* Without caching Deem is not cheaper per task (the 1466-token description outweighs a code saving of a few tokens); the same file shows 1.7-5.2x for per-task requests. Caching is not optional for the cost claim.
* On unfamiliar tasks (independent suite) Python code is still 10-16% shorter and Deem is not cheaper (`docs/COST.md`, `docs/GAP_SEARCH.md`).

## 5. Practical advice

* Start with the full pack, cached. It has no moving parts and is the one validated on three models (Haiku, Sonnet, Opus, `final_run.md`).
* Consider retrieval (experimental) only when you cannot cache and input cost dominates and your tasks look like text/number/sequence processing from the cookbook (`docs/COOKBOOK.md`).
* Always run `deem check --json` before `deem run`; about 96% of typical injected bugs are rejected at that stage (`docs/SILENT_WRONG.md`).
* Small local models (7B) write Deem poorly (6-13 of 40 tasks, `docs/HYPOTHESES.md`); use them only to measure speed.
* To repeat the benchmark on another model (GPT, Gemini, local): `docs/RUN_OTHER_MODELS.md`.
