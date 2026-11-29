# The IR and the Optimizer

Start with the answer the program must produce, including its behavior at numeric limits. Then
compare two assembly listings to see how the compiler preserves that behavior with fewer
instructions or memory accesses.

The code generator of the previous page is simple on purpose, and simple code is slow code. For
`a + b` it writes fifteen instructions, spills the arguments to memory, and pushes and pops a temporary.
This page is about the machinery that turns that into the single `add` a person would write, and about how
the compiler does it without ever changing what your program means.

## What the optimizers are for

Here is one function, `def add(a: i64, b: i64) -> i64: return a + b`, at three stages of the compiler:

```text
 no optimizer (--no-opt)       peephole + registers           IR back end (default)
 -----------------------       ---------------------          ---------------------
 push rbp                      push rbp                       push rbp
 mov rbp, rsp                  mov rbp, rsp                   mov rbp, rsp
 sub rsp, 16                   sub rsp, 16                    add rdi, rsi
 mov [rbp - 8], rdi            mov [rbp - 8], rdi             jo .Lovf_seto_add
 mov [rbp - 16], rsi           mov [rbp - 16], rsi            mov rax, rdi
 mov rax, [rbp - 8]            mov rax, [rbp - 8]             leave
 push rax                      add rax, [rbp - 16]            ret
 mov rax, [rbp - 16]           jo .Lovf_seto_add
 mov rcx, rax                  .Lret_seto_add:
 pop rax                       leave
 add rax, rcx                  ret
 jo .Lovf_seto_add
 jmp .Lret_seto_add
 .Lret_seto_add:
 leave
 ret
```

All three behave identically, including the `jo` that stops the program on overflow. The first is the code
generator's raw output. The middle one is what two text-rewriting passes make of it. The right one comes from
a different back end that does not start from the stack machine at all.

How much faster is that for whole programs? These are the benchmark programs of the repository (`bench/`),
each built three ways and timed on a pinned CPU, best of five runs, in seconds:

| program | no optimizer | peephole and registers | everything (default) |
|---|---:|---:|---:|
| `class_calls` (method calls that change a field) | 0.296 | 0.086 | 0.026 |
| `fib` (recursion) | 0.260 | 0.151 | 0.046 |
| `float_math` (floating-point loop) | 0.181 | 0.094 | 0.048 |
| `list_ops` (appends and index reads) | 0.030 | 0.025 | 0.013 |
| `loop_sum` (a 100-million-iteration loop) | 0.994 | 0.142 | 0.083 |
| `match_heavy` (a function that matches an enum) | 0.256 | 0.092 | 0.024 |
| `nested` (a doubly nested loop with `%`) | 0.237 | 0.034 | 0.014 |
| `string_build` (appending to a string) | 0.033 | 0.035 | 0.036 |

The last row is the exception that explains the rest: `string_build` spends its time copying bytes in the
runtime, so no amount of compiler cleverness helps it. Everywhere else the full pipeline is between two and
seventeen times faster than the raw output.

## Three layers

Three separate pieces of the compiler do this work. They differ in what they understand.

```text
 checked function
        |
        +--- only numbers, and borrowed objects and lists? ---yes--->  the IR back end
        |                                                              (ir/: lower, optimize,
        no                                                              allocate registers, emit)
        v
 stack-machine assembly text
        |   optimize.rs      peephole rewriting of the text
        v
        |   regalloc.rs      hot variables into registers
        v
     final assembly
```

1. **The IR back end** (`compiler/src/ir/`). A function that uses only `i64`, `bool` and `f64` values, calls
   to other such functions, and borrowed objects and lists is compiled again from its checked tree, into a
   different representation, optimized, and given registers. This is the fast path and it produces most of the
   speed.
2. **The peephole optimizer** (`optimize.rs`). Everything else keeps the stack-machine code, and this pass
   rewrites obvious patterns in the assembly text.
3. **Register promotion** (`regalloc.rs`). Another pass over the text keeps the hottest local variables of those
   functions in registers.

