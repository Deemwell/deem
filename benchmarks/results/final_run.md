# Final comparative run (Haiku, Sonnet, Opus)

Protocol: closed book (the model reads one file with the language rules and all task statements), hidden tests, up to 3 attempts with the error shown; the same statements, tests and feedback for every arm. One run per cell. Token counts: o200k tokenizer. Model time: wall time of the first round (all tasks of the suite in one answer).

Arms: **AIX** (step 9 prompt: language + library + style rules, 1466 tokens); **Python** / **Rust** (one-line system text); **+ style** (the same brevity rules as AIX); **Python + library + style** (pylib.py with the same functions as the AIX library, the same examples and style rules).

## Suite 40 (dev/test halves)

| model | arm | first try | solved | code tokens, 1st attempt | vs Python | output tokens, all attempts | input tokens | model time, s | build, s | run, s |
|---|---|---|---|---|---|---|---|---|---|---|
| haiku | AIX | 39/40 | 40/40 | 915 | -58% | 952 | 63377 | 61.0 | 0.87 | 4.04 |
| haiku | Python | 40/40 | 40/40 | 2169 | +0% | 2169 | 4122 | 35.8 | 0.0 | 51.82 |
| haiku | Python + style | 40/40 | 40/40 | 1071 | -51% | 1071 | 8002 | 112.6 | 0.0 | 30.31 |
| haiku | Python + library + style | 40/40 | 40/40 | 1150 | -47% | 1150 | 35762 | 31.2 | 0.0 | 17.25 |
| haiku | Rust | 40/40 | 40/40 | 5018 | +131% | 5018 | 4482 | 61.4 | 21.68 | 12.01 |
| haiku | Rust + style | 39/40 | 40/40 | 3819 | +76% | 3977 | 9390 | 116.9 | 24.7 | 10.93 |
| sonnet | AIX | 37/40 | 40/40 | 822 | -53% | 924 | 66771 | 31.3 | 0.78 | 3.8 |
| sonnet | Python | 40/40 | 40/40 | 1767 | +0% | 1767 | 4122 | 18.2 | 0.0 | 15.67 |
| sonnet | Python + style | 39/40 | 40/40 | 1031 | -42% | 1073 | 8261 | 55.9 | 0.0 | 29.95 |
| sonnet | Python + library + style | 39/40 | 40/40 | 1112 | -37% | 1148 | 36709 | 14.3 | 0.0 | 17.14 |
| sonnet | Rust | 40/40 | 40/40 | 4726 | +167% | 4726 | 4482 | 44.4 | 21.05 | 12.07 |
| sonnet | Rust + style | 39/40 | 40/40 | 3135 | +77% | 3240 | 9530 | 102.1 | 20.98 | 12.57 |
| opus | AIX | 40/40 | 40/40 | 806 | -63% | 806 | 61762 | 50.0 | 0.79 | 4.2 |
| opus | Python | 40/40 | 40/40 | 2170 | +0% | 2170 | 4122 | 42.6 | 0.0 | 8.45 |
| opus | Python + style | 40/40 | 40/40 | 1141 | -47% | 1141 | 8002 | 65.6 | 0.0 | 8.76 |
| opus | Python + library + style | 40/40 | 40/40 | 1187 | -45% | 1187 | 35762 | 34.5 | 0.0 | 17.74 |
| opus | Rust | 40/40 | 40/40 | 4996 | +130% | 4996 | 4482 | 76.8 | 20.76 | 12.04 |
| opus | Rust + style | 40/40 | 40/40 | 3973 | +83% | 3973 | 9042 | 137.2 | 21.61 | 12.06 |

## Held-out suite (20, written after the library catalog)

