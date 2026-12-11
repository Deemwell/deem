# Hypothesis steps — Sonnet, first-attempt code tokens (o200k_base)

Same counting for every language: tokens of the programs of attempt 1.

| Variant | suite40 solved (first) | suite40 tokens | long solved (first) | long tokens |
|---|---|---|---|---|
| Python | 40 (39) | 1815 | 18 (17) | 2723 |
| Rust | 40 | 4691 | 18 | 5713 |
| AIX step 3 (dense style) | 40 (40) | 1038 | 18 (17) | 1917 |
| AIX step 4 (result display) | 40 (39) | 1114 | 18 (18) | 1782 |
| AIX step 4b (+order guarantees), run a | 40 (40) | 945 | 18 (18) | 1925 |
| AIX step 4b, run b | 40 (40) | 956 | 18 (18) | 1822 |
| AIX step 5a (`in`, `xs.pop()`, functions change top-level variables), run a | 40 (40) | 871 | 18 (18) | 1801 |
| AIX step 5a, run b | — | — | 18 (17) | 1755 |
| AIX step 6 (+`parts(s,seps)`), run a | — | — | 18 (17) | 1766 |
| AIX step 6, run b | — | — | 18 (17) | 1831 |
| AIX step 7 (`@[a,b]:pairs`, `join(rows,sep,inner)`, take records apart), run a | 40 (40) | 948 | 18 (17) | 1745 |
| AIX step 7, run b | — | — | 17 (15); 18 with the display fix | 1608 |

Step 5a vs Python: suite40 -52%, long -35% (mean of two runs).
Run-to-run spread of one variant: about +-3%.
Step 6 (`parts`) is within that spread of step 5a: no measurable gain. One of its two failures exposed a language gap (a function that reads a top-level variable and then assigns it with `=`), now closed: that run replays 18/18.

Step 7 vs Python on the long suite (mean of two runs): -38% (dev half -40%, test half -37%; step 5a+6: -35% / -34%).
Step 7, run b: 3 first-attempt failures (roman: one variable used for a number and a text; lru: no "none" line; inventory: `split(e)` where the fields are separated by `:` — copied from the prompt hint `o,k,v=split(c)`). After edits (round 2) 17/18; the last one, inventory, printed texts with spaces separated by spaces. That display rule was ambiguous and is fixed (texts with spaces print one per line) — found on a test-half task.

## Step 8: library catalog + fresh held-out suite

Protocol: the catalog (`docs/LIBRARY_CATALOG.md`, 40 functions by textbook area) was committed
first (bfc9eb5), the fresh suite (`benchmarks/developer/tasks_fresh.py`, 20 classic long tasks)
second (4f3622f), the implementation third. Python and AIX-without-the-new-library were run on
the fresh suite before the library existed.

| Suite | Python | AIX step 7 (no catalog) | AIX step 8 / 8b (catalog) |
|---|---|---|---|
| fresh 20 (held out) | 2471, 20/20 first try (2 runs) | 1604 (-35%), 19/20 (2 runs) | 847 (-66%); 8b: 20/20 first try (2 runs) |
| long 18 | 2723 | 1676 (-38%) | 1019 (-63%), 16-18/18 first try (3 runs) |
| 40 simple | 1815 | 948 | 738 (-59%), 39/40 (40/40 after the join fix) |

Where the fresh-suite gain comes from:

| Part of the fresh suite | tasks | Python | AIX no catalog | AIX catalog |
|---|---|---|---|---|
| a catalog function solves the core | 13 | 1732 | -37% | -80% |
| not covered by the catalog | 7 | 738 | -31% | -36% |

Caveats: the fresh suite was written by the same author as the catalog (order is provable, the
choice of tasks is not independent); the long suite is contaminated (several catalog entries are
textbook versions of its tasks). An independent task source is the next check.

Language gaps found on these runs and closed: `join` over records (`join(rle(s),"","")`); a
library function whose parameter or local is named like a user function inherited that
function's hidden arguments (`regions` / `maxby` with a user `c` / `f`); top-level arrays
changed by index were not seen as changed. Prompt 8b: separator shown in the split example
(`n,q,p=split(c,":")`) and "a variable keeps one type" — first-try failures from these two
causes disappeared on the fresh suite (19/20 -> 20/20).

