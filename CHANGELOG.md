# Changelog

## Unreleased

- `seto` uses every core: `seto fetch` (and every command that fetches) downloads, verifies and unpacks packages
  on several threads, `seto test` compiles and runs the tests in parallel with their output shown in test
  order, and `seto build`/`check` compile the library and the program of a package at the same time.
  `-j n` / `--jobs n` and `SETO_JOBS` set the number of jobs (default one per CPU; `-j1` is sequential). The
  results are the same for every job count; a failure stops new work and the first failing item in order is
  reported. Measured on 12 cores: `seto fetch` of 30 registry packages 416 -> 70 ms (5.9x), `seto test` of 40
  programs 1019 -> 189 ms (5.4x), `seto build` of a library and a program 47 -> 28 ms (1.7x)
  (`tests/pkg/bench_parallel.sh`). The scheduler is `tools/seto/src/sched.rs`, with unit tests. New tests:
  `tests/pkg/run.sh` (parallel cases with a counting fake compiler, 30 registry dependencies) and
  `tests/cold_cache.sh` (many `setoc` processes starting at once on a cold runtime cache; the existing
  copy-then-rename publication of the cache holds up, so the compiler is unchanged).
- Data parallelism. A worker pool in the runtime (one thread per CPU the process may use, created on first use,
  `SETO_THREADS=n` to choose, `1` for none) and, on it:
  `for i in parallel(range(n)):` and `for x in parallel(xs):`, which the compiler accepts only when the iterations
  cannot depend on each other (no assignment to outer variables, stores only as `out[i] = ...`, no mutating calls
  on outer values, no callee that assigns a global, no function values, lambdas, `return`, `break` or nested
  parallel loops; see `compiler/src/codegen/parcheck.rs`); `par_sum(xs)` for integer and float lists,
  `xs.par_sort()`, `par_threads()`; and `sort()`, `sorted()` and `sum()` switch to parallel versions on big lists
  (20000 and 65536 items) with the same results (stable sort, the integer sum falls back to the sequential loop
  whenever an overflow could be involved). Only the first thread that stops the program with an error prints its
  message. Tests: `tests/par` (run at 1, 2, 4, 7 and all threads by `tests/run_par.sh`, `./x par`),
  `tools/fuzz/fuzz_par.py`, 30 compile-fail and 10 run-fail programs, `tests/runtime/par_pool.seto` and
  `par_sort.seto`; benchmarks in `bench/parallel`.
- Memory safety of the concurrency handles: `Channel`, `Atomic` and `Task` no longer take a raw integer handle.
  The constructors' handle parameter and the handle field are private to the prelude (names starting with
  `__` can be used only by the file that defines them, which also makes `self.__x` fields private in
  programs), the `__chan_*`, `__atomic_*`, `__task_join`, `__to_word`, `__from_word` and `__is_heap`
  intrinsics are rejected outside the library, and the runtime tags every channel and atomic and checks the tag
  on each operation. `Atomic(0, 4096)` and `Channel[i64](0, 12345)` used to segfault.
- `spawn` rejects a function that reads or assigns a global variable, directly or through the functions and
  methods it can reach (a global assigned once, at the top level, from a literal is a constant and stays
  allowed). A thread reading a global that main replaced could use freed memory.
- The allocator rejects negative and overflowing sizes (`rt_calloc` count * size, `rt_realloc`, huge blocks)
  with a message instead of wrapping around.
- Hot runtime routines in assembly, each with its Seto version kept as the reference and a differential test:
  `rt_alloc` / `rt_free` / `rt_drop` fast paths and a leak counter that is a plain add until a second thread exists
  (`alloc.s`), string construction, equality, `str(int)` and the f-string join (`str.s`), integer to decimal, `split()`
  and substring search (`text.s`), buffer appends (`buf.s`), dict hashing and lookup (`dict.s`) and a radix sort of
  integer lists (`sort.s`). `str(i)` 7x, integer `list.sort()` 8x, objects 3x, string concatenation 2.5x, `split` + `join`
  2.8x, dict lookups 1.7 to 2x (`bench/RESULTS.md`). New: `bench/micro` (runtime microbenchmarks with an A/B runner),
  `tools/accuracy/sample_profile.py` (sampling profiler), `tests/runtime/run_one.sh`, `tests/runtime/asm_*.seto`.
  Behaviour change: strings hash with a new function (dict iteration order is insertion order, so nothing visible).
- IR back end, speed: functions that own lists (`xs: list[T] = []`, append, index, `for v in xs`) and top-level
  loops over lists compile through the IR; loop versioning proves a counted loop's bounds checks and index
  overflow checks once at entry and strength-reduces its index registers (matmul 5.7x -> 1.4x of g++ -O2);
  slow-path list calls no longer force values out of registers; each loop is promoted once (a function with
  several list loops used to starve all but the first); unit counters, `x % 2^k` bit tests, CSE across
  blocks, float constants in registers, tail duplication in loops, loop alignment. `tools/fuzz/fuzz_bce.py`
  fuzzes the versioning. `tests/check_docs.sh` runs the examples with no stdin.
- Fixes: `try_()` inside a `for`/`while` loop no longer leaks the empty `Ok`/`Some` shell once per iteration;
  `.clone()` of a function value copies it like an object (it copied the pointer and freed it twice);
  `match move(x):` records the move at compile time, so a later use of `x` is a compile error (it was a run-time
  stop); `n += 1` / `n = n + 1` in a function where `n` is only a global is a compile error that asks for
  `global n` (it silently changed a new local); calling a `@staticmethod` on an instance says to call it on the class.