A function that uses a string, a closure, `print`, or a default argument is outside the first layer. The
checker has already accepted it by then, so every error message is unchanged: the IR is purely a faster way
to emit code for something already known to be correct.

## The IR back end

### The representation

The IR (`ir/mod.rs`) is a **control-flow graph of three-address instructions**. A function is a list of
**blocks**; each block is a list of instructions followed by one terminator that says where control goes. An
instruction names at most one result and two operands, and the operands are **virtual registers** (there is
no limit; the first ones are the parameters) or immediate numbers.

| Instruction | Meaning |
|---|---|
| `Mov(d, a)` | `d = a` |
| `Bin(d, op, a, b)` | `+ - *` (trap on overflow in a checked build), `+ - *` that cannot trap, `//` and `%` (trap on a zero divisor), unsigned division by a constant, `& \| ^`, `<<` `>>` |
| `Neg`, `Compl`, `NotB` | `-a`, `~a`, `not a` |
| `Cmp(d, cc, a, b)` | `d = (a cc b)`, as 0 or 1; signed and unsigned comparisons |
| `FBin`, `FNeg`, `FCmp`, `CvtIF` | the same for `f64`, with the rules for NaN |
| `DivTest(d, a, c)` | `d = (a % c == 0)`, computed without dividing |
| `Load`, `Store` | a word of an object, a string or a list: base, optional index, offset, and which *kind* of memory |
| `Call(d, sym, args)` | an ordinary call |
| terminators | `Jmp`, `Br` (compare and branch), `FBr`, `Ret`, `Trap` (stop with a message) |

