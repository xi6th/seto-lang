# The Runtime

A call to print is a useful place to begin exploring the runtime. The generated program passes
it a value, and runtime code handles the work of turning that value into output.

A compiler can turn `a + b` into one instruction, but it cannot turn `print("hello")` into one. Printing
needs memory for the line, a system call to write it, and a way to give the memory back afterwards. Strings,
lists, dictionaries, floats that print as text, threads and files all need code like that. The **runtime**
is that code: the library that every compiled program calls into.

Most languages hand this job to the C library. Seto does not use one. The runtime is part of Seto, it is
written in Seto, and it talks to the Linux kernel directly. This page explains how that works and what
happens between the moment the kernel loads your program and the moment your first line runs.

## What the runtime is

The runtime is:

* about **8,000 lines of Seto** in `runtime/core/*.seto`, which compile to more than 230 exported functions
  whose names start with `rt_` (`rt_alloc`, `rt_free`, `rt_print_str`, `rt_list_append`, `rt_spawn`, ...);
* about **1,500 lines of hand-written assembly** in ten files: `runtime/start.s`, `thread.s`, `mem.s`,
  `fast.s` and six files of hot routines (`alloc.s`, `str.s`, `text.s`, `buf.s`, `dict.s`, `sort.s`);
* **embedded in the compiler**: `setoc` contains the runtime sources as text, compiles them when needed,
  and links the result into every program it builds.

Every program contains the whole runtime. There is no dead-code elimination, so even a one-line program is
a 200 KB file:

```sh
printf 'print("hello")\n' > hello.seto
seto build hello.seto -o hello
size hello
```

```text
   text	   data	    bss	    dec	    hex	filename
 137737	  32808	   8256	 178801	  2ba71	hello
```

Most of those 137,737 bytes of code are runtime functions the program never calls. That is the price of a
simple link step, and a small one: the whole file is 204,592 bytes.

### The files

```text
runtime/
  core/mem.seto        the allocator, memcpy/memmove/memset/memcmp/strlen
  core/sys.seto        system calls, start-up, exit, fatal errors, the leak report, argv/envp
  core/print.seto      the string object and the print family
  core/buf.seto        the growable byte buffer that builds text
  core/objects.seto    lists, tuples, class instances, enum variants: alloc, drop, clone, eq, repr
  core/strings.seto    string methods (upper, split, join, replace, strip, ...)
  core/lists.seto      list methods (sort, insert, remove, min, sum, ...)
  core/dict.seto       dict[K, V]
  core/conc.seto       tasks, channels, atomics, sleep: clone, futexes, mmap'd stacks
  core/io.seto         standard input by lines, whole files, environment, args(), error texts
  core/net.seto        tcp_open: address literals, /etc/hosts, a DNS resolver, connect with a timeout
  core/bignum.seto     big integers, for exact float conversion
  core/dtoa.seto       float -> text: the shortest digits that read back the same
  core/strtod.seto     text -> float and integer
  core/num.seto        integer text, float/integer casts, fmod, gcd, powers, random numbers, the clock
  core/fmt.seto        the f-string formatter and print(a, b, sep=..., end=...)
  core/math.seto       sin, cos, exp, log, pow, ... (math_tables.seto, strtod_table.seto: generated)
  start.s              _start, the process entry point
  thread.s             rt_clone (start a thread) and the per-thread register
  mem.s                SSE2 routines under memcpy, memmove, memset, memcmp, memchr
  fast.s               the hot paths of list indexing, append and length
  alloc.s str.s text.s buf.s dict.s sort.s    hot routines: allocator, strings, text, buffers, dicts, sorting
```

The Seto files form **one compilation unit**: names are global, so a function in `fmt.seto` may call any
function in `mem.seto`. The names that generated code calls are marked `@export("rt_name")`; everything
else is private to the runtime.

## Why the runtime is written in Seto

