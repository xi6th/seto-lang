# Changelog

## Unreleased

- Register promotion (`compiler/src/regalloc.rs`, on the new low-level IR `compiler/src/lir.rs`): the hottest
  locals and the top-level variables only `main` uses live in callee-saved registers instead of memory;
  write-only locals lose their stores; `--emit-ir` shows the decisions. `cvtsi2sd` is preceded by `pxor`
  to break a false dependency (`float_math` 4.5x faster). docs/COMPILER.md describes every stage.
- Package manager `seto`: `seto.toml` and `seto.lock`, semver resolution, path, git and registry
  dependencies, `publish`, `install`. See docs/PACKAGES.md.
- Module system: `--package NAME=DIR`, dotted imports, unique module names per package.
- `assert` and `assert_eq` in the standard library.
- The runtime is being moved from C++ to Seto (docs/RUNTIME.md): a low-level layer for runtime sources
  (`ptr`, loads and stores, `syscall`, atomics, SSE helpers, `@export`/`@extern`, `setoc --runtime`),
  and a first set of services written in Seto and compiled by `setoc` itself: allocator, process, fatal
  errors, leak report, string allocation, printing. `setoc --no-libc` links with `ld` alone (so far only
  runtime-mode programs); `rt_clone` starts threads without pthreads.
- Repository layout reorganized into `compiler/`, `library/`, `runtime/`, `tools/` and `tests/`, with
  a `./x` entry script.

## 0.1.0

First version: numbers, ownership and moves, classes, enums and match, generics, traits, closures,
concurrency, standard library, modules, optimizer.
