# Benchmark results

Machine: Intel Core i7-10750H @ 2.60 GHz (12 threads), Linux 6.12, gcc `-O2`, Python 3.
Date: 2026-11-27. Times are the best of 3 runs, in seconds. `bench/run.sh [--no-opt]` reproduces them.
The Python column runs a smaller input and is scaled up, so it is only a rough comparison.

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