The runtime could have been written in C and linked in. Writing it in Seto has real consequences:

* **One toolchain.** To build a Seto program you need the Seto compiler, an assembler and a linker. There
  is no C compiler, no C library to match versions against, and no `libc.so` to find on the machine that
  runs the program.
* **A static executable.** Because nothing is loaded at run time, the program is one file that runs on any
  x86-64 Linux system whose CPU has SSE4.1 and `popcnt` (the runtime targets the x86-64-v2 level; the
  `roundsd` instruction behind `floor` and `ceil` needs SSE4.1). `readelf` shows no interpreter and no
  dynamic section:

  ```sh
  readelf -lW hello | grep -E "LOAD|INTERP|DYNAMIC"
  ```

  ```text
  LOAD           0x000000 0x0000000000400000 0x0000000000400000 0x000200 0x000200 R   0x1000
  LOAD           0x001000 0x0000000000401000 0x0000000000401000 0x01ea3d 0x01ea3d R E 0x1000
  LOAD           0x020000 0x0000000000420000 0x0000000000420000 0x002fd0 0x002fd0 R   0x1000
  LOAD           0x023a80 0x0000000000423a80 0x0000000000423a80 0x008028 0x00a5c0 RW  0x1000
  ```

  Four loadable segments (headers, code, read-only data, writable data) and no `INTERP` or `DYNAMIC`
  entry: the kernel maps these four pieces and jumps to the entry point.
* **It tests the compiler.** The runtime is about 8,000 lines of real systems code: an allocator, a
  float printer, a DNS resolver, thread primitives. Compiling it with the same code generator that
  compiles your programs, and running the whole test suite against it, is a demanding test of the
  compiler.
* **Exactness is under our control.** Printing a float with the shortest digits that read back the same,
  parsing a decimal string to the nearest double and computing `sin` correctly rounded are all in
  `runtime/core`, so their behaviour does not depend on the platform.

## Runtime mode: Seto with the safety off

Ordinary Seto cannot write an allocator. It has no raw pointers, it moves and drops values, and it checks
every integer operation. The runtime's sources are compiled in **runtime mode**, a variant of the same
language with a low-level layer:

* a `ptr` type: a raw address, an unsigned 64-bit integer that mixes freely with the other integer types;
* arithmetic that wraps instead of stopping on overflow (division by zero still stops);
* no ownership: nothing is moved, dropped or counted, because the runtime is what implements those rules;
* a set of **intrinsics**, functions that compile to a single instruction or a short fixed sequence.

The intrinsics are the vocabulary of the runtime. They fall into a few groups:

| Group | Functions | What they compile to |
|---|---|---|
| memory | `load8` `load16` `load32` `load64` `store8` ... `store64` | one `mov` with an addressing mode |
| bulk memory | `memcpy` `memmove` `memset` `memcmp` `memchr` | a call to the SSE2 routines in `mem.s` |
| system calls | `syscall(nr, a1 ... a6)` | the `syscall` instruction; a negative result is `-errno` |
| atomics | `atomic_add` `atomic_cas` `atomic_xchg` `atomic_load` `atomic_store` (and 32-bit forms) | `lock xadd`, `lock cmpxchg`, `xchg` |
| floats | `f64_bits` `f64_from_bits` `f64_sqrt` `f64_floor` ... | `movq`, `sqrtsd`, `roundsd` |
| bits | `bsr` `bsf` `popcnt` `mulhi` `rdtsc` | the matching x86 instruction |
| addresses | `addr_of(f)` `call_ptr(p, ...)` `global_addr(G)` `lit("text")` `stack_ptr()` | a `lea`, an indirect `call` |

A complete runtime-mode program is only a few lines. This one writes with a raw system call and nothing
else (it is `tests/runtime/hello_nolibc.seto` in the repository):

```text
@export("main")
def main() -> i64:
    syscall(1, 1, lit("hello without libc\n") + 24, 19)
    return 0
```

