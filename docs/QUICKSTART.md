# Quick start: five minutes with Deem

Every command and program below was run with the release binary built from this repository (`deem 0.1`, Windows 11; output pasted as it appeared, only the temp file names shortened). Commands are written as `deem ...`; see step 1 for how to get that.

## 1. Get the binary

Release binaries are not published yet. For now, build from source. You need a stable Rust toolchain (`cargo`); `deem build` also needs `rustc` on `PATH` because it links the executable through it.

```bash
git clone https://github.com/Deemwell/deem deem && cd deem
cargo build --release          # about 4 minutes the first time
```

The binary is `target/release/deem` (`deem.exe` on Windows). Put that directory on `PATH` (bash: `export PATH="$PWD/target/release:$PATH"`; PowerShell: `$env:PATH += ";$PWD\target\release"`) or write the full path instead of `deem` below.

```
$ deem run examples/hello.deem
hello, world!
385
```

## 2. Hello world and reading input

```
$ deem run -e 'name=read() print("hello, {name}!")' <<< "Deem"
hello, Deem!
```

Three names are ready-made for the first input line: `line` (the text), `nums` (all integers in it) and `ws` (its words). `read()` reads one line at a time and returns `""` at the end of input.

```
$ echo "3 4 5" | deem run -e 'print(sum(nums))'
12
```

Windows note: PowerShell pipes add a byte-order mark to the first word. Use `<` redirection from a file (cmd, bash) or a file argument instead of `"text" | deem ...` in PowerShell.

## 3. A real program in three lines

Save as `words.deem`:

```
c=freq(ws)
t=top(c,2)
[[k,c[k]] @k:t]
```

`freq` counts, `top(m,k)` takes the `k` most frequent keys, `[e @k:t]` builds an array, and the value of the last statement is printed, one row per line.

```
$ echo "the cat and the hat and the bat" > in.txt
$ deem run words.deem < in.txt
the 3
and 2
```

## 4. Run, check, test, build

`deem run file.deem` runs a program (add `--jit` for native code on eligible functions, `--time` for timings).

`deem check` parses and type-checks without running:

```
$ deem check words.deem
ok: 104 function(s), 5 IR function instance(s), 28 tokens
```

`//>` lines are examples that double as tests. Save as `sq.deem`:

```
//> sq(3)==9 && sq(-2)==4
sq(x)=x*x
print(1..<11|:sq(_)|sum)
```

```
$ deem test sq.deem
examples: 1 passed, 0 failed
$ deem run sq.deem
385
```

`deem build` makes a standalone executable. It supports the numeric subset only (numbers, flat arrays, loops, recursion, math, `print`; no strings, maps or closures), so `words.deem` is rejected with a message naming what is not native. Save as `sumsq.deem`:

```
n=30
fib(n)=n<2?n:fib(n-1)+fib(n-2)
s=0 @i:1..n{s+=i*i}
print(s,fib(20))
```

```
$ deem build sumsq.deem -o sumsq.exe
wrote sumsq.exe (object 2544 bytes, codegen 1.7 ms, link 1236 ms, 3 native functions)
$ ./sumsq.exe
9455 6765
$ deem build sumsq.deem --llvm -o sumsq_llvm.exe        # through rustc -O; 9 of the 10 benchmark tasks build this way
wrote sumsq_llvm.exe (LLVM path: 56210 bytes of Rust, generation 0.2 ms, rustc 3180 ms, 3 native functions)
```

Larger programs to read: [`examples/showcase/`](../examples/showcase/) (8 programs with Python equivalents), [`examples/cookbook/`](../examples/cookbook/), [`docs/COOKBOOK.md`](COOKBOOK.md).

## 5. Errors that tell the model what to do: `check` and `fix`

Make a typo: `words.deem` with `c=frq(ws)` on line 1.

```
$ deem check words.deem
error[E0401]: unknown function `frq`
  --> words.deem:1:3
   | c=frq(ws)
   |   ^^^
   = hint: did you mean `freq`?
   = fix (apply with `deem fix`): replace with `freq`
   = try: write `freq(xs)`
```

The same as JSON, which is what you feed to a model or a tool (`repair` is the one-line fix in Deem syntax, `fix` is an edit the compiler can apply by itself):

