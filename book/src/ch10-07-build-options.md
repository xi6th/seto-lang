# Build Options

A Seto program can be built in a few different ways. This page covers the choices you have: a checked build
(the default) against a release build, switching the optimizer off, looking at the code the compiler
writes, finding memory that a program failed to free, and the environment variables that tune the
compiler. None of them change what a correct program means, with one exception that gets its own section:
**what happens on integer overflow**.

## Checked builds and release builds

By default every build is a **checked** build. Arithmetic on integers stops the program with
`integer overflow` when a result does not fit its type, so a bug that would otherwise silently produce a
wrong number is found at once:

```text
x: i32 = 2147483647
print(x + 1)
```

The program stops with exit status 1 and:

```text
seto: integer overflow
```

A **release** build, requested with `--release` (or `-O`), makes integer arithmetic **wrap around** instead,
the way the processor does it: the result keeps only the bits that fit, and the program carries on.

```sh
$ seto wrap.seto
seto: integer overflow
$ seto wrap.seto --release
-2147483648
```

In a package, the same option is `seto build --release` or `seto run --release`; its output goes to
`target/release/` instead of `target/debug/`. For a single file, `seto build prog.seto --release -o prog`
writes the release program.

### What `--release` changes

Only the **overflow check** of integer arithmetic. Here is the same set of operations built both ways:

| Statement | Checked (default) | `--release` |
|---|---|---|
| `x: i32 = 2147483647; x + 1` | `integer overflow` | `-2147483648` |
| `x: u8 = 255; x + 1` | `integer overflow` | `0` |
| `x: u8 = 0; x - 1` | `integer overflow` | `255` |
| `x = 9223372036854775807; x + 1` | `integer overflow` | `-9223372036854775808` |
| `x = 3037000500; x * x` | `integer overflow` | `-9223372036709301616` |
| `2 ** 63` | `integer overflow` | `-9223372036854775808` |
| `abs(x)` for the smallest `i64` | `integer overflow` | `-9223372036854775808` |
| `-x` for the smallest `i64` | `integer overflow` | `-9223372036854775808` |
| `1 << y` with `y = 70` | `integer overflow` | `64` (the shift amount is taken modulo 64) |

Things that are **never** turned off, because they are not overflows but outright errors:

* division or remainder by zero: `integer division or modulo by zero`;
* an index out of range: `list index out of range`;
* a missing dictionary key, an empty `pop`, a failed `unwrap`, `assert` and `panic`.

And the explicit conversions behave identically in both modes, because they were always defined to wrap or
saturate: `u8(300)` is 44 and `i32(5000000000)` is 705032704 either way, and a float cast saturates.

### Which should I use?

* **Develop and test with the default.** Overflows are bugs; finding them is the point.
* **Ship with `--release`** when you want the fastest code and are confident the arithmetic cannot overflow,
  or when wrapping is exactly what you want (hash functions, checksums, random number generators).
* If you want wrapping in one place only, use a cast, which wraps in every build: with `a` and `b` holding
  32-bit values in `i64` variables, `u32(a * b)` keeps the low 32 bits of the product whether or not the
  build is a release build (the product itself fits in 64 bits, so it is not an overflow).

The release build is also the faster one, because the overflow checks cost a little time on arithmetic-heavy
code. The difference is small: a check is one conditional jump after each operation, and the optimizer
removes the ones it can prove unnecessary.

## What a build produces

`seto build prog.seto -o prog` (or `setoc build`) writes a **static executable**. It does not depend on any
shared library, on `seto`, or on a runtime installed on the machine:

```sh
$ seto build h.seto -o h
$ ls -l h | awk '{print $5" bytes"}'
204592 bytes
$ file h
h: ELF 64-bit LSB executable, statically linked
```

A hello-world is about 200 KB, almost all of it the runtime that every program links with (memory
allocator, strings, number formatting, and so on; see [The Runtime](ch11-01-runtime-overview.md)). Copy the file to
another Linux machine with the same kind of processor and it runs there.

## Turning the optimizer off

The compiler writes assembly and then improves it with a series of passes. Pass `--no-opt` (or `-O0`, or set
`SETOC_OPT=0`) to skip them. The program behaves the same, but the code is larger and slower. This is
mostly useful when you suspect the compiler of a bug, or want to read the unimproved code:

```sh
$ setoc add.seto --emit-asm -o add.s
$ setoc add.seto --emit-asm --no-opt -o add_noopt.s
$ wc -l add.s add_noopt.s
  2746 add.s
  2957 add_noopt.s
  5703 total
```

