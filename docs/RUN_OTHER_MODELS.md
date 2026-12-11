# Running Benchmark C on other models (GPT, Gemini, any OpenAI-compatible API)

The harness `benchmarks/developer/llm_bench.py` talks to any OpenAI-compatible chat endpoint.
API keys are read from the environment and are never written to files or results.
Run these commands yourself in a terminal from the repository root.

## Settings shared by all runs

- Deem prompt: `spec/prompt_step9.txt` (the current one); Python and Rust get the standard prompts.
- Suites: `40` (simple), `long` (18 longer tasks), `fresh` (20 held-out tasks).
- `--max-usd` stops the run before the estimated cost exceeds the limit (estimate uses
  `--usd-per-mtok IN,OUT`, default 5,20 USD per million tokens — deliberately high).
- `--certainty` records how sure the model was of each token (only if the API returns logprobs).
- Results: `benchmarks/results/developer_<suite>_<model>_<tag>.json` and `.md`.

## OpenAI (GPT)

PowerShell:

    $env:DEEM_LLM_KEY = "sk-..."      # your key, only for this terminal session
    py -3.12 benchmarks/developer/llm_bench.py --base https://api.openai.com/v1 --model gpt-4o --suite fresh --langs deem,python,rust --pack spec/prompt_step9.txt --tag step9 --max-usd 3
    py -3.12 benchmarks/developer/llm_bench.py --base https://api.openai.com/v1 --model gpt-4o --suite 40 --langs deem,python,rust --pack spec/prompt_step9.txt --tag step9 --max-usd 3
    Remove-Item Env:DEEM_LLM_KEY

## Google (Gemini, OpenAI-compatible endpoint)

    $env:DEEM_LLM_KEY = "AIza..."
    py -3.12 benchmarks/developer/llm_bench.py --base https://generativelanguage.googleapis.com/v1beta/openai --model gemini-2.5-flash --suite fresh --langs deem,python,rust --pack spec/prompt_step9.txt --tag step9 --max-usd 3
    Remove-Item Env:DEEM_LLM_KEY

## Local models (llama.cpp on the GPU)

    # LM Studio's bundled llama.cpp server; without --device CUDA0 it may silently run on the CPU
    llama-server.exe -m <model.gguf> --port 1234 --device CUDA0 -ngl 99 -c 16384 -np 1 --alias qwen2.5-coder-7b-instruct
    py -3.12 benchmarks/developer/llm_bench.py --suite fresh --langs deem,python,rust --model qwen2.5-coder-7b-instruct --pack spec/prompt_step9.txt --certainty --tag step9

## What to send back

Only the result files in `benchmarks/results/` (they contain no keys). After you run the
commands, tell me and I will add the numbers to the comparison.
