# Benchmark results

## Runtime routines in assembly

`bench/micro/run.py --vs OLD_SETOC` builds each runtime microbenchmark (`bench/micro/*.seto`) with this compiler and
with an older one, alternates their runs pinned to one core, and reports the minimum CPU time of 11 runs. "Before"
is the compiler at `2460964`, before any of the routines in `docs/RUNTIME.md` ("Hand-written assembly") existed.
The checksum each program prints must be identical.

| benchmark | what it does | before (s) | after (s) | speedup |
|---|---|---:|---:|---:|
| alloc_strings | `str(i)` 3M times | 0.323 | 0.043 | **7.46x** |
| list_sort | sort 1M integers | 0.147 | 0.019 | **7.59x** |
| int_to_text | 2M f-strings with two integers | 0.500 | 0.093 | **5.40x** |
| alloc_objects | create and drop 8M two-field instances | 0.290 | 0.098 | **2.96x** |
| str_split_join | `split()` and `"-".join` of a 20-word line, 300k times | 0.455 | 0.164 | **2.78x** |
| str_concat | five-piece string concatenation, 2M times | 0.250 | 0.102 | **2.45x** |
| str_find_long | `find` in a 5.7 KB text, 60k times | 0.074 | 0.034 | **2.20x** |
| dict_str | 2M lookups of 100k string keys | 0.142 | 0.071 | **1.99x** |
| mem_sizes | copy 8 B to 64 KB with slices | 0.036 | 0.019 | **1.88x** |
| dict_int | 3M lookups in a 1M-entry dict | 0.346 | 0.199 | **1.74x** |
| str_find | `find` in a 100-byte text, 3M times | 0.063 | 0.044 | **1.44x** |
| str_eq_sizes | string equality at 4, 12, 24, 100 and 1000 bytes | 0.293 | 0.211 | **1.39x** |
| str_cmp | 300k x 1000 x 28 string comparisons | 0.098 | 0.084 | 1.16x |
| float_to_text | 500k f-strings of a float | 1.229 | 1.191 | 1.03x |

Where the time went (from `tools/accuracy/sample_profile.py`, a ptrace sampling profiler): `str(i)` spent 59% in
the digit loop (a 64-bit `div` per digit); every object paid two locked adds on the leak counter; `split()` called a
function per byte; the integer sort spent 98% in the merge sort's indirect comparison calls. `float_to_text` is
unchanged on purpose: 80% of its time is the bignum arithmetic of the exact shortest-digits algorithm, which needs a
different algorithm (Ryu or Grisu with a bignum fallback), not assembly. The compiled-code benchmarks below
(`class_calls`, `list_ops`, `string_build`, `match_heavy`) did not change: they spend their time in generated loops
(or, for `string_build`, in `rt_mem_copy`, which was already assembly).
## Four languages (bench/compare)

`python3 bench/compare/run.py -n 11`: the same five programs in Seto, C++ (`g++ -O2`), Rust (`rustc -O`) and
Python, CPU seconds (user + system), pinned to one CPU, best of 11. Seto's default build checks integer overflow
and every list index; C++ and Rust do not.

| workload | seto | seto `--release` | C++ | Rust | Python | seto / C++ |
|---|---:|---:|---:|---:|---:|---:|
| fib(38) | 0.070 | 0.072 | 0.066 | 0.098 | 4.763 | 1.06 |
| sieve (10M) | 0.138 | 0.132 | 0.138 | 0.140 | 3.184 | 1.00 |
| collatz (300k) | 0.051 | 0.060 | 0.048 | 0.027 | 4.418 | 1.06 |
| mandelbrot (600x600) | 0.060 | 0.059 | 0.062 | 0.058 | 5.829 | **0.97** |
| matmul (250^3) | 0.016 | 0.015 | 0.011 | 0.010 | 2.717 | 1.48 |