(Most of those lines are the runtime and library code that is part of every program.) The compiler's
stages are described in [The Compiler Pipeline](ch11-04-compiler-pipeline.md) and
[The IR and the Optimizer](ch11-05-ir-and-optimizer.md).

## Looking at the generated code

`--emit-asm` (or `seto asm prog.seto`) writes the assembly instead of an executable. The function
`add(a, b)` of the program

```text
def add(a: i64, b: i64) -> i64:
    return a + b

print(add(2, 3))
```

compiles to a handful of instructions: an add, a jump to the overflow handler if the add overflowed, and a
return:

```text
seto_add:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_add_0:
    add rdi, rsi
    jo .Lovf_seto_add
    mov rax, rdi
    leave
    ret
.Lovf_seto_add:
    and rsp, -16
    lea rdi, [rip + .LC43]
```

The `jo` ("jump if overflow") line is the checked build's overflow test. Built with `--release` it is
absent. [Reading the Generated Assembly](ch11-06-reading-assembly.md) explains how to read all of it.

Two more switches add comments to the assembly:

| Option | Adds |
|---|---|
| `--emit-ir` | `# regalloc:` comments naming which variables the register allocator put in registers |
| `--dump-types` | a `# types:` comment for every declared variable: function, name, type, ownership kind, stack slot |

`--dump-types` includes the library's own variables, so filter for yours:

```sh
$ setoc ty.seto --dump-types -o ty.s
$ grep "# types: seto_f:\|# types: global" ty.s
# types: seto_f: a: i64 (Owned, slot 0)
# types: seto_f: s: str (Ref, slot 1)
# types: seto_f: t: i64 (Owned, slot 2)
# types: global n: i64
# types: global name: str
```

For the program

```text
n = 5
name = "x"
def f(a: i64, s: ref[str]) -> i64:
    t = a + 1
    return t
print(f(n, name))
```

this shows that `s` is a borrowed string (`Ref`), while `a` and `t` are owned numbers.

## Finding leaks

Seto frees memory automatically when its owner goes out of scope, so a well-formed program does not leak.
To **check** that, run the program with the environment variable `SETO_DEBUG_LEAKS=1`. The allocator then
counts the heap values that were created and freed, fills freed memory with a marker so a use after free
shows up quickly, and reports at exit any value that was never freed:

```sh
$ SETO_DEBUG_LEAKS=1 ./noleak
3
```

A correct program prints nothing extra. A program that stops early with a panic, however, leaves values
alive, and the check says so:

```text
xs = [1, 2, 3]
panic("stop")
```

```sh
$ ./leak
seto: panic: stop
$ SETO_DEBUG_LEAKS=1 ./leak
seto: panic: stop
seto: leaked 1 object(s)
```

Here the report is expected: `panic` ends the program without running destructors, so `xs` was never freed.
A leak report from a program that ends normally, though, means that something kept a value alive that it
should not have, and is worth investigating. The checks cost some speed, so use the variable while testing,
not in production.

## Environment variables of the compiler

These change how the compiler works. They are for debugging the compiler, and you will rarely want them:

| Variable | Effect |
|---|---|
| `SETOC_OPT=0` | skip the assembly optimizer (the same as `--no-opt`) |
| `SETOC_IR=0` | compile every function with the plain code generator instead of the register-based back end |
| `SETOC_REGALLOC=0` | skip register promotion, the pass that keeps hot variables in registers |
| `SETOC_AS_PAD=0` | do not ask the assembler to pad branches (see [The IR and the Optimizer](ch11-05-ir-and-optimizer.md)) |

If a program behaves differently with one of these set, you have found a compiler bug worth reporting.

Variables that belong to the tools and not the compiler are in [The Command Line](ch10-02-command-line.md):
`SETO_PATH`, `SETOC`, `SETO_HOME` and `SETO_REGISTRY`.

## Summary

* The default build checks integer arithmetic for overflow and stops the program; `--release` wraps instead
  and changes nothing else. Division by zero and out-of-range indexes are always checked.
* `seto build prog.seto -o prog` writes a static executable of about 200 KB that needs nothing installed.
* `--no-opt` skips the optimizer; `--emit-asm`, `--emit-ir` and `--dump-types` show what the compiler wrote.
* `SETO_DEBUG_LEAKS=1 ./prog` checks that a program freed everything it allocated.
* The `SETOC_*` variables are switches for debugging the compiler itself.
