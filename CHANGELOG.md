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
- Objects and containers are Seto now: strings, lists, tuples, class instances, enum variants and dicts
  (alloc, drop, clone, equality, repr, printing), the string and list methods of the standard library
  (stable merge sort), and a growable byte buffer (`core/buf.seto`) that replaces `std::string`.
  `dict_rt.cpp` is gone and `rt.cpp` / `stdlib_rt.cpp` shrank to float formatting, parsing, math, I/O
  and TCP. `SETO_LD_FLAGS` passes extra flags to `ld` for `--no-libc` links.
- The memory intrinsics (`memcpy`, `memmove`, `memset`, `memcmp`, `memchr`) call SSE2 routines in
  `runtime/mem.s` instead of `rep movsb` / `repe cmpsb` / `repne scasb`; `loadN` / `storeN` fold
  `base + const + index * scale` into the addressing mode; `runtime/fast.s` has the fast paths of
  `rt_list_get`, `rt_list_append` and the length functions.
- Dropping a deeply nested structure no longer overflows the stack: below 512 levels `rt_drop` recurses,
  beyond that it parks subtrees on a heap worklist (a chain of millions of objects now drops fine).
- Repository layout reorganized into `compiler/`, `library/`, `runtime/`, `tools/` and `tests/`, with
  a `./x` entry script.

## 0.1.0

First version: numbers, ownership and moves, classes, enums and match, generics, traits, closures,
concurrency, standard library, modules, optimizer.