Before these passes `sieve` was 1.46x and `matmul` 5.7x of g++. Seto is now ahead of g++ only on `mandelbrot`; the rest is
within 6% except `matmul`, whose inner loop does two checked adds and a checked multiply per element (g++ has no checks
and keeps `n` as the constant 250).

## The older suite (bench/run.sh)

Pinned, interleaved, CPU seconds; `c` is `gcc -O2`, `c_chk` is the same C with overflow-checked arithmetic.

| benchmark | seto | c | seto / c | seto / c_chk |
|---|---:|---:|---:|---:|
| class_calls | 0.025 | 0.061 | 0.41 | 0.40 |
| fib | 0.045 | 0.047 | 0.96 | 0.52 |
| float_math | 0.046 | 0.046 | 1.00 | 0.99 |
| list_ops | 0.018 | 0.016 | 1.10 | 1.03 |
| loop_sum | 0.081 | 0.100 | 0.81 | 0.77 |
| match_heavy | 0.013 | 0.034 | 0.39 | 0.45 |
| nested | 0.014 | 0.011 | 1.24 | 0.75 |
| string_build | 0.030 | 0.036 | 0.83 | 0.83 |

Still slower than plain C: `list_ops` (the append loop pays a capacity check per element) and `nested` (the same
seven instructions per iteration as gcc's loop, 20% slower for a reason not yet found).

## Current standing against C

`bench/run.sh`: pinned to one CPU, 15 interleaved runs, minimum (median) CPU seconds. `seto` is the default
(overflow-checked) build, `seto_rel` is `--release`, `c` is `gcc -O2`, and `c_chk` is the same C with
overflow-checked arithmetic (`__builtin_*_overflow`), the fair comparison for a checked Seto build.
`seto/c` below 1.00 means Seto is faster.

| benchmark | seto | seto_rel | c | c_chk | seto/c | seto/c_chk |
|---|---:|---:|---:|---:|---:|---:|
| class_calls | 0.025 | 0.022 | 0.062 | 0.063 | 0.41 | 0.40 |
| fib | 0.045 | 0.046 | 0.047 | 0.088 | 0.96 | 0.51 |
| float_math | 0.047 | 0.047 | 0.046 | 0.046 | 1.01 | 1.01 |
| list_ops | 0.012 | 0.012 | 0.010 | 0.011 | 1.13 | 1.04 |
| loop_sum | 0.083 | 0.083 | 0.102 | 0.106 | 0.82 | 0.78 |
| match_heavy | 0.023 | 0.023 | 0.035 | 0.031 | 0.65 | 0.73 |
| nested | 0.013 | 0.013 | 0.011 | 0.018 | 1.19 | 0.73 |
| string_build | 0.031 | 0.031 | 0.036 | 0.036 | 0.84 | 0.85 |

Seto is faster than plain `gcc -O2` on five of the eight, level on `float_math`, and slower on `list_ops`
(1.13x) and `nested` (1.19x). Against C with the same overflow checks it is faster or level on all eight.
The earlier tables below are from before the IR back end and are kept for the history.

Machine: Intel Core i7-10750H @ 2.60 GHz (12 threads), Linux 6.12, gcc `-O2`, Python 3.
Date: 2026-11-27. Times are the best of 3 runs, in seconds. `bench/run.sh [--no-opt]` reproduces them.
The Python column runs a smaller input and is scaled up, so it is only a rough comparison.

## Data parallelism (bench/parallel)

`bench/parallel/run.sh`: each program with `SETO_THREADS=1` (everything sequential, no thread created) and with
all 12 hardware threads of the i7-10750H (6 cores), best of 3 wall-clock seconds. The answers are identical.

| program | what it does | 1 thread | 12 threads | speedup |
|---|---|---:|---:|---:|
| mandelbrot | 1200 x 1200 points, 300 iterations, one row per iteration of a `parallel` loop | 0.895 | 0.118 | 7.6x |
| map | `out[i] = f(xs[i])` over 4 million floats (sqrt, sin, cos, log), a `parallel` loop | 1.561 | 0.275 | 5.7x |
| sort | `xs.sort()` of 5 million integers (the automatic parallel sort) | 0.813 | 0.175 | 4.6x |
| sum | `sum(xs)` of 20 million integers, ten times (the automatic parallel sum) | 0.477 | 0.122 | 3.9x |

The thresholds at which `sort()` and `sum()` leave one thread were chosen from measurements of the time per
call (microseconds, 1 thread / 12 threads): sorting 8000 integers 715 / 281, 16000 1585 / 1414, 32000 3319 /
1659, 64000 7170 / 2297, 256000 32583 / 7416, so `PAR_SORT_MIN` is 20000; `par_sum` of 20000 integers 32 / 37,
50000 82 / 61, 100000 169 / 32, 800000 1352 / 274, so `PAR_SUM_MIN` is 65536. The sum is memory-bound, which is
why it scales less than the sort.

## Before and after the peephole optimizer

Two back-to-back runs of the same build (`--no-opt` is the original code generator output):

| benchmark | what it does | `--no-opt` | optimized | speedup | C -O2 |
|---|---|---:|---:|---:|---:|
| loop_sum | 100M iterations of `total += i % 7 * 3 + 1` | 1.008 | 0.186 | **5.4x** | 0.096 |
| nested | 25M iterations of a doubly nested loop with `%` and `if` | 0.220 | 0.045 | **4.9x** | 0.010 |
| class_calls | 30M method calls that mutate a field | 0.320 | 0.094 | **3.4x** | 0.062 |
| match_heavy | 20M calls of a function that matches on an enum | 0.248 | 0.112 | **2.2x** | 0.033 |
| fib | `fib(37)`, recursion | 0.264 | 0.149 | **1.8x** | 0.045 |
| float_math | 50M iterations of f64 multiply, divide, add | 0.524 | 0.449 | 1.2x | 0.047 |
| list_ops | 5M appends and 5M index reads | 0.038 | 0.036 | 1.1x | 0.016 |
| string_build | 40k `s += "ab"` (memcpy-bound) | 0.037 | 0.038 | 1.0x | 0.036 |

A later pair of runs on a busier machine (other builds were running) agrees in shape:
loop_sum 1.230 to 0.336 (3.7x), nested 0.295 to 0.049 (6.0x), class_calls 0.375 to 0.117 (3.2x),
match_heavy 0.312 to 0.119 (2.6x), fib 0.299 to 0.187 (1.6x), float_math 0.615 to 0.522 (1.2x).

Remaining gaps to C are the stack-machine design (values flow through rax, locals and globals live in
memory, arguments are pushed then popped into registers) and calls into the C++ runtime for lists.
`float_math` is mostly bound by the latency of `divsd` and the loop-carried memory dependency of the
global accumulator; closing the gap needs register allocation, not peepholes.

## Register promotion (compiler/src/regalloc.rs)

The peephole optimizer above still leaves locals and top-level variables in memory. Register promotion
keeps the hottest ones in `rbx`, `r12`..`r15` (see docs/COMPILER.md), deletes write-only locals, and
folds the `mov rax, ...` chains that leaves behind. `cvtsi2sd` is now preceded by `pxor` (it only writes
the low half of its register, so it waited on whatever last wrote it).

Same machine, quiet, best of 5, `--release`, compiler built from the commit before this work against
the one after it (the outputs of all benchmarks are identical):

| benchmark | before | after | speedup |
|---|---:|---:|---:|
| float_math | 0.504 | 0.108 | **4.65x** |
| loop_sum | 0.200 | 0.132 | **1.51x** |
| nested | 0.048 | 0.035 | **1.40x** |
| match_heavy | 0.112 | 0.088 | 1.27x |
| class_calls | 0.108 | 0.092 | 1.18x |
| list_ops | 0.044 | 0.039 | 1.13x |
| string_build | 0.039 | 0.038 | 1.03x |
| fib | 0.171 | 0.173 | 0.99x |

`float_math` gained most because of the false dependency, not the registers. `fib` does not change: its
variables are used too few times per call to be worth a save and restore, and its cost is the call
itself. `string_build` is memcpy-bound, `list_ops` is bound by calls into the runtime. What is left
against C is the stack machine (expression temporaries still flow through `rax`, `rcx` and the stack)
and no inlining; both need an IR the optimizer can work on (docs/COMPILER.md, "What is not here yet").
`SETOC_REGALLOC=0` turns the promotion off for comparisons.

## The IR back end and branch padding

The IR back end (compiler/src/ir/, docs/COMPILER.md) only applies to *functions* made of `i64` and `bool`
code, so the programs above, whose loops are top-level code over globals, do not change. These kernels are
written as functions (`bench`-style loops in `def run(n)`, `nested`, `collatz`, `fib`, a trial-division
`primes`). CPU time (user + sys, seconds) of the best of 11 runs, the variants run interleaved so that they
share the same background load (other builds were running, so compare ratios, not absolute times):

| kernel | before this work | register promotion | + IR back end | IR vs promotion |
|---|---:|---:|---:|---:|
| run (`total += i % 7 * 3 + 1`) | 0.202 | 0.133 | 0.127 | 1.05x |
| nested (25M iterations, `%` and `if`) | 0.046 | 0.104 | 0.033 | 3.13x |
| collatz (to 1M) | 0.517 | 0.417 | 0.349 | 1.20x |
| fib(35) | 0.078 | 0.066 | 0.060 | 1.10x |
| primes (trial division, to 300k) | 0.111 | 0.113 | 0.112 | 1.01x |
| **total** | 0.955 | 0.834 | 0.682 | **1.22x** (1.40x over before) |

The `nested` row is not about registers: with promotion alone it is *slower* than before (0.104 against
0.046) although it executes fewer instructions. The CPU here (Comet Lake) has the Intel JCC erratum: a
jump that crosses a 32-byte boundary is far slower, so moving a loop by one instruction can cost 3x. The
assembler can pad for it (`-mbranches-within-32B-boundaries`, now passed by default when `as` knows the
option; `SETOC_AS_PAD=0` turns it off). Measured on the same kernels, best of 11:

| kernel | promotion | promotion + padding | IR | IR + padding |
|---|---:|---:|---:|---:|
| run | 0.166 | 0.174 | 0.178 | 0.177 |
| nested | 0.123 | **0.041** | 0.042 | 0.041 |
| collatz | 0.475 | 0.491 | 0.424 | 0.422 |
| fib | 0.079 | 0.078 | 0.073 | 0.073 |
| primes | 0.137 | 0.133 | 0.136 | 0.139 |

Padding costs nothing where the layout was already lucky and removes the 3x cases, so it is on for every
generated object. What the IR back end adds on top is mostly in `collatz` (1.2x) and `nested`; `run` and
`primes` are bound by the magic-number division and the `imul`/`div` latency, which both paths emit
identically. `fib` is bound by the call itself (frame setup, saving and restoring the callee-saved
registers), where C gets its speed from inlining and shrink-wrapping, neither of which exists yet.

## IR growth: floats, top-level loops, inlining, shrink-wrapping

The IR back end now also takes `f64` code, compiles top-level `for`/`while` loops of `main` as functions of
their own (variables in registers between a load and a store of their globals), inlines small functions
(and unrolls a recursive function twice into itself), and has CSE, loop rotation, loop-invariant code
motion, block layout and shrink-wrapping of the callee-saved registers (docs/COMPILER.md). The eight
benchmarks of the first table, compiler before (`main` at f0307f1) against after, interleaved, best of 5,
quiet machine (seconds; C is `gcc -O2`):

| benchmark | before | after | speedup | C -O2 | after / C |
|---|---:|---:|---:|---:|---:|
| fib (`fib(37)`) | 0.134 | 0.068 | **1.97x** | 0.045 | 1.5x |
| float_math | 0.089 | 0.044 | **2.02x** | 0.046 | 0.96x |
| loop_sum | 0.135 | 0.124 | 1.09x | 0.100 | 1.2x |
| nested | 0.030 | 0.029 | 1.03x | 0.010 | 2.9x |
| list_ops | 0.028 | 0.027 | 1.04x | 0.014 | 1.9x |
| class_calls | 0.080 | 0.081 | 1.0x | 0.059 | 1.4x |
| match_heavy | 0.086 | 0.084 | 1.0x | 0.033 | 2.5x |
| string_build | 0.029 | 0.028 | 1.0x | 0.036 | 0.8x |

* `fib` gains from two things that only work together: unrolling the recursion twice halves the calls, and
  shrink-wrapping keeps the base case (half of all calls) from saving and restoring five registers.
  Unrolling alone gives 1.2x; shrink-wrapping alone, without the unroll, nothing measurable.
* `float_math` is now at C's speed: the loop is a function of its own with the accumulator in `xmm2`
  instead of a global in memory.
* `loop_sum` and `nested` were already register-promoted and are bound by the magic-number division and the
  checked adds (C has no overflow checks), so the loop becoming an IR function changes little; the
  loop now ends in a single conditional branch (rotation) and falls through (layout).
* `list_ops`, `class_calls`, `match_heavy` and `string_build` use lists, objects, enums or strings, which the
  IR does not have yet; they do not change.

## What the optimizer does (compiler/src/optimize.rs)

* `push rax / mov rax, S / mov rcx, rax / pop rax` becomes `mov rcx, S`; `push R1 / pop R2` becomes a move.
* A simple left operand (immediate, frame slot, global) is loaded after the right operand instead of
  being pushed, when the right operand contains no call (so call-site alignment is untouched), never
  writes that slot, and writes rax before reading it.
* `mov rcx, S / op rax, rcx` folds the operand into add/sub/imul/cmp/and/or/xor.
* `cmp / setcc / movzx / cmp 0 / je L` fuses into one inverted conditional jump (only for if/while/guard
  labels, where rax is dead; short-circuit `and`/`or` use their own `.Llog` labels and are untouched).
* Division and remainder by a constant: shifts for powers of two, a magic-number multiplication
  (Hacker's Delight) for other 32-bit constants, no zero or -1 checks when the divisor is known.
* Redundant reloads, jumps to the next line, unreachable code after `jmp`/`ret`, and (in `--release`
  builds, where no `jo` follows) `imul` by a power of two becomes `shl`.
* Two float moves: forwarding a just-stored value and moving a float right operand register to register.

Every overflow check (`jo`, `jc`) is kept next to the operation that sets its flags, and the trap
messages and release-mode wraparound are unchanged (see `tests/run-pass/opt_*.seto`, `tests/run-fail/opt_*.seto`).

## Considered and rejected

* Evaluating arguments straight into the argument registers (skipping push/pop for calls): the
  evaluation of later arguments clobbers earlier registers, so it needs a real register allocator.
* Folding `mov rcx, imm` into `mul rcx` (the checked unsigned 64-bit multiply): `mul` has no
  immediate form, so it stays.
* Removing the `jo` after an addition of small constants by range analysis: no value-range
  information exists at the assembly level, and the check must stay for exact trap behavior.
* Fusing float equality comparisons: `sete`/`setnp`/`and` encodes the NaN rule and does not map to
  a single jump.

## Soundness checks

`tests/run_modes.sh` runs the whole suite with the optimizer on and off; `tools/fuzz/fuzz_opt.py` compiles
random programs both ways (and in `--release`) and requires identical output, exit code and traps
(260 programs, 0 mismatches); the magic-number sequences are checked against 64-bit division in
`cargo test`; `tools/fuzz/gen_opt.py` generates a program that compares constant-divisor division against
runtime-divisor division for every integer type.