`syscall(1, 1, ...)` is `write(1, buffer, 19)`; `lit("...")` is the address of a string object, and the
characters start 24 bytes in, after the header described below. Compiled with `setoc file.seto --runtime`
and linked with `ld` alone, it prints `hello without libc`.

These functions exist only in runtime sources. A user program that tries one is stopped by the compiler:

```text
ll.seto: error: line 1: 'load64' is a low-level runtime function; it can only be used in the runtime's own sources
     1 | x = load64(0)
       | ^^^^^^^^^^^^^
```

(A user program may still define its own function called `load64`; the rule only applies when the name is
not defined.) So the unsafe layer cannot leak into ordinary programs, and the safe language is built on
top of it.

### Declarations in runtime sources

Three declarations connect the runtime to generated code and to itself:

```text
@export("rt_name")          the function gets this global symbol; generated code calls it as `call rt_name`
def f(a: i64) -> ptr: ...

@extern("symbol")           declares a function that another object provides (the program's `main`,
def g(a: i64) -> i64:       another runtime file, an assembly routine); the body is just `pass`
    pass

COUNT: u64 = 0                          a global word
DIGITS: ptr = table8([48, 49, 50])      a pointer to constant bytes
BUF: ptr = zeros(4096)                  a pointer to a zeroed buffer in .bss
```

The allocator's free lists, for example, are declared exactly like that: `FREE_LISTS: ptr = zeros(768)`
is 96 eight-byte slots, one per size class, in the `.bss` section of every program.

## How a process starts

When you run `./hello`, the kernel loads the four segments, sets up a stack and jumps to the **entry
point**. Here the entry point is `_start`, the only code in the runtime that is not a Seto function or a
function-shaped piece of assembly. All of it (`runtime/start.s`):

```text
_start:
    xor ebp, ebp                    # the outermost frame
    mov rdi, [rsp]                  # argc
    lea rsi, [rsp + 8]              # argv
    lea rdx, [rsi + rdi*8 + 8]      # envp, right after argv's NULL
    and rsp, -16                    # 16-byte alignment at the call, as the System V ABI wants
    call rt_start
    ud2                             # rt_start never returns
```

On entry the kernel has put `argc` at the top of the stack, then the `argv` pointers, a null, then the
`envp` pointers. `_start` turns those into the three arguments of an ordinary function call and calls
`rt_start`, which is Seto code in `runtime/core/sys.seto`:

```text
@export("rt_start")
def rt_start(argc: i64, argv: ptr, envp: ptr):
    global ARGC, ARGV
    ARGC = argc
    ARGV = argv
    init_env(envp)
    code = program_main()
    rt_exit(code)
```

`init_env` saves `envp`, installs the main thread's thread-local block (page 3), and looks for the
environment variable `SETO_DEBUG_LEAKS`; if it is set, the runtime switches on leak reporting and
fills freed memory with a pattern (page 2). `program_main` is declared `@extern("main")`: it is the code
the compiler generated from your file, its top-level statements wrapped in a function called `main`. When
that returns, `rt_exit` runs the leak report if one was requested and ends the process with `exit_group`.

You can watch the whole life of the program from outside. The debugger can stop at every system call; for
the one-line `hello` it sees exactly four:

```text
arch_prctl   rt_tls_install   the main thread's thread-local register (GS) is pointed at a block
mmap         seto_refill      the allocator takes its first 1 MiB chunk of memory
write        rt_write         the line "hello\n", in one call
exit_group   rt_exit          the process ends
```

That is the entire interaction between this program and the operating system.

## The contract with generated code

Generated code and runtime functions call each other, so they must agree on how.

### The calling convention