| model | arm | first try | solved | code tokens, 1st attempt | vs Python | output tokens, all attempts | input tokens | model time, s | build, s | run, s |
|---|---|---|---|---|---|---|---|---|---|---|
| haiku | AIX | 20/20 | 20/20 | 1139 | -60% | 1139 | 31258 | 87.8 | 0.4 | 1.88 |
| haiku | Python | 20/20 | 20/20 | 2839 | +0% | 2839 | 2438 | 50.1 | 0.0 | 5.64 |
| haiku | Python + style | 20/20 | 20/20 | 1513 | -47% | 1513 | 4378 | 102.4 | 0.0 | 5.54 |
| haiku | Python + library + style | 20/20 | 20/20 | 1101 | -61% | 1101 | 18258 | 38.5 | 0.0 | 9.4 |
| haiku | Rust | 19/20 | 20/20 | 5422 | +91% | 5868 | 3043 | 83.1 | 14.07 | 5.55 |
| haiku | Rust + style | 19/20 | 20/20 | 3946 | +39% | 4141 | 5343 | 282.0 | 13.5 | 5.85 |
| sonnet | AIX | 20/20 | 20/20 | 857 | -67% | 857 | 31258 | 54.7 | 0.43 | 2.0 |
| sonnet | Python | 20/20 | 20/20 | 2628 | +0% | 2628 | 2438 | 23.3 | 0.0 | 5.75 |
| sonnet | Python + style | 20/20 | 20/20 | 1357 | -48% | 1357 | 4378 | 84.8 | 0.0 | 5.53 |
| sonnet | Python + library + style | 20/20 | 20/20 | 972 | -63% | 972 | 18258 | 32.3 | 0.0 | 9.69 |
| sonnet | Rust | 20/20 | 20/20 | 5064 | +93% | 5064 | 2618 | 48.2 | 13.64 | 5.36 |
| sonnet | Rust + style | 20/20 | 20/20 | 3169 | +21% | 3169 | 4898 | 133.2 | 15.15 | 4.76 |
| opus | AIX | 20/20 | 20/20 | 923 | -69% | 923 | 31258 | 61.8 | 0.37 | 1.86 |
| opus | Python | 20/20 | 20/20 | 3002 | +0% | 3002 | 2438 | 64.3 | 0.0 | 5.37 |
| opus | Python + style | 20/20 | 20/20 | 1624 | -46% | 1624 | 4378 | 120.8 | 0.0 | 5.5 |
| opus | Python + library + style | 20/20 | 20/20 | 1038 | -65% | 1038 | 18258 | 52.8 | 0.0 | 9.41 |
| opus | Rust | 20/20 | 20/20 | 5787 | +93% | 5787 | 2618 | 87.4 | 12.29 | 6.48 |
| opus | Rust + style | 20/20 | 20/20 | 3427 | +14% | 3427 | 4898 | 156.7 | 11.48 | 6.44 |

## Independent suite (20 Rosetta Code tasks by a fixed rule)

