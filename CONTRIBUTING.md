# Contributing

## Getting started

```text
./x build              # builds setoc (compiler/) and seto (tools/seto/)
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
| `runtime/` | what every program links with: the runtime in `core/*.seto`, hand-written assembly (`*.s`) | Seto and assembly |
| `tools/seto/` | the package manager | Rust |
| `tools/fuzz/` | random-program fuzzers for the optimizer and the IR back end | Python |
| `tools/testgen/` | generators of the committed test programs (expected output from an independent oracle) | Python |
| `tools/tables/` | generators of the runtime's constant tables (libm, strtod, strerror) | Python |
| `tools/accuracy/` | comparisons against exact values and glibc (libm, float formatting and parsing) | Python |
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
5. A chapter or section in the book (`book/src/`). Every `seto` fence there is compiled by `./x docs`.

## Rules

- Python syntax, not Python semantics. Compile to machine code; no VM and no garbage collector.
- Every test must be leak-free (`SETO_DEBUG_LEAKS=1`) and the suite must pass with the optimizer on and off.
- Clippy stays clean and tests/run.sh stays green (every program also runs in leak-check debug mode) before a change is merged.

## Repository layout

The layout follows the big language repos (Rust, Go, Zig): the compiler, the standard library written in
the language, and the native runtime each get their own top-level folder.

```text
compiler/            the setoc crate
  src/lexer.rs, parser.rs   Python-style front end
  src/modules.rs            imports and packages: loads, renames and merges modules
  src/codegen.rs            type checking, ownership checking, x86-64 code generation
  src/codegen/              numbers, classes/enums/match, generics, closures, tuples, f-strings,
                            concurrency, standard library, dict
  src/optimize.rs           peephole optimizer over the generated assembly (--no-opt disables it)
  src/ir/                   typed three-address IR and back end for i64/bool/f64 functions and top-level loops:
                            lower, opt, alloc (linear scan), emit
  src/lir.rs                the instruction stream in structured form (operands, memory locations, functions)
  src/regalloc.rs           register promotion: hot locals live in rbx, r12-r15 instead of memory
library/             the language's own library, written in Seto
  core/prelude.seto         Option, Result, Task, Channel, ...
  std/stdlib.seto           assert, string and list helpers on top of the runtime
runtime/             what every program links with
  core/*.seto               the runtime written in Seto: allocator, process, objects, strings, lists, dicts, numbers, I/O, tasks
  *.s                       hand-written assembly: `_start`, `rt_clone`, the SSE2 memory routines, list fast paths, and the
                            hot routines of the allocator, strings, dicts and sorting (each with a Seto reference and a
                            differential test in tests/runtime/asm_*.seto; see docs/RUNTIME.md)
tools/
  seto/                     the seto package manager (toml, semver, resolver, lock file, registry)
  fuzz/  testgen/           fuzzers (optimizer, IR, ownership) and generators of the committed tests
  tables/  accuracy/        generators of the runtime's constant tables; libm and float checks against glibc
tests/
  run-pass/                 compile, run, diff the output and check for leaks
  compile-fail/             must be rejected with the expected message
  run-fail/                 must compile and then fail at run time with the expected message
  modules/  pkg/            module/package tests and the package-manager integration tests
  runtime/                  tests of the low-level layer and the runtime, linked without libc
  run.sh check_docs.sh run_modes.sh
book/                the book (mdBook, chapters ch01-.. ch11-..): the language guide, built to a website
editors/vscode/      the VS Code extension (highlighting, snippets, squiggles, Run) and its .vsix
docs/                INSTALL.md, PACKAGES.md (the package manager), RUNTIME.md (the runtime), COMPILER.md (the compiler's stages and passes)
examples/            small programs to read and run
bench/               benchmarks against C and Python (bench/RESULTS.md)
x                    one entry point: ./x build | test | modes | docs | bench | fuzz | all
```

## Tests

```sh
tests/run.sh          # compiles and runs every program in tests/, checking output and leaks
tests/check_docs.sh   # the examples in the documentation
tests/pkg/run.sh      # the package manager (fake setoc for most checks, the real one when it supports packages)
./x unit              # unit tests: optimizer, toml, semver, resolver, lock file, registry index, sha256
```

`tools/testgen/gen_numeric.py` and `tools/testgen/gen_match.py` generate large test programs whose expected output
comes from equivalent Rust (run with `rustc`); the generated files are committed, so running the suite
does not need Rust beyond building the compiler.

## Making a release

1. Bump `version` in `compiler/Cargo.toml` and `tools/seto/Cargo.toml`, and write the CHANGELOG entry.
2. `tools/release/package.sh` builds the tarball locally (static musl binaries, the VS Code extension, a
   checksum) in `dist/`, so you can try it before tagging.
3. Push a tag: `git tag v0.1.0 && git push origin v0.1.0`. The `release` workflow builds the tarball again,
   smoke-tests it, and publishes it, with `get.sh`, as a GitHub release.

## Publishing the documentation

The book is rendered by the Next.js app in `site/` (see site/README.md) and published from a separate GitLab repository, https://gitlab.com/officialmexaly/seto-docs, by GitLab
Pages. After changing `book/`, `docs/` or `site/`, copy them over and push:

```sh
git clone https://gitlab.com/officialmexaly/seto-docs.git ../seto-docs     # once
tools/release/sync-docs.sh ../seto-docs --push
```

The site is at https://seto-docs-e56287.gitlab.io/ and rebuilds on every push.