Every Seto function follows the System V x86-64 convention, the same one the kernel's own tools use:
up to six integer arguments in `rdi rsi rdx rcx r8 r9`, the result in `rax`, the stack 16-byte aligned at
a call. `rbx`, `rbp` and `r12`-`r15` are callee-saved: a function must give them back unchanged. The code
generator and the runtime use the callee-saved registers only in ways that preserve this, which is what
lets the register allocator keep hot variables in them across calls into the runtime.

Floats are the one oddity. Inside the generated code an `f64` is passed **as its raw 64 bits in an integer
register**, not in `xmm0`. The runtime's `rt_f2i(bits, ...)` receives the bits of the float in `rdi`. Only
within an optimized function does a float live in an SSE register.

### Object layouts

Heap values share a common header, and the compiler and the runtime hard-code the offsets:

```text
Str     +0 rc    +8 kind=1   +16 len    +24 bytes... NUL
List    +0 rc    +8 kind=2   +16 len    +24 cap   +32 element tag   +40 pointer to the words
Tuple   +0 rc    +8 kind=20  +16 n      +24 word[0..n) then the n element tags
Object  +0 rc    +8 kind=3 (class) or 4 (enum)   +16 descriptor   +24 variant   +32 fields...
Dict    +0 rc    +8 kind=40  +16 len    +24 key tag   +32 value tag   +40 implementation block
```

`rc` is **not a reference count**, since every value has exactly one owner. It is `1` for a live heap value
and `-1` for the immortal literals the compiler places in the program's read-only data. `rt_drop` skips
anything whose `rc` is negative. A string literal in the assembly shows the layout directly:

```text
.LC0:
    .quad -1, 1, 5
    .ascii "hello"
    .byte 0
```

`-1` is the immortal marker, `1` the kind (a string), `5` the length; the five characters and a zero byte
follow, so the character data is at `.LC0 + 24`. That is why the runtime code above writes
`lit("...") + 24`. A class instance is the same idea with the fields from offset 32: the assembly for
`Point(3, 4).norm1()` loads `self.x` with `mov rsi, [rdi + 32]` and `self.y` with `[rdi + 40]`.

A class or enum also has a **descriptor** in the program's data, which the runtime reads when it drops,
copies, compares or prints an object of that type: its name, kind, variants, the addresses of its `__str__`,
`__eq__` and `__del__` methods, its parent class and its method tables.

### Ownership rules for runtime functions

* A runtime function **borrows** its heap arguments unless its description says it takes ownership
  (`rt_list_append` takes the element it is given). It must not free what it borrows.
* A heap result is a fresh, owned value; the caller will drop it.
* Every heap object counts as one live object: `rt_str_alloc` and the other allocators add to a counter,
  `rt_drop` subtracts. Page 2 shows how that counter becomes a leak check.

## The hand-written assembly

Ten files are assembly. Two are there for a reason that Seto itself cannot satisfy, and the other eight because the
compiler's output for a small hot function is measurably slower than a hand-written version:

* **`start.s`**: the entry point above. The kernel does not call `_start` like a function, so no Seto
  function could be it.
* **`thread.s`**: `rt_clone`, which creates a thread. After the `clone` system call the new thread wakes up
  on a different stack that has no frame belonging to the caller, so the code that follows cannot be an
  ordinary function. The file also holds the three one-instruction routines that read and write the
  per-thread register `GS`, which Seto has no way to name.
* **`mem.s`**: the routines under `memcpy`, `memmove`, `memset`, `memcmp` and `memchr`. Small copies use two
  overlapping 16-byte loads and stores; copies up to 511 bytes move 16 bytes at a time; from 512 bytes the
  code aligns the destination and uses `rep movsb`. They were written once and tested against byte loops
  for every size near each boundary, with several alignments and both directions of overlap.
* **`fast.s`**: the common paths of `rt_list_get`, `rt_list_append` and the `len` functions. The
  code generator spills every parameter to a stack frame, which about doubled the cost of these
  three-line functions, so the first few instructions are hand-written and everything unusual jumps to the
  Seto function of the same job (`rt_list_get_slow` handles a negative index or an error). Page 5
  describes the optimizer that makes this unnecessary in compiled loops.