- Prebuilt releases: `tools/release/package.sh` builds static (musl) `seto` and `setoc`; the `release` workflow
  publishes them on a `v*` tag; `get.sh` installs the latest release without Rust.
- IR back end: value-range analysis (overflow checks and comparisons proved away), memory promotion in loops,
  borrowed heap values (class fields, enum `match`, list index and append, methods), strength reduction,
  unsigned magic division, divisibility tests, copy coalescing, load hoisting, cold-block layout and deeper
  self-unrolling. Seto now beats `gcc -O2` on five of the eight benchmarks (bench/RESULTS.md).
  `tools/fuzz/fuzz_heap.py` fuzzes the heap paths; `bench/run.sh` is a pinned, interleaved harness.
- `install.sh` installs the VS Code extension too (`--no-editor` skips it); `editors/vscode/build-vsix.py`
  builds the `.vsix` without npm.
- One command: `seto prog.seto` compiles and runs a file, `seto build|check|asm prog.seto` do the rest, and the
  package commands are unchanged. `./install.sh` builds and installs `seto` with `setoc` next to it.
- VS Code extension in `editors/vscode`; the README now describes the language and the build/layout notes
  moved to `docs/INSTALL.md` and `CONTRIBUTING.md`.
- libm fast paths: exp, log, log2, log10, pow, sin, cos, tan, atan, atan2, asin and acos first try a short
  table-driven computation in plain doubles and use it when Ziv's rounding test proves it is the correctly
  rounded result (otherwise the double-double code runs as before), so no output changes; 4 to 15 times
  faster (exp 894 to 60 ns, sin 664 to 144 ns, pow 1.7 us to 257 ns). `pow(x, 2)`, `pow(x, 1)`, `pow(x, -1)` and
  `pow(x, 0.5)` are one rounded operation; hypot no longer allocates. `atan(x)` is no longer `x` for
  1.3e-8 < |x| < 2^-26 (it was off by one ulp there). `tools/accuracy/math_fast_err.py` measures the error of the
  fast paths against their claims, `math_diff.py` can compare with an older runtime (`SETOC_REF`),
  `bench/runtime/math_each.seto` times each function.
- **The runtime is machine code now.** Everything the C++ runtime did is written in Seto (`runtime/core/*.seto`,
  compiled by `setoc` itself) plus four small hand-written assembly files; programs are linked statically by
  `ld` with no libc, no C++ and no `g++`. AddressSanitizer is gone with libc: the allocator's block tags,
  debug-mode poisoning and the leak counter replace it.
- The assembler now pads branches (`-mbranches-within-32B-boundaries`, when `as` supports it; `SETOC_AS_PAD=0`
  opts out): a hot loop no longer runs 3x slower because a jump crosses a 32-byte boundary (Intel JCC erratum).
- IR back end for integer code (`compiler/src/ir/`): a function made only of `i64` and `bool` values, loops,
  branches and calls goes through a typed three-address IR, IR optimizations, a linear-scan register
  allocator and its own x86-64 emitter instead of the stack machine. Same traps and messages; everything
  else is unchanged. `SETOC_IR=0` turns it off, `tools/fuzz/fuzz_ir.py` compares the two.
- The IR back end grew: `f64` values (SSE registers, NaN-correct comparisons and branches, conversions),
  top-level `for`/`while` loops of `main` compiled as functions of their own with their variables in
  registers, inlining of small functions and a twice-unrolled self call, local CSE, loop rotation, loop-invariant
  code motion, block layout and shrink-wrapping of the callee-saved registers. `float_math` 2x and `fib` 1.9x
  faster (bench/RESULTS.md); `fuzz_ir.py` now covers all of it.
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
- Concurrency runtime (`runtime/core/conc.seto`) written in Seto on `clone`, futexes and `mmap`: tasks with
  guarded 8 MiB stacks, channels, atomics, `sleep_ms`; the C++ `conc.cpp` is gone. New concurrency stress
  tests and `./x stress`.
- Input and output in Seto too (`runtime/core/io.seto`, `net.seto`): standard input by lines, whole files with
  glibc's error texts, the environment, `args()`, the print pieces, and `tcp_open` with a resolver of our own
  (address literals, `/etc/hosts`, DNS over UDP with a TCP fallback, CNAME chains, search domains) on raw
  sockets. The C++ versions are gone. Tests start a local fake DNS and TCP server (`tests/net/server.py`);
  programs can have a `NAME.in` (stdin) and `NAME.args` next to them. `SETO_HOSTS` and `SETO_RESOLV_CONF`
  are test hooks for the resolver.
- Numbers moved from C++ to Seto (docs/RUNTIME.md, *Numbers*): float printing (exact shortest digits,
  Rust's `{:?}` layout), correctly rounded float and integer parsing, the f-string formatter, `{:.Nf}`
  and `{:e}` with exact rounding, the float remainder, integer power, gcd, random numbers and the clock,
  and a libm (sin cos tan asin acos atan atan2 exp log log2 log10 pow hypot) in double-double arithmetic
  that returns the correctly rounded result. `runtime/fmt.cpp` is gone. Float printing is 3x faster,
  parsing as fast as before, math calls about 90x slower than glibc. `int("   ")` and `float("   ")` now
  stop with an error instead of returning 0. Powers of two now print with Rust's (shorter) digits.
- Objects and containers are Seto now: strings, lists, tuples, class instances, enum variants and dicts
  (alloc, drop, clone, equality, repr, printing), the string and list methods of the standard library
  (stable merge sort), and a growable byte buffer (`core/buf.seto`) that replaces `std::string`.
  `stdlib_rt.cpp` and `dict_rt.cpp` are gone and `rt.cpp` is down to the 25 lines of start-up glue for a
  program linked with libc (the leak hook and argv).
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
