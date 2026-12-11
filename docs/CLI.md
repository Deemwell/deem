# Command line and repository layout

Building Deem itself needs a stable Rust toolchain. Using a built `deem` does not: the Rust toolchain is optional and is needed only for maximum speed. `deem build` uses `rustc` (LLVM path) when it finds one (`PATH`, `~/.cargo/bin` or `DEEM_RUSTC`); otherwise it writes a self-contained Cranelift-JIT runner executable and prints a note. `deem build --llvm` requires `rustc`; `deem doctor` shows which backends are available.

```bash
cargo build --release
target/release/deem run examples/hello.deem
```

A program with an executable example (`//>` lines are documentation and test at once):

```
//> sq(3)==9 && sq(-2)==4
sq(x)=x*x
print(1..<11|:sq(_)|sum)
```

```bash
target/release/deem run square.deem       # prints 385
target/release/deem test square.deem      # checks the //> examples
cargo test --release                    # the whole test suite
```

| command | what it does |
|---|---|
| `deem run file.deem [-O0\|-O1\|-O2] [--jit] [--no-par] [--time]` | run: interpreter, optionally with the JIT |
| `deem run -e "print(1+2)"` | code from the command line |
| `deem check file.deem [--json]` | parse and type-check, structured errors |
| `deem test file\|dir` | run the `//>` examples |
| `deem format file.deem [--pretty] [--write]` | canonical compact or readable form |
| `deem build file.deem -o file.exe [--llvm]` | native executable; LLVM through `rustc -O` when available, else a Cranelift runner; `--llvm` requires `rustc` |
| `deem doctor` | which build backends are available (rustc, Cranelift, OS/arch) |
| `deem inspect file.deem --tokens\|--ast\|--types\|--ir\|--opt-ir\|--graph` | internal representations |
| `deem fix / patch / outline / query / slice / grep` | tools for AI agents ([docs/AI_TOOLS.md](AI_TOOLS.md)) |
| `deem synth file.deem --examples=ex.json` | fill `$` holes or repair a program from examples |

## Repository layout

```
compiler/   lexer, parser, AST, types, IR, lowering (SSA), optimizer passes, graph, binary format, lint
runtime/    values, IR interpreter, standard library, helpers for native code
backend/    Cranelift JIT and AOT
cli/        the `deem` binary; tests/programs.rs holds the end-to-end tests
std/        standard library modules written in Deem
spec/       prompt packs and grammars
tests/      programs/*.deem with expected output, errors/*.deem with expected error codes
benchmarks/ execution (B), generation (A), developer (C, with real LLMs)
examples/   example programs
```
