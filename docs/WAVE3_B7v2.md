# Wave 3, step B7v2: the model names the family, the search finds the parameters

Hypothesis 32 (B7). Lab step 130. Script `benchmarks/developer/scheme_synth_v2.py` (templates from `scheme_synth.py`), result `benchmarks/results/b7v2_scheme_synth.json`.

## What changed compared with B7

In B7 a human picked the template for 20 tasks by hand. Now a closed-book Sonnet (medium) agent sees all 40 tasks of suite 40 and a list of 7 families described in words (plus "none fits"). For each task the model gives a family letter and two new examples of its own with expected output. The search runs through that family's candidates and checks each one either against the statement's example only, or against the statement's example plus the model's examples.

## Results (40 tasks)

| | statement example only | + 2 model examples |
|---|---|---|
| solved | 17 | **18** |
| overfit (example passes, hidden tests fail) | 4 | **0** |
| no candidate found | 8 | 11 |
| model: "no family fits" | 11 | 11 |

- The model's family matches the hand labelling in 18 of 20 cases. It differs on fib_n and max_subarray: the model picked "running computation", which is reasonable, but the template has no such candidate.
- All 58 examples the model wrote for tasks with a family are correct.
- The model's examples removed all 4 overfits (median and mode are now solved). two_sum and second_largest moved to "no candidate found": the right candidate is not in the template.

## Tokens: the main finding

| On the 18 solved tasks | output tokens |
|---|---|
| C0 code (Deem, same effort level) | 304 |
| B7v2 answer: letter + 2 examples | 474 (**+56%**) |
| letter only | 18 (**−94%**), but 4 overfits out of 40 |

**Examples cost more than the code itself.** A short Deem program is already about as compact as a specification by examples. The gain comes only when the model sends the decision (the letter) and the system writes the rest. Overfits should be removed by a cheap choice between the candidates that pass the example, a B6-style question with options of about 1 token, rather than by examples.

The ceiling is the coverage of the templates. 7 families solve 18/40 (45%). If the remaining tasks are written as ordinary code, the total for 40 tasks is about 18 + (766 − 304) = **480 tokens against 766 for C0 (−37%)**. This is an estimate: it assumes the choice between candidates costs nothing.

## Conclusion

B7: **partially**. The model reliably names the family (18/20). Its examples are correct and remove overfits, but they are too expensive. Next step (B7v3): letter + choice between passing candidates in 1–2 rounds, and more template families (DP, simulation, parsing, matrices, sorting with a key), so that coverage grows beyond 45%. Goal 1 (−50%) is reachable only if coverage is ≥ 70% and the choice costs ≤ 3 tokens per task.
