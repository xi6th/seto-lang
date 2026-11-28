# Contributing

## Getting started

```text
cargo build            # builds setoc (compiler/) and seto (tools/seto/)
./x test               # compile and run every test program
./x all                # everything CI runs
./x help               # the other commands
```

You need a Rust toolchain, `as` and `ld` (GNU binutils), and Python 3 for the fuzzers. Programs are linked
statically with no libc, so no C compiler is needed.

## Where things live

| Folder | What | Written in |
|---|---|---|
| `compiler/` | the `setoc` compiler: front end, checks, x86-64 code generator, optimizer | Rust |
| `library/` | the language's own library: prelude and standard library | Seto |
| `runtime/` | what every program links with: the runtime in `core/*.seto`, hand-written assembly (`*.s`), and `rt.cpp`, the start-up glue for a libc link | Seto, assembly, a little C++ |
| `tools/seto/` | the package manager | Rust |
| `tools/fuzz/` | test generators and fuzzers | Python |
| `tests/` | `run-pass`, `compile-fail`, `run-fail`, `modules`, `pkg`, `runtime`, and the runner scripts | Seto and shell |

## Adding a language feature

1. Lexer and parser (`compiler/src/lexer.rs`, `parser.rs`). Every AST walker needs an arm for a new
   expression or statement: `modules.rs`, `codegen/generics.rs` and `codegen/closures.rs`.
2. Type and ownership checking, then code generation (`compiler/src/codegen.rs` and `codegen/`). After
   that come the assembly passes (`optimize.rs`, `regalloc.rs`); docs/COMPILER.md says how to add one.
3. Runtime support in `runtime/core/*.seto` (Seto with a low-level layer, see docs/RUNTIME.md), or Seto code in
   `library/` when it can be written in the language. New runtime code is not written in C++.
4. Tests in `tests/`: a `run-pass/<name>.seto` with its `.out`, plus a `compile-fail/` or `run-fail/`
   program with the expected message in its first line.
5. A section in `docs/TOUR.md`. Every `seto` fence there is compiled by `./x docs`.

## Rules

- Python syntax, not Python semantics. Compile to machine code; no VM and no garbage collector.
- Every test must be leak-free (`SETO_DEBUG_LEAKS=1`) and the suite must pass with the optimizer on and off.
- Clippy stays clean and tests/run.sh stays green (every program also runs in leak-check debug mode) before a change is merged.