```
$ deem check words.deem --json
{"ok":false,"errors":[{"code":"E0401","msg":"unknown function `frq`","file":"words.deem","line":1,"col":3,"offset":2,"hint":"did you mean `freq`?","fix":{"label":"replace with `freq`","line":1,"col":3,"end_line":1,"end_col":6,"replacement":"freq"},"repair":"write `freq(xs)`"}]}
```

`deem fix` applies machine-applicable fixes without any model call. Without `--write` it only shows the result:

```
$ deem fix words.deem --write
fixed 1:3 E0401 — replace with `freq`
$ deem check words.deem
ok: 104 function(s), 5 IR function instance(s), 28 tokens
```

Runtime errors carry a repair line too (exit code 2):

```
$ deem run rt.deem          # m=["a":1]  print(m["b"])
runtime error[R0102]: key "b" not found
   in main
   = try: read with a default: `m[k]??0` (or `??[]`, `??""`), or test first: `k in m?m[k]:0`
```

## 6. Give a model the language: `deem prompt`

A model has never seen Deem in training, so it needs the rules text (the "pack") in its system prompt. The compiler embeds it:

```
$ deem prompt > system.txt          # the full pack, 4831 bytes, 1692 tokens (o200k_base)
$ deem prompt --core | wc -c
907
$ deem prompt --cache-hint
Put this text first in the system prompt and keep it byte-identical between requests, with the task only in the user message, so the provider's prompt cache (cache_control on Anthropic, automatic prefix caching elsewhere) serves it at about 0.1x input price.
```

Use the full pack with prompt caching; without caching Deem is not cheaper per request ([`docs/USING_WITH_AI.md`](USING_WITH_AI.md), [`docs/COMPARISON.md`](COMPARISON.md)).

## 7. The repair loop

The loop is: model writes a program, `deem check --json`, `deem run`, and on any error the error text goes back to the model (the benchmarks allowed 3 attempts; [`benchmarks/results/final_run.md`](../benchmarks/results/final_run.md)). A complete skeleton in Python; replace `call_model` with your provider's API call (here a stub returns the typo from step 5 first and the corrected program second, so the script runs as is):

```python
import json, subprocess, tempfile

SYSTEM = subprocess.run(["deem", "prompt"], capture_output=True, text=True).stdout

def call_model(system, messages):
    # replace with an API call; `system` goes first and stays byte-identical (prompt cache)
    # stub for this demo: first a typo, then the fixed program
    return "c=frq(ws)\n[[k,c[k]] @k:top(c,2)]" if len(messages) == 1 else "c=freq(ws)\n[[k,c[k]] @k:top(c,2)]"

def solve(task, stdin, tries=3):
    messages = [{"role": "user", "content": task}]
    for _ in range(tries):
        code = call_model(SYSTEM, messages)
        path = tempfile.mktemp(suffix=".deem")
        open(path, "w").write(code)
        chk = json.loads(subprocess.run(["deem", "check", path, "--json"], capture_output=True, text=True).stdout)
        if chk["ok"]:
            run = subprocess.run(["deem", "run", path], input=stdin, capture_output=True, text=True)
            if run.returncode == 0:
                return code, run.stdout
            feedback = run.stderr
        else:
            feedback = json.dumps(chk["errors"])
        messages += [{"role": "assistant", "content": code}, {"role": "user", "content": "Fix it:\n" + feedback}]
    raise RuntimeError("no working program in %d tries" % tries)

code, out = solve("Print the 2 most frequent words of the input line.", "the cat and the hat and the bat\n")
print(out)
```

```
$ python loop.py
the 3
and 2
```

The first attempt fails `check` with E0401, the JSON error goes back, the second attempt passes. Error codes are listed in [`spec/errors.json`](../spec/errors.json); the repair lines per code are in [`docs/USING_WITH_AI.md`](USING_WITH_AI.md#the-repair-loop).

## Where next

* [`docs/USING_WITH_AI.md`](USING_WITH_AI.md): full pack against retrieval pack, cost per request.
* [`docs/AI_TOOLS.md`](AI_TOOLS.md): `outline`, `query`, `slice`, `patch`, holes `$` for agents.
* [`docs/LANGUAGE_SPEC.md`](LANGUAGE_SPEC.md): the language.