| model | arm | first try | solved | code tokens, 1st attempt | vs Python | output tokens, all attempts | input tokens | model time, s | build, s | run, s |
|---|---|---|---|---|---|---|---|---|---|---|
| haiku | AIX | 19/20 | 20/20 | 2126 | -25% | 2508 | 34297 | 198.3 | 0.42 | 2.22 |
| haiku | Python | 20/20 | 20/20 | 2828 | +0% | 2828 | 3427 | 82.3 | 0.0 | 5.89 |
| haiku | Python + style | 20/20 | 20/20 | 1532 | -46% | 1532 | 5367 | 178.8 | 0.0 | 6.27 |
| haiku | Python + library + style | 20/20 | 20/20 | 1565 | -45% | 1565 | 19247 | 71.9 | 0.0 | 9.5 |
| haiku | Rust | 20/20 | 20/20 | 7607 | +169% | 7607 | 3607 | 177.4 | 10.82 | 6.36 |
| haiku | Rust + style | 20/20 | 20/20 | 4657 | +65% | 4657 | 5887 | 237.1 | 11.29 | 26.74 |
| sonnet | AIX | 20/20 | 20/20 | 1711 | -41% | 1711 | 32247 | 95.5 | 0.46 | 2.42 |
| sonnet | Python | 20/20 | 20/20 | 2920 | +0% | 2920 | 3427 | 37.5 | 0.0 | 5.9 |
| sonnet | Python + style | 20/20 | 20/20 | 1603 | -45% | 1603 | 5367 | 112.2 | 0.0 | 5.92 |
| sonnet | Python + library + style | 20/20 | 20/20 | 1466 | -50% | 1466 | 19247 | 46.1 | 0.0 | 9.01 |
| sonnet | Rust | 20/20 | 20/20 | 5762 | +97% | 5762 | 3607 | 69.3 | 15.3 | 4.72 |
| sonnet | Rust + style | 20/20 | 20/20 | 3320 | +14% | 3320 | 5887 | 172.8 | 14.92 | 4.86 |
| opus | AIX | 19/20 | 20/20 | 1747 | -43% | 1941 | 34169 | 140.8 | 0.43 | 2.3 |
| opus | Python | 20/20 | 20/20 | 3049 | +0% | 3049 | 3427 | 62.2 | 0.0 | 5.61 |
| opus | Python + style | 20/20 | 20/20 | 1687 | -45% | 1687 | 5367 | 114.0 | 0.0 | 5.68 |
| opus | Python + library + style | 20/20 | 20/20 | 1558 | -49% | 1558 | 19247 | 86.8 | 0.0 | 9.02 |
| opus | Rust | 20/20 | 20/20 | 9423 | +209% | 9423 | 3607 | 278.6 | 11.8 | 6.38 |
| opus | Rust + style | 20/20 | 20/20 | 4136 | +36% | 4136 | 5887 | 230.5 | 11.42 | 6.4 |

## All three suites together (80 tasks per model)

| model | arm | first try | solved | code tokens, 1st attempt | vs Python | vs best Python | model time, s |
|---|---|---|---|---|---|---|---|
| haiku | AIX | 78/80 | 80/80 | 4180 | -47% | +10% | 347.1 |
| haiku | Python | 80/80 | 80/80 | 7836 | +0% | +105% | 168.2 |
| haiku | Python + style | 80/80 | 80/80 | 4116 | -47% | +8% | 393.8 |
| haiku | Python + library + style | 80/80 | 80/80 | 3816 | -51% | +0% | 141.6 |
| haiku | Rust | 79/80 | 80/80 | 18047 | +130% | +373% | 321.9 |
| haiku | Rust + style | 78/80 | 80/80 | 12422 | +59% | +226% | 636.0 |
| sonnet | AIX | 77/80 | 80/80 | 3390 | -54% | -5% | 181.5 |
| sonnet | Python | 80/80 | 80/80 | 7315 | +0% | +106% | 79.0 |
| sonnet | Python + style | 79/80 | 80/80 | 3991 | -45% | +12% | 252.9 |
| sonnet | Python + library + style | 79/80 | 80/80 | 3550 | -51% | +0% | 92.7 |
| sonnet | Rust | 80/80 | 80/80 | 15552 | +113% | +338% | 161.9 |
| sonnet | Rust + style | 79/80 | 80/80 | 9624 | +32% | +171% | 408.1 |
| opus | AIX | 79/80 | 80/80 | 3476 | -58% | -8% | 252.6 |
| opus | Python | 80/80 | 80/80 | 8221 | +0% | +117% | 169.1 |
| opus | Python + style | 80/80 | 80/80 | 4452 | -46% | +18% | 300.4 |
| opus | Python + library + style | 80/80 | 80/80 | 3783 | -54% | +0% | 174.1 |
| opus | Rust | 80/80 | 80/80 | 20206 | +146% | +434% | 442.8 |
| opus | Rust + style | 80/80 | 80/80 | 11536 | +40% | +205% | 524.4 |

Build: rustc -O per program, `aix check` for AIX, none for Python. Run: all hidden tests of the solved programs, `aix run --jit` (includes AIX compile), the Rust executable, CPython 3.12 — process start included; the machine was under antivirus load, so compare within a row group, not across runs.
