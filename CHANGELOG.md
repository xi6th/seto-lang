# Changelog

## Unreleased

- Package manager `seto`: `seto.toml` and `seto.lock`, semver resolution, path, git and registry
  dependencies, `publish`, `install`. See docs/PACKAGES.md.
- Module system: `--package NAME=DIR`, dotted imports, unique module names per package.
- `assert` and `assert_eq` in the standard library.
- The runtime is being moved from C++ to Seto (docs/RUNTIME.md): a low-level layer for runtime sources
  (`ptr`, loads and stores, `syscall`, atomics, SSE helpers, `@export`/`@extern`, `setoc --runtime`),
  and a first set of services written in Seto and compiled by `setoc` itself: allocator, process, fatal
  errors, leak report, string allocation, printing. `setoc --no-libc` links with `ld` alone (so far only
  runtime-mode programs); `rt_clone` starts threads without pthreads.
- Numbers moved from C++ to Seto (docs/RUNTIME.md, *Numbers*): float printing (exact shortest digits,
  Rust's `{:?}` layout), correctly rounded float and integer parsing, the f-string formatter, `{:.Nf}`
  and `{:e}` with exact rounding, the float remainder, integer power, gcd, random numbers and the clock,
  and a libm (sin cos tan asin acos atan atan2 exp log log2 log10 pow hypot) in double-double arithmetic
  that returns the correctly rounded result. `runtime/fmt.cpp` is gone. Float printing is 3x faster,
  parsing as fast as before, math calls about 90x slower than glibc. `int("   ")` and `float("   ")` now
  stop with an error instead of returning 0. Powers of two now print with Rust's (shorter) digits.
- Repository layout reorganized into `compiler/`, `library/`, `runtime/`, `tools/` and `tests/`, with
  a `./x` entry script.

## 0.1.0

First version: numbers, ownership and moves, classes, enums and match, generics, traits, closures,
concurrency, standard library, modules, optimizer.