Two choices in this list matter. First, **overflow is part of an operation's meaning**: `Add` traps in a
checked build and the optimizer is forbidden to remove or reorder anything that can trap. Second, loads and
stores say which **kind** of memory they touch (an object's words, a list's header, a list's elements), and
different kinds are known never to overlap. That lets the optimizer keep a list's length in a register
through a loop that only stores elements.

### What a function needs to qualify

The IR handles `i64`, `bool` and `f64` parameters, variables and results; the arithmetic, bitwise and
comparison operators on them; assignment, `if`/`elif`/`else`, `while`, `for ... in range(...)`, `break`,
`continue` and `return`; calls to functions that qualify, with at most six arguments; and, for **borrowed**
(`ref` or `mut`) parameters, reading and writing the fields of class instances and enum payloads, indexing and
`append` on lists, and calling methods that no subclass overrides. Anything else (a string, a closure, a
default argument, a call to a built-in, the other integer widths) leaves the function to the stack machine.
`SETOC_IR=0` switches the whole back end off, which is how the fuzzers compare the two paths.

### The passes, in order

`ir/opt.rs` runs these steps (each stage that changes something re-runs the cleanup that precedes it):

```text
 repeat until nothing changes (at most 12 rounds):
     propagate constants and copies  ->  fold  ->  common subexpressions  ->
     simplify the graph  ->  coalesce  ->  remove dead code
 value-range analysis            (proves checks unnecessary)
 divisibility tests              (x % c == 0 without dividing)
 if-conversion                   (if c: v += 1 without a branch)
 memory promotion                (a loaded word kept in a register through a loop)
 loop rotation, loop-invariant code motion
 block layout, shrink-wrapping
```

then `alloc.rs` assigns registers and `emit.rs` writes x86-64 text. The rest of this section follows the
interesting ones with real output.

### Proving that overflow cannot happen

Every `+`, `-` and `*` in a checked build ends in a `jo`. If the compiler can **prove** the operation cannot
overflow, it can drop the `jo` and use a plain wrapping instruction: the result is the same on every
execution, and the check was dead weight. The proof is a **value-range analysis** (`ir/range.rs`): for every
integer register at every point, the compiler computes an interval that contains every value the register
can have there.

Look at the same loop written two ways:

```seto
def sum_small() -> i64:
    total = 0
    for i in range(1000):
        total += i % 7
    return total

def sum_to(n: i64) -> i64:
    total = 0
    for i in range(n):
        total += i
    return total

print(sum_small())
print(sum_to(100))
```

```text
2997
4950
```

The loop body of each, from `--emit-ir`:

```text
 seto_sum_small:                              seto_sum_to:
 .Lir_seto_sum_small_1:                       .Lir_seto_sum_to_1:
     mov rcx, rdi                                 add rsi, r8
     mov rax, r11                                 jo .Lovf_seto_sum_to       <- the check
     mul rcx                                      add r8, 1
     shr rdx, 2                                   cmp r8, rdi
     imul rdx, rdx, 7                             jl .Lir_seto_sum_to_1
     mov rax, rcx
     sub rax, rdx
     mov r8, rax
     add rsi, r8                              <- no check
     add rdi, 1
     cmp rdi, 1000
     jl .Lir_seto_sum_small_1
```

In `sum_small` there is no `jo` anywhere. The analysis knew that `i` runs from 0 to 999, so `i % 7` is
between 0 and 6; and that `total` starts at 0 and gains at most 6 on each of at most 1,000 iterations, so it
never exceeds 6,000. That is far from overflow, so the addition is a plain `add`. In `sum_to`, `n` is
an unknown parameter and the sum could reach any size, so the check stays, correctly.

The analysis is a forward data-flow over the graph. At a branch it narrows the intervals on each side
(inside `for i in range(1000)`, `i < 1000` holds), and at loops it uses *widening*, jumping to an unbounded
interval after a few visits so that it always terminates, followed by *narrowing* passes that win back the
precision. Widening alone would lose the bound on an accumulator like `total`, so a second step recovers it:
if every definition of a register is "set to something of known range" or "add something of known range to
itself", then it cannot exceed its starting range plus the number of times the addition runs times the
largest addend, and the number of times a block runs is bounded by the trip counts of the loops around it.

The same analysis decides comparisons (a branch whose outcome the intervals settle becomes a jump or
disappears), and in release builds, where nothing traps, all of this is moot: arithmetic is plain wrapping from
the start. The result in the benchmark programs is that the checked build is as fast as the release build:

| program | default (checked) | `--release` |
|---|---:|---:|
| `class_calls` | 0.025 | 0.022 |
| `fib` | 0.045 | 0.046 |
| `loop_sum` | 0.083 | 0.083 |
| `nested` | 0.013 | 0.013 |
| `list_ops` | 0.012 | 0.012 |
| `match_heavy` | 0.023 | 0.023 |
| `float_math` | 0.047 | 0.047 |
| `string_build` | 0.031 | 0.031 |

(From `bench/RESULTS.md`: minimum CPU seconds over 15 interleaved runs.)

### Division without dividing

The `mul`, `shr`, `imul` and `sub` in `sum_small` are `i % 7`, and there is no `idiv` in sight. A division by
a **constant** can be done with a multiplication by a precomputed "magic" number followed by a shift: for
`x / 7` the compiler multiplies by the constant `0x924924924924924A` (loaded into `r11` before the loop),
takes the high half of the 128-bit product (`mul` leaves it in `rdx`), and shifts right by 2. Then
`x % 7` is `x - (x / 7) * 7`. A hardware `idiv` takes tens of cycles; this takes a handful. The range analysis
helps once more: because `i` is known to be non-negative, the cheaper unsigned form of the sequence is used
(`UDiv` and `UMod` in the IR).

### Divisibility tests and branch-free counting

A common pattern is "count the cases where the remainder is zero". In the `nested` benchmark:

```text
count = 0
for i in range(5000):
    for j in range(5000):
        if (i + j) % 3 == 0:
            count += 1
```

the inner loop compiles to:

```text
.Lir_seto_loop_0_2:
    lea r9, [rdi + r8]          # i + j
    imul r9, r11                # times the inverse of 3 modulo 2^64
    cmp r10, r9                 # compare with the limit (2^64 - 1) / 3
    sbb rsi, -1                 # count += 1 - carry
    add r8, 1
    cmp r8, 5000
    jl .Lir_seto_loop_0_2
```

Three separate ideas are packed into these four instructions. (1) A number is divisible by 3 exactly
when multiplying it by the inverse of 3 modulo 2^64 (`0xAAAAAAAAAAAAAAAB`, loaded into `r11`) gives a result
no larger than `0x5555555555555555` (in `r10`): the `DivTest` instruction, which needs no division and no
remainder. (2) The comparison leaves its answer in the carry flag (set when the product is *above* the
limit, that is, when the number is not divisible). (3) `sbb rsi, -1` computes `rsi + 1 - carry`, which adds
one to `count` exactly when the test held: the `if` has become **arithmetic**, with no branch to
mispredict. (That rewrite, *if-conversion*, is only allowed when the addition cannot trap, which
the range analysis has already shown.)

### Inlining and unrolling

A call is replaced by the body of the function it calls when that body is small (at most 40 instructions,
nested up to four deep, and at most 400 instructions added to one function):

```seto
def sq(x: i64) -> i64:
    return x * x

def f(n: i64) -> i64:
    return sq(n) + sq(n + 1)

print(f(5))
```

```text
61
```

```text
seto_f:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_f_0:
    mov rsi, rdi
    imul rsi, rdi               # sq(n)
    jo .Lovf_seto_f
    add rdi, 1
    jo .Lovf_seto_f
    imul rdi, rdi               # sq(n + 1)
    jo .Lovf_seto_f
    add rsi, rdi
    jo .Lovf_seto_f
    mov rax, rsi
    leave
    ret
```

Both calls to `sq` are gone, and so are their frames. The four `jo` remain because `n` is an unknown
parameter: the checks are part of the meaning of the program, and the inlined code keeps them.

Recursion cannot be inlined away, but it can be unrolled: the function is expanded into itself a few levels,
so one call does the work of several. And a function that tests its argument first and answers the easy
cases without a call (every recursive base case) should not pay for saving registers on that path. This is
`fib`, `def fib(n): if n < 2: return n; return fib(n - 1) + fib(n - 2)`, as generated:

```text
seto_fib:
    # seto-ir
.Lir_seto_fib_0:
    cmp rdi, 2
    jge .Lir_seto_fib_2
.Lir_seto_fib_1:
    mov rax, rdi                # the base case: answer and return
    ret                         #   no frame, no saved registers
.Lir_seto_fib_2:
    push rbp                    # only now: set up the frame ...
    mov rbp, rsp
    sub rsp, 112
    mov qword ptr [rbp - 72], rbx       # ... and save the callee-saved registers
    ...
    mov r12, qword ptr [rbp - 64]
    sub r12, 1                  # fib(n - 1) is expanded in place:
    cmp r12, 2                  #   its own base-case test ...
    jl .Lir_seto_fib_16
    mov r13, r12                #   ... and the next level of expansion
    sub r13, 1
    ...
```

Two optimizations are visible. **Shrink-wrapping**: the frame, the saved registers and their restoration
are all behind the base-case test, so the answer for `n < 2` costs a compare, a move and a `ret`. And
**unrolling**: the source has two recursive calls; the generated function has sixteen, because three levels
of the recursion are expanded inline, each with its own base-case test. One call of the generated function
therefore does the work that took several calls of the original. Together the two take `fib` from 0.151
seconds (without the IR back end) to 0.046.

### Objects and lists

The IR also handles borrowed heap values. For a method that reads two fields, the loads come straight from the
object, since the object's layout is known:

```seto
class Point:
    def __init__(self, x: i64, y: i64):
        self.x = x
        self.y = y

    def norm1(self) -> i64:
        return self.x + self.y

p = Point(3, 4)
print(p.norm1())
```

```text
7
```

```text
seto_Point__norm1:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_Point__norm1_0:
    mov rsi, qword ptr [rdi + 32]       # self.x
    add rsi, qword ptr [rdi + 40]       # + self.y
    jo .Lovf_seto_Point__norm1
    mov rax, rsi
    leave
    ret
```

Two loads, an add, the overflow check. No calls and no guards: a parameter that is borrowed is known to be a
live object.

A loop over a list keeps its bounds check but moves everything else out of the way:

```seto
def total(xs: ref[list[i64]]) -> i64:
    t = 0
    for i in range(len(xs)):
        t += xs[i]
    return t

xs = [3, 1, 4, 1, 5, 9, 2, 6]
print(total(xs))
```

```text
31
```

```text
.Lir_seto_total_0:
    mov r12, 0                          # t
    mov r13, 0                          # i
    mov r14, qword ptr [rbx + 16]       # len(xs), read once
    mov r15, qword ptr [rbx + 16]       # the length used by the bounds check
    mov rax, qword ptr [rbx + 40]       # the address of the words, read once
    mov qword ptr [rbp - 8], rax
    cmp r13, r14
    jge .Lir_seto_total_4
.Lir_seto_total_1:
    cmp r13, r15                        # the bounds check: one unsigned compare
    jae .Lir_seto_total_5               #   (a negative or too large index goes the slow way)
.Lir_seto_total_2:
    mov rax, qword ptr [rbp - 8]
    mov rsi, qword ptr [rax + r13*8 + 0]    # xs[i]
.Lir_seto_total_3:
    add r12, rsi
    jo .Lovf_seto_total
    add r13, 1
    cmp r13, r14
    jl .Lir_seto_total_1
```

The length and the address of the elements are loaded **before** the loop, not on every iteration (the
loop-invariant code motion). The bounds check is one unsigned comparison, because a negative index looks like
a huge unsigned number. The slow path (`rt_list_get_slow`, off to the side as `.Lir_seto_total_5`) handles
negative indices that Seto counts from the end, and the error message for a real out-of-range index.

When a loop **writes** to a list, the length itself is kept in a register. `xs.append(i * 2)` in a loop would
naively load the length, store the new length, and load it again on the next iteration, a round trip
through memory that costs several cycles each time. The optimizer's *memory promotion* pass notices that
nothing else in the loop touches the length word, loads it once before the loop, and stores it back on the
way out:

```text
.Lir_seto_fill_1:
    mov r15, r13
    imul r15, 2                         # i * 2
    jo .Lovf_seto_fill
    cmp r14, rsi                        # length == capacity? (r14 = length, rsi = capacity)
    je .Lir_seto_fill_4                 #   then grow the list
.Lir_seto_fill_2:
    mov qword ptr [rdi + r14*8 + 0], r15    # store the element (rdi = the words)
    add r14, 1                              # length += 1, in a register
    add r13, 1
    cmp r13, r12
    jl .Lir_seto_fill_1
.Lir_seto_fill_3:
    mov qword ptr [rbx + 16], r14       # write the length back, once, on the way out
```

The slow path (`.Lir_seto_fill_4`) calls `rt_list_grow` and then reloads the capacity and the address of the
words, because growing may have moved them. The promotion is only done when the optimizer can see that
nothing in the loop could read the word while the register holds the newer value: any call it knows nothing
about stops it.

### Registers

`alloc.rs` is a **linear-scan register allocator**. It computes, for every virtual register, the range of
instructions over which its value is live, then walks the ranges in order and hands out physical registers.
`rax`, `rcx` and `rdx` are reserved as scratch (division and the multiply-high use them). A value that is
live across a call goes into a callee-saved register (`rbx`, `r12` to `r15`), which the callee must preserve;
others prefer caller-saved ones (`rsi`, `rdi`, `r8` to `r11`). `f64` values use `xmm2` to `xmm15`, and since
every SSE register is caller-saved, a float that lives across a call goes to a stack slot. When registers run
out, the value with the lowest use count, with uses in loops counted more heavily, is moved to the stack:
**spilled**. Arguments for a call are placed with a *parallel move* that sorts out any cycle (for example
swapping `rdi` and `rsi`) through `rax`.

## The text passes, for everything else

A function that is not eligible for the IR keeps its stack-machine code, and two passes improve it.

**The peephole optimizer** (`optimize.rs`) is a set of local rewrites over the assembly text, each chosen
because the stack machine produces the same patterns everywhere. A `push` followed shortly by a `pop` becomes
a move; a simple left operand is loaded after the right one instead of being pushed; `mov rcx, S; add rax, rcx`
folds into `add rax, S`; a compare, a set and a test chain fuses into one conditional jump; division by a
constant avoids `idiv`; redundant reloads, jumps to the next line and unreachable code are removed. The middle
column of the table at the top of this page is its work on `seto_add`. Every rule keeps the overflow checks
exactly where they were (`jo` is never removed or moved relative to the operation that sets it) and the
16-byte stack alignment at every call.

**Register promotion** (`regalloc.rs`) works on a function after the peephole pass. A local variable in the
frame (`[rbp - 24]`) that is accessed only in ways a register can stand in for, whose address is never taken,
is a *candidate*; the five candidates with the highest weight (each use counts eight times more per enclosing
loop) are rewritten to use `rbx` and `r12` to `r15`. The compiler records its decisions as comments with
`--emit-ir`:

```text
seto_Result_Lstr_Cstr_R__unwrap_or_else:
    push rbp
    mov rbp, rsp
    # regalloc: [rbp - 24] -> rbx (weight 10)
    sub rsp, 80
    mov [rbp - 72], rbx
```

That says: the variable at `rbp - 24` was used enough, at loop depth, to deserve `rbx`; the function saves the
old `rbx` in a new slot after the prologue and restores it before each `leave`. Promotion also handles
the top-level variables of `main`, when no other function mentions them.

## Staying correct

If you change an optimization, compare the optimized and unoptimized behavior on both ordinary
inputs and boundaries. For a checked addition, ordinary inputs tell you the result survived
and the overflow case tells you the check survived.

An optimizer that is fast and wrong is worse than none, so the compiler is checked against itself.

* **Traps are meaning.** No pass may remove, reorder or add an operation that can trap, and constant folding
  only folds an operation that would not have trapped. The messages are the same too: a division by a
  constant jumps to the same stub with the same text.
* **Differential fuzzing.** `tools/fuzz/fuzz_ir.py` generates random programs (loops, branches, recursion,
  divisors and shift amounts that vary, sixteen or more values live at once, floats with NaNs and infinities)
  and requires the **same output, exit status and error message** with the IR back end off and on, in checked
  and release mode. `fuzz_heap.py` does the same for borrowed objects and lists, and `fuzz_opt.py` for the
  text passes. The rule for a change to any pass is zero mismatches.
* **The test suite runs twice.** `./x modes` runs every test program with the optimizers on and off and
  compares the output; code that is correct only when optimized (or only when not) is a bug. The runtime is
  compiled by the same passes, so the runtime's own tests exercise them too.

## What is not optimized

The IR back end does not take functions with strings, closures, `print` or the other integer widths, so
they run as stack-machine code with the peephole passes only. The compiler does no cross-function analysis
beyond inlining, no loop vectorization, and no common-subexpression elimination across blocks. The
single-pass design of the checker (page 4) is why the IR is attached after checking, not in front of it.
Extending the IR to cover more types is the largest piece of planned work.

## Check your understanding

Compare the output of the same program compiled with optimization enabled and disabled. Check
the output first, then inspect the assembly to see which instructions changed.

## Summary

* The code generator emits a simple stack machine; three layers make it fast: an IR back end for numeric
  functions, a peephole optimizer for the rest, and register promotion.
* The IR is a graph of three-address instructions with virtual registers; its passes propagate constants,
  remove common and dead code, rotate loops, hoist invariant work, keep loaded words in registers, inline
  small functions, unroll recursion and shrink-wrap the saved registers.
* **Value-range analysis** proves that many checked operations cannot overflow and drops their checks, so a
  checked build is as fast as a release build on the benchmarks.
* Division by a constant is a multiplication and a shift; `x % c == 0` is a multiplication and a compare.
* A linear-scan allocator assigns registers; callee-saved ones carry values across calls.
* Every pass must keep traps and their messages, and random-program fuzzing plus the test suite in both
  modes check that.
