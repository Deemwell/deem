# Benchmark C — session ("agent") mode cost, Sonnet

The language description is sent once per session, followed by all tasks of the suite;
failed tasks are sent back once more with their errors (the same sessions as the batch
runs in `developer_*_sonnet_batch_*.json`). Tokens are counted with the o200k tokenizer
over the actual messages (`*_roundN.txt` prompts and `*_answerN.txt` answers).
Cost = input + 5 × output (an output token costs about five input tokens), no caching.
Every variant solved all tasks of its suite.

## Long suite (18 tasks)

| variant | input | output | cost |
|---|---|---|---|
| AIX, full description (925 tokens) | 4 358 | 2 776 | 18 238 |
| AIX, minimal description (390 tokens) | 3 255 | 3 115 | 18 830 |
| Python | 2 548 | 3 004 | 17 568 |
| Rust | 2 760 | 6 166 | 33 590 |

## Suite 40 (40 tasks)

| variant | input | output | cost |
|---|---|---|---|
| AIX, full description | 5 471 | 1 872 | 14 831 |
| AIX, minimal description | 4 401 | 1 760 | 13 201 |
| Python | 3 716 | 2 125 | 14 341 |
| Rust | 3 416 | 4 896 | 27 896 |

AIX (minimal description) is 8% cheaper than Python on suite 40 and 4-7% more expensive
on the long suite; it is 45-53% cheaper than Rust on both. One model, one run per variant:
differences of a few percent are within run-to-run variation.