* **`alloc.s`, `str.s`, `text.s`, `buf.s`, `dict.s` and `sort.s`**: the routines that a sampling profile of
  string, object, dictionary and sorting programs showed at the top. The allocator's common case (a small
  block, one thread, a block on the free list) is a dozen instructions; string construction and equality skip
  the frames of the compiled versions; integers are turned into digits two at a time without a division;
  dictionary lookup hashes and compares inline; a list of integers is sorted by a radix sort. Each routine
  keeps its Seto version as the reference, hands everything unusual to it, and has a test in
  `tests/runtime/asm_*.seto` that runs both on boundary sizes and random inputs. `docs/RUNTIME.md` lists them
  with the measured speedups (for example `str(i)` is about 7x and a million-integer sort about 8x faster).

## How the runtime gets into your program

`setoc` does not interpret the runtime at compile time. It builds it once, as follows.

1. The compiler binary contains the text of every runtime file (`RT_SETO` in `compiler/src/main.rs`).
2. When a program needs linking, `setoc` computes a hash of the runtime sources, the compiler's own
   executable (size and modification time), the version, and whether the optimizer is on. It looks for
   `setoc-rt-<hash>/` in the system temporary directory.
3. If the directory holds `rtseto.o`, `start.o` and `thread.o`, they are reused. Otherwise the runtime is
   compiled to assembly, assembled with `as`, and the three objects are saved there for the next compile.
4. `ld -static -nostdlib -z noexecstack` links your program's object with those three.

The effect is that only the first compile after a runtime or compiler change pays for compiling 8,000
lines; every later compile assembles your program and links. Because the hash includes the compiler
binary, rebuilding the compiler always refreshes the runtime too, which matters because the runtime is
*output* of the compiler: a different compiler may generate different code for it.

Two options expose the process:

```sh
setoc --emit-runtime -o rt.s       # the assembly of the whole runtime (about 37,000 lines)
setoc prog.seto --runtime          # compile a file as a runtime-mode program
```

`--no-opt` also turns the optimizer off for the runtime, so the test suite runs the optimized and the plain
runtime against the same tests.

## Testing the runtime

A runtime function cannot be tested by a Seto program written in the ordinary way, because ordinary
programs are what depend on it. So `tests/runtime/*.seto` are **runtime-mode programs**: they link with
the runtime and nothing else, call its functions through `@extern`, and print `ok name` lines that are
compared with a `.out` file. A test that must stop with a message starts with `# expect: message`.
For example, `tests/runtime/fail_double_free.seto` frees a block twice and expects
`free of a pointer that is not an allocated block`.

They cover every intrinsic, the allocator, the memory routines, the string and list code, the float
printer and parser, the math library, the thread primitives, the network resolver (against a fake DNS
server that the test script starts on a local port) and more. Each runs twice, normally and with
`SETO_DEBUG_LEAKS=1`, and the whole suite runs with the optimizer on and off.

## Check your understanding

Follow a call to print from generated code into the runtime. Distinguish the implementation
compiled from Seto from the assembly that brings the process into the program.

## Summary

* The runtime is the library every program calls: about 8,000 lines of Seto plus a few hundred lines of
  assembly, embedded in `setoc` and linked into every program.
* It is written in **runtime mode**, Seto with raw pointers, wrapping arithmetic and a set of intrinsics
  that map to single instructions, available only in the runtime's own sources.
* A process starts at `_start`, which calls `rt_start`, which runs your code and exits; a one-line program
  makes exactly four system calls.
* Generated code and runtime share the System V calling convention, floats as raw bits, and fixed object
  layouts with a common header.
* The runtime is compiled once and cached by a hash of its sources and the compiler, then linked statically
  with `ld`: no libc, no loader, no dependencies.