## Generation time (hypothesis 20) — wall time of the model, same machine, runs in parallel

| Suite | Python | AIX step 8b | AIX + "write directly" (hypothesis 31) |
|---|---|---|---|
| 40 simple | 17.8 s (39/40) / 17.6 s with the line | 37.7 s (40/40) | 34.1 s (40/40) |
| long 18 | 23.1 s (17/18) / 23.2 s with the line | 54.8 s (17/18) | 47.5 s, 41.2 s (18/18, 18/18) |
| fresh 20 | 28.8 s, 29.5 s (20/20) | 58.8 s, 64.4 s (20/20) | — |

AIX code is 57-66% shorter, but the model takes about twice as long: it spends hidden reasoning
on the less familiar language (the subagent token totals are 4-6 thousand higher for AIX per
batch while the visible code is 1-1.7 thousand shorter). Hypothesis 20 ("fewer tokens ->
faster generation") is false for this setup. "Write directly" cuts AIX time by 10-13% without a
quality loss; Python is unaffected.

## Ablations (long suite, step 8b + "write directly"; one run each, spread between two full runs ~6%)

| Variant | tokens | vs Python | time | first try |
|---|---|---|---|---|
| full prompt (2 runs) | 1088 | -60% | 47 s, 41 s | 18/18, 18/18 |
| without the Style line | 1194 | -56% | 38 s | 17/18 |
| without the examples | 998 | -64% | 56 s | 16/18 |

The Style line is worth ~10% of the tokens; the examples cost a few tokens but buy quality and time.

## Error messages on retries (hypothesis 18), the same 15 earlier failures, edits

| Messages | fixed | answer tokens |
|---|---|---|
| plain (`error E0304 at 1:252: ...`) | 15/15 | 608 |
| AI format with slots and a ready fix (`--ai`) | 14/15 | 550 |

No gain from the AI format: rejected.

## Language or library? (roadmap item J) — fresh suite, Sonnet, two runs each

The same library in Python: `benchmarks/developer/pylib.py` (same names and results as the AIX
library, 32 checks), offered in three ways.

| Variant | tokens | vs Python | solved | library functions called |
|---|---|---|---|---|
| Python | 2471 | — | 20/20 | — |
| Python + library listed (`spec/prompt_python_lib.txt`) | 2340 | -5% | 20/20 | none (no import at all) |
| Python + "start every program with `from pylib import *`" (`prompt_python_lib2.txt`) | 2496 | +1% | 20/20 | none (imported in 40/40, never called) |
| Python + library + the same examples as the AIX prompt (`prompt_python_lib3.txt`) | 1476 | -40% | 20/20 | comps edit lis regions rle rot90 spiral topo ways |
| AIX + library (step 8/8b, four runs) | 847 | -66% | 20/20 | |

Reading: a library alone does not shorten Python — the model keeps writing the algorithms by
habit until examples show it calling the library. With the library and examples, AIX is still 43%
shorter than Python (847 vs 1476): about 40 points of the gain are the library, the rest is the
language. Generation time of the Python+library runs: 25-30 s, AIX 55-64 s.

## Independent suite (roadmap item C) — 20 Rosetta Code tasks chosen by a fixed rule, Sonnet

Selection rule and exclusions: `benchmarks/developer/tasks_indep.py` (committed before the runs).

| | Python (2 runs) | Rust | AIX step 9 (2 runs) |
|---|---|---|---|
| first-attempt code tokens | 2889 | 7420 (+157%) | 1727 (-40%) |
| solved first try | 20/20, 20/20 | 20/20 | 19/20, 19/20 |
| model wall time | 37 s, 46 s | 110 s | 121 s, 139 s |

On tasks the author did not choose AIX is 40% shorter than Python (66% on the author's fresh
suite): the library covers fewer of them. The one failure in both AIX runs is a language gap:
Lucas-Lehmer needs 2^p-1 for p up to 700; AIX integers are 64-bit and wrap silently, so the
program printed wrong numbers without an error (Python integers are unbounded). New roadmap item K.

## Generation time (roadmap item E) — suite 40, Sonnet, runs in parallel

| Prompt | model wall time | code tokens | solved first try |
|---|---|---|---|
| Python (control) | 16.7 s | 1647 | 39/40 |
| AIX step 9 (1466 prompt tokens; 2 runs) | 37.7 s, 34.1 s | 773 (-53%) | 40/40, 40/40 |
| E1: AIX minimal prompt (390 tokens) + "write directly" | 46.7 s, 38.5 s | 1338 (-19%) | 39/40, 38/40 |
| E2: AIX described as "Python with these changes" (800 tokens) | 46.1 s, 36.5 s | 934 (-43%) | 37/40, 34/40 |

Neither a shorter description nor a Python-relative one makes the model faster; both cost tokens
or quality. Across all suites AIX takes about 2x (up to 3x on the independent suite) the wall time
of Python for 40-66% fewer visible tokens; the agent token totals are 3-6 thousand higher for AIX
per batch. Without fine-tuning this is the price of a language the model has not seen in training:
it reasons more before writing. Ways that remain: fine-tuning (excluded for now), or making the
model choose instead of write (roadmap item D).

## Where the tokens of long programs go (step 5a+6, mean of four runs)

| Token class | Python | AIX | AIX minus half of Python |
|---|---|---|---|
| names | 643 | 342 | +20 |
| builtins and keywords | 357 | 116 | -62 |
| numbers | 174 | 199 | +112 |
| strings | 172 | 144 | +58 |
| punctuation | 1048 | 987 | +463 |
| spaces and newlines | 329 | 0 | -164 |

Punctuation is almost as long as in Python: `@x:xs{` and `for x in xs:` are both 5 tokens; constant indexes `x[0]` were 66 per run (~190 tokens), which step 7 attacks.
Spelling `c?{..}:{..}` instead of `if(c){..}else{..}` and `@c{..}` instead of `while c{..}`, applied to the model's own programs: -0.6% only.

## Retries (hypotheses 17-19)

All 27 failed first attempts of earlier runs, re-checked with the current compiler:

| | count |
|---|---|
| pass now without any change (closed by language changes) | 12 |
| fixed by `aix fix` without the model (hypothesis 19) | 0 |
| sent to the model | 15 |

The same 15 failures, two answer formats:

| Retry format | fixed | answer tokens |
|---|---|---|
| whole programs | 15/15 | 1476 |
| edits (`- old` / `+ new`) (hypothesis 17) | 15/15 | 642 (-57%) |

## Potential of the remaining language hypotheses (upper bounds on step 5a answers)

| Hypothesis | suite40 | long |
|---|---|---|
| 5 point-free (`\w.f(w)` -> `f`) | 1.3% | 0% |
| 10 pattern dispatch | 0% | 0.3-0.7% |
| 11 parse by template | 0% | about 3% |

## Item F in the prompt — A/B: the rule "a variable keeps one type" removed (suite 40, Sonnet, current compiler)

`spec/prompt_step9f.txt` = step 9 without that clause (1452 prompt tokens instead of 1466). Two runs each, same protocol (batch, hidden tests, up to 3 attempts).

| | first try | first-attempt code tokens | all tokens incl. retries | final |
|---|---|---|---|---|
| step 9 (control) | 37/40, 39/40 | 758, 802 | 862, 840 | 40/40, 40/40 |
| step 9f (rule removed) | 39/40, 40/40 | 791, 813 | 832, 818 | 40/40, 40/40 |

No retype errors in any run; programs that assign one name twice: 1-2 per run in both arms. The first-try failures are output layout (space- vs line-separated) and one `?:` branch type. Sonnet writes these programs without reusing a name for another type whether the rule is there or not, so the clause neither costs nor saves anything measurable: first try +1.5 tasks, first-attempt tokens +3%, total tokens -3% — all within run-to-run noise. Decision: keep step 9 for the final run (no win; comparable with all earlier results). Item F stays useful for weak models' programs (26 saved failures -> 6 pass).
