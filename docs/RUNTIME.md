# The runtime

A Seto program is machine code from the first instruction to the last. The compiler writes x86-64
assembly for your program; the **runtime** is the library of functions that code calls: memory,
strings, lists, printing, the process, threads. The goal is that the runtime is written in Seto too,
compiled by the same compiler, and linked with nothing but `ld`: no libc, no C++, no `g++`.

This is half done. The foundation is in place and the core services are ported; the rest of the runtime
is still C++ (see the [porting guide](#porting-guide)). Until it is ported, programs are linked with
`g++` as before, and the Seto part sits next to the C++ part. Both parts are one runtime with one
ABI, so a function can move from C++ to Seto without anything else noticing.

## Layout

```text
runtime/
  core/mem.seto        the allocator, memcpy/memmove/memset/memcmp/strlen
  core/sys.seto        system calls, start-up, exit, fatal errors, the leak report, argv/envp
  core/print.seto      the string object and the print family
  core/buf.seto        the growable byte buffer that builds text
  core/objects.seto    lists, tuples, class instances, enum variants, string basics: alloc, drop, clone, eq, repr
  core/strings.seto    the string methods (upper, split, join, replace, strip, ...)
  core/lists.seto      the list methods (sort, insert, remove, min, sum, ...)
  core/dict.seto       dict[K, V]
  start.s              _start (only for programs linked without libc)
  thread.s             rt_clone, the way to start a thread
  mem.s                rt_mem_copy/move/set/cmp/chr: the SSE2 routines under the memory intrinsics
  fast.s               the fast paths of rt_list_get, rt_list_append and the length functions
  rt.cpp, stdlib_rt.cpp, conc.cpp, fmt.cpp     the C++ that is left
tests/runtime/         tests of the low-level layer and of the runtime, linked without libc
```

The Seto files are **one compilation unit** (names are global: a function may call any function of any
runtime file). `setoc` embeds them in its own binary, compiles them in *runtime mode*, assembles them
into `rtseto.o` and caches the object, so a normal compile only assembles the program and links.

## How a program is built

```text
program.seto  --setoc-->  program.s  --as-->  prog.o ─┐
runtime/core/*.seto --setoc (runtime mode)--> rtseto.o ┼─ g++ ──> executable        (today)
runtime/*.cpp ---------------------g++ -c--> rt.o ... ─┘
runtime/thread.s -------------------as--> thread.o ───┘

prog.o + rtseto.o + thread.o + start.o ─ ld -static ──> executable                  (--no-libc)
```

* `setoc --no-libc` (or `SETO_NOLIBC=1`) links with `ld -static -nostdlib`. It only works when no
  C++ is left in what the program uses; today that is true of runtime-mode programs (below), not yet of
  ordinary ones, whose first `print(1.5)` needs `rt_print_float`.
* `setoc --runtime file.seto` compiles a file as a *runtime-mode program*: low-level layer on, no
  prelude, no standard library. Its `main` is `@export("main")`. The programs in `tests/runtime/` are
  built this way.
* `setoc --emit-runtime [-o file.s]` writes the assembly of the embedded runtime sources.
* The cache key of the runtime object covers the runtime sources, the compiler binary (size and
  modification time), the version and `--no-opt`, so editing a `.seto` runtime file or rebuilding the
  compiler is always picked up.
* `--no-opt` / `SETOC_OPT=0` also turn the optimizer off for the runtime, so `tests/run_modes.sh`
  covers the optimized and the plain runtime.

## Runtime mode

In a runtime source the compiler is a systems language with Python syntax. Differences from user code:

* **Raw pointers are integers.** `ptr` is an alias of `u64`. Nothing is owned, dropped, moved or
  counted; there are no strings or lists unless you build them by hand. Use `lit("text")` for the
  address of a string object.
* **Integer types mix.** `ptr`, `i64`, `u64`, `i32`, ... may be combined in expressions, compared and
  passed to each other's parameters; the left operand's type decides signedness and wrapping, as in C.
  64-bit literals may be anything from `-2^63` to `2^64 - 1`.
* **Arithmetic wraps** (no overflow traps), but division by zero still stops with the usual message.
* **The low-level functions** below exist, and only here: in a user program they are an error ("is a
  low-level runtime function; it can only be used in the runtime's own sources") unless the program
  defines a function of the same name, which then works as usual. The same holds for `ptr`, `@export`
  and `@extern`.
* Floats are raw bits in integer registers, as everywhere (a function taking an `f64` receives it in
  `rdi`). Float literals and `+ - * /` work; everything else goes through the `f64_*` functions.
* **Top level:** only definitions and constant globals (below). No code runs at start-up; do it in
  `rt_start` or in the function that needs it.

### Declarations

```text
@export("rt_name")          the function gets this global symbol (System V ABI: arguments in rdi, rsi,
def f(a: i64) -> ptr: ...   rdx, rcx, r8, r9, result in rax); generated code and C++ can call it

@extern("symbol")           declares a function some other object provides (the program's `main`, a C++
def g(a: i64) -> i64:       function, another runtime-mode file); the body is just `pass`
    pass

COUNT: u64 = 0                          a global word; read it anywhere, assign it after `global COUNT`
DIGITS: ptr = table8([48, 49, 50])      a pointer to constant bytes (table16, table32, table64 too)
NAME: ptr = cstr("SETO_DEBUG_LEAKS")    a pointer to a NUL-terminated string
BUF: ptr = zeros(4096)                  a pointer to a zeroed buffer in .bss
```

Globals are global symbols `seto_g_NAME`, so the C++ that remains can reach them:
`extern "C" long seto_g_LIVE;`. All of these are plain words: thread safety is up to the code (use
the atomic functions).

### The low-level functions

All arguments are integers or pointers unless noted; floats are `f64`. Results are `u64` unless noted.

| Function | What it does |
|---|---|
| `load8(p)` `load16(p)` `load32(p)` `load64(p)` | read 1, 2, 4, 8 bytes, zero-extended |
| `loadf64(p)` | read an `f64` |
| `store8(p, v)` `store16` `store32` `store64` | write the low 1, 2, 4, 8 bytes of `v` |
| `storef64(p, x)` | write an `f64` |
| `sext8(v)` `sext16(v)` `sext32(v)` -> `i64` | sign-extend the low 8, 16, 32 bits |
| `memcpy(dst, src, n)` | copy (regions must not overlap): `call rt_mem_copy` |
| `memmove(dst, src, n)` | copy that handles overlap in either direction: `call rt_mem_move` |
| `memset(p, byte, n)` | fill: `call rt_mem_set` |
| `memcmp(a, b, n)` -> `i64` | `0`, or the difference of the first two bytes that differ: `call rt_mem_cmp` |
| `memchr(p, byte, n)` | the address of the first `byte`, or `0`: `call rt_mem_chr` |
| `syscall(nr, a1 ... a6)` -> `i64` | a raw Linux x86-64 system call (1 to 7 arguments); a negative result is `-errno` |
| `atomic_load(p)` `atomic_load32(p)` | load (x86 loads are acquire) |
| `atomic_store(p, v)` `atomic_store32` | sequentially consistent store (`xchg`) |
| `atomic_add(p, v)` `atomic_add32` | `lock xadd`; returns the **old** value |
| `atomic_xchg(p, v)` `atomic_xchg32` | exchange; returns the old value |
| `atomic_cas(p, expected, new)` `atomic_cas32` -> `bool` | compare-and-swap; did it swap? |
| `atomic_cmpxchg(p, expected, new)` `atomic_cmpxchg32` | compare-and-swap; returns the value found |
| `fence()` `cpu_pause()` | `mfence`, `pause` |
| `f64_from_bits(i)` -> `f64`, `f64_bits(x)` -> `i64` | reinterpret |
| `f64_sqrt` `f64_floor` `f64_ceil` `f64_trunc` `f64_round_even` `f64_abs` | one instruction each (`roundsd` needs SSE4.1: the runtime targets x86-64-v2) |
| `f64_to_i64(x)` -> `i64`, `i64_to_f64(i)` -> `f64` | `cvttsd2si` (truncates; out of range gives `i64::MIN`), `cvtsi2sd` |
| `mulhi(a, b)` | the high 64 bits of the unsigned 128-bit product (for Ryu-style float printing, hashing) |
| `bsr(x)` `bsf(x)` `popcnt(x)` | highest set bit, lowest set bit (both undefined for 0), bit count |
| `rdtsc()` | the time-stamp counter |
| `addr_of(f)` | the address of the function `f` |
| `call_ptr(p, a1 ... a6)` -> `i64` | call the function at `p` (System V), result in rax |
| `global_addr(NAME)` | the address of a global (to use it with the atomics) |
| `lit("text")` | the address of an immortal string object holding `text` (data at `+24`) |
| `stack_ptr()` | `rsp` |
| `trap()` | `ud2` |

The memory functions call the SSE2 routines of `runtime/mem.s`, which clobber `rax`, `rcx`, `rdx`, `rsi`,
`rdi` and `xmm0`-`xmm2` (all caller-saved) and use no stack; no generated code touches `rbx`, `rbp` (other
than as the frame pointer), `r12`-`r15`, so System V's callee-saved registers are always preserved and C++
may call into Seto and back freely.

`loadN(p + 16)` and `storeN(p + i * 8, v)` fold the constant and the scaled index into the instruction's
addressing mode (`[rax + 16]`, `[rax + rcx*8]`; scales 1, 2, 4, 8), and a store whose address is made of
plain variables and loads of them evaluates the value first and needs no push and pop. Write the address
as `base + index * scale + constant` to get that.

## The ABI between generated code, Seto runtime and C++

Every Seto function, runtime or not, follows the System V convention: up to six integer arguments in
`rdi rsi rdx rcx r8 r9`, the result in `rax`, `rsp` 16-byte aligned at calls, floats as raw bits in
integer registers. Compiled user functions can therefore be called from the runtime (the compiler
passes the address of a compiled `__str__` in a class descriptor, for instance), and `@export`ed runtime
functions are called by generated code as `call rt_name`.

### Object layouts

Offsets are hard-coded in the code generator (`compiler/src/codegen*`) and in the C++ runtime. Change
one and you change all.

```text
Str     +0 rc    +8 kind=1   +16 len    +24 bytes... NUL
List    +0 rc    +8 kind=2   +16 len    +24 cap   +32 elem tag   +40 data pointer (words)
Tuple   +0 rc    +8 kind=20  +16 n      +24 w[0..n) then the n element tags w[n..2n)
Object  +0 rc    +8 kind=3 (class) or 4 (enum)   +16 descriptor   +24 variant   +32 fields...
Dict    +0 rc    +8 kind=40  +16 len    +24 key tag  +32 value tag  +40 implementation pointer
```

`rc` is `1` for a live object and `-1` for the immortal literals the compiler emits (`rt_drop` skips
them). It is not a reference count: every heap value has exactly one owner and `rc` only marks
"immortal or not". Element tags: `0` int, `1` uint, `2` float, `3` bool, `4` str, `5` list, `6` object,
`7` tuple (tags `>= 4` are heap pointers; see `Ty::tag` in `compiler/src/parser.rs`).

A class or enum descriptor (`.LD_name`, emitted by the compiler):

```text
+0 name  +8 kind  +16 nvariants  +24 variants  +32 str_fn  +40 repr_fn  +48 eq_fn  +56 del_fn
+64 parent  +72 vtable  +80 itable  +88 copy_fn  +96 init_fn
```

### Ownership rules for runtime functions

* A runtime function **borrows** its heap arguments unless its documentation says it takes ownership
  (`rt_list_append` takes the element, `rt_obj_from_rev` takes the fields, ...). It must not free them.
* A heap result is a **fresh, owned** value (an immortal literal never comes back).
* Every heap object created counts as one live object (`seto_g_LIVE`, incremented in `rt_str_alloc` and
  the C++ allocators) and `rt_drop` decrements it; `SETO_DEBUG_LEAKS=1` reports the difference at exit.
  Anything else a function allocates (a temporary buffer) is plain `rt_alloc`/`rt_free` and must be
  freed before it returns.
* Functions of the runtime written in Seto take and return raw words: `ptr`, `i64`. No drop flags, no
  moves.

## Core services

### Memory (`core/mem.seto`)

`rt_alloc(n)`, `rt_calloc(count, size)`, `rt_realloc(p, n)`, `rt_free(p)` and `rt_memcpy`,
`rt_memmove`, `rt_memset`, `rt_memcmp`, `rt_strlen`. Blocks are 16-byte aligned. Design:

* **96 size classes** up to 256 KiB: 16-byte steps up to 1 KiB, then four per doubling. A request is
  rounded up to its class; a freed block goes on its class's free list (LIFO). Memory is not returned to
  the system (like the glibc heap), but blocks are reused immediately.
* Fresh blocks are cut from **1 MiB chunks** from `mmap`. Blocks above 256 KiB get a mapping of their
  own, `munmap`ped on free; `rt_realloc` of those uses `mremap`.
* A 16-byte **header** before each block: its capacity (or the mapping size, with the low bit set) and a
  tag `0xA110C8ED << 32 | class` (`0xF4EEF4EE << 32` once freed). `rt_free` checks the tag, so a double
  free or a wild pointer stops with `seto: free of a pointer that is not an allocated block`.
* **Threads:** the free lists are guarded by a spin lock (atomic exchange), taken only after
  `rt_alloc_set_threaded()` has been called. **Whoever starts the first thread must call it before
  starting it** (the C++ `rt_spawn` does; anything that calls `rt_clone` must too). Single-threaded
  programs take no lock at all, which is what makes the allocator about as fast as glibc's for them.
* **Debug mode** (`SETO_DEBUG_LEAKS` set): freed memory is filled with `0xDD`, so a use after free reads
  garbage instead of stale data, and `rt_alloc_live_blocks()` / `rt_alloc_live_bytes()` count what is
  allocated. There is no AddressSanitizer without libc; this and the leak counter are what is left.
  (`tests/asan.sh` still runs under ASan today by swapping the four allocator entry points for `malloc`.)

Measured against glibc malloc on `bench/` (best of five, release): `class_calls` 0.99x, `fib` 0.97x,
`float_math` 0.99x, `list_ops` 1.05x, `loop_sum` 1.19x (no allocation: noise), `match_heavy` 1.04x,
`nested` 0.98x, `string_build` 0.98x; an allocation-heavy churn program (objects, strings and lists
created and dropped in a loop) takes about 1.4x as long as with glibc. Raising the size classes to
256 KiB was needed for `string_build`, which builds an 80 KB string one byte at a time: with mapped
blocks above 32 KiB it was 13x slower.

### The process (`core/sys.seto`, `start.s`)

* `rt_start(argc, argv, envp)` is the entry (called from `_start` in `start.s`): it saves them, looks at
  `SETO_DEBUG_LEAKS` (leak report and debug mode), runs the program's `main` (`@extern("main")`) and
  exits with its result. `rt_argc()`, `rt_argv()`, `rt_getenv(name)` read them.
* With libc, the C runtime starts the program instead and the C++ static constructor calls
  `rt_init_c(environ)`.
* `rt_write(fd, p, n)` writes all `n` bytes (EINTR and short writes handled); `rt_sys_write` is one
  `write(2)`; `rt_read`, `rt_open`, `rt_close`.
* `rt_exit(code)` runs the leak report when `SETO_DEBUG_LEAKS` asked for it, then `exit_group`.
  `rt_fatal(cstring)` prints `seto: message` to stderr and exits with status 1; `rt_fatal_at(line, msg)`
  adds `line N: `; `rt_die(Str*)` and `rt_panic(Str*)` are the compiler's and the language's stops.
* `rt_leak_report()` prints `seto: leaked N object(s)` when `seto_g_LIVE` plus the optional hook
  (`rt_set_leak_hook(f)`: the concurrency runtime's own live count) is not zero.

### Strings and printing (`core/print.seto`)

`rt_str_alloc(n)` (a string of `n` bytes, NUL after them, counted as a live object),
`rt_print_str`, `rt_print_int`, `rt_print_uint`, `rt_print_bool`, each as a single `write` so lines from
different threads never mix.

### Hand-written assembly (`mem.s`, `fast.s`, `thread.s`, `start.s`)

`mem.s` and `fast.s` are appended to the assembly of the Seto runtime (`compile_runtime_sources`), so they
are always linked and `--emit-runtime` shows them.

* **`mem.s`** is what the memory intrinsics call. Small sizes use two overlapping loads and stores (every
  load comes before the first store, which is what makes the small cases of `memmove` safe), sizes up to 511
  bytes copy 16 bytes at a time, and from 512 bytes `rep movsb` takes over, after copying a head so that the
  destination is 64-byte aligned (measured at 40 KB: as fast as glibc's `memcpy`; a bare `rep movsb` was
  10% slower and a 64-byte SSE loop 40% slower). `memcmp` and `memchr` compare 16 bytes at a time.
  `rep movsb` costs about 25 cycles to start, `repe cmpsb` and `repne scasb` look at one byte at a time,
  which is why the intrinsics no longer use them. `tests/runtime/mem_routines.seto` checks every routine
  against byte loops for every size around each boundary, several alignments, both overlap directions and
  guard bytes around the destination.
* **`fast.s`** has the common path of `rt_list_get` (0 <= i < len), `rt_list_append` (not full) and the
  length of a list, string or dict; everything else jumps to the Seto function of the same job
  (`rt_list_get_slow`, `rt_list_grow`). The code generator has no inlining and gives every function a stack
  frame with all its parameters spilled, which about doubled the cost of these three-line functions in
  `bench/list_ops` and `bench/match_heavy`; the assembly versions are as fast as the C++ they replaced.
  When the generator can inline small functions or keep parameters in registers, delete this file.

### The byte buffer (`core/buf.seto`)

Everything that builds text a piece at a time uses a buffer instead of `std::string`. A buffer is a
24-byte header from `rt_alloc` (`data +0`, `len +8`, `cap +16`) whose bytes grow by doubling. It is not a
Seto object: it is never counted as live and never dropped by `rt_drop`; finish it or free it.

```text
b = rt_buf_new(64)                     b = rt_buf_new(16)
rt_buf_append_cstr(b, lit("x = ") + 24)    ...
rt_buf_append_int(b, 42)
s = rt_buf_finish(b)                   # an owned string "x = 42"; the buffer is gone
```

`rt_buf_new(cap)`, `rt_buf_reserve(b, n)`, `rt_buf_len`, `rt_buf_data`, `rt_buf_push8(b, byte)`,
`rt_buf_append(b, p, n)`, `rt_buf_append_str(b, str)`, `rt_buf_append_cstr(b, cstr)`,
`rt_buf_append_fill(b, byte, n)`, `rt_buf_append_int`, `rt_buf_append_uint`, `rt_buf_append_hex2`,
`rt_buf_finish(b) -> Str*`, `rt_buf_free(b)`, and `rt_buf_cstr(b)` (a NUL after the text, for handing a
message to `rt_fatal`).

### Objects, lists, strings, dicts (`core/objects.seto`, `strings.seto`, `lists.seto`, `dict.seto`)

The object model of "Object layouts" above, in Seto: `rt_drop` (recursive, calls `__del__`), `clone`
(deep, honours `__copy__`), `eq` (honours `__eq__`) and `repr` (honours `__str__` and `__repr__`) for
strings, lists, tuples, class instances, enum variants and dicts; the literals' constructors
(`rt_list_from_rev`, `rt_tuple_from_rev`, `rt_obj_from_rev`, `rt_dict_from_rev`) and all the list, tuple,
string and dict operations the compiler calls. `rt_list_new(cap, tag)` and `rt_list_append(l, v)` are what
a function of the runtime uses to build a list (the C++ that is left reaches them through
`list_alloc` / `list_push` in `rt.cpp`).

* **Drop is depth-bounded.** `rt_drop` recurses for the first 512 levels of a structure and parks anything
  deeper on a heap worklist (`drop_park`, emptied by `drop_drain` after the recursion has unwound), so a
  chain of millions of nested objects drops with constant stack (`tests/run-pass/deep_drop.seto`). A compiled
  frame is two to three times the size of the C++ one, and the old recursive drop overflowed the stack at
  50,000 levels where the C++ one survived 100,000. `__del__` runs in depth-first order up to the bound.
  `clone`, `eq` and `repr` are still plainly recursive: they fail on structures a few tens of thousands of
  levels deep, as the C++ ones did (somewhat earlier).
* **Printing:** `rt_print_*` writes the whole line with one `write`, so lines from threads do not mix;
  `rt_write_*` is the same without the newline (for `print(a, b, sep=..., end=...)`).
* **Sorting:** `rt_list_sort` is a stable bottom-up merge sort over the list's words; the comparison is a
  function called through `call_ptr(cmp, a, b, ctx)` (`cmp_val` with the element tag as `ctx`). Only
  integers, floats and strings are ordered; anything else stops with `these items cannot be ordered`.
* **Dict:** insertion ordered, open addressing with linear probing over four word arrays (`keys`, `vals`,
  `alive`, `table`) that live in a 64-byte implementation block (layout in the file's header), compacted
  when the table is half full.
* **Float text** is still C++ (`rt_str_from_float`): the repr of a float asks for it through `@extern`.

### Pitfalls of the dialect (found while porting)

* `load64(p)` is `u64`, so `i = load64(p) - 1` makes `i` unsigned and `while i >= 0` never ends. A variable
  takes the type of its first assignment: write `n = i64(load64(p))` when `n` takes part in signed
  arithmetic or counts down. Function parameters declared `i64` are signed.
* Do not rely on the peephole optimizer for correctness. The test suite runs with it on and off (`./x modes`):
  generated code that works only optimized is a bug (an early version of the address folding used `rcx`,
  which the unoptimized `x + 24` also uses, and broke every tuple).
* `while True:` is not understood as "never falls through": a function that ends in one needs a result
  variable and a `return` after the loop.
* Top-level names are global symbols (`seto_g_NAME`), also in test programs: do not reuse a name from
  `core/*.seto` (`LIVE`, `SCRATCH`, ...). Do not keep scratch state in globals that threads can reach.

### Starting a thread (`thread.s`)

`rt_clone(fn, arg, stack_top, flags)` creates a thread running `fn(arg)` on the stack ending at
`stack_top` and returns its id (or `-errno`). When `fn` returns, only that thread exits. For a thread of
the current process use flags `0x50F00` (`CLONE_VM|FS|FILES|SIGHAND|THREAD|SYSVSEM`); add
`CLONE_CHILD_CLEARTID` (`0x200000`) with a futex word to wait for it. This is the primitive the
concurrency port builds on; `tests/runtime/allocator_threads.seto` shows it in use.

## Adding a runtime function

1. Write it in the right `runtime/core/*.seto` file (or a new one: add it to `RT_SETO` in
   `compiler/src/main.rs`), with `@export("rt_name")` if generated code or C++ calls it.
2. Take and return raw words. Get memory from `rt_alloc`, pointers to string data from `+24`.
3. If the compiler should call it, add its signature to the built-in tables (`std_sig` in
   `compiler/src/codegen/stdlib.rs` for library functions, the code generator for the rest) and delete
   the C++ definition of the same name: two definitions of one symbol do not link.
4. Test it from a runtime-mode program in `tests/runtime/` (below) and through a normal program in
   `tests/run-pass/`.
5. `./x test` and `./x asan` must stay green, with the optimizer on and off (`./x modes`).

## Testing

* `tests/runtime/*.seto` are runtime-mode programs (`setoc --runtime --no-libc`): they use only the
  runtime, linked with `ld` (`tests/run.sh` sets `SETO_LD_FLAGS=--unresolved-symbols=ignore-all`: a few
  functions of the Seto runtime, such as the repr of a float, still call C++ that these programs do not
  link; they resolve to address 0 and are never called. Drop the flag when the last C++ is gone), and
  print `ok    name` lines compared with the `.out` file. They run twice, normally and with `SETO_DEBUG_LEAKS=1` (debug mode). A file whose first line is
  `# expect: message` must stop with that message instead. `tests/runtime/lib/rtest.seto` has the helpers.
  They cover each intrinsic, the process services, the allocator (every size class, patterns that
  survive, alignment, no overlap, reuse, realloc growth and shrinkage, calloc, large blocks, a double
  free, out of memory), the allocator from six threads started with `rt_clone`, the byte buffer (`buf.seto`),
  list sorting (every size around the merge boundaries, random, sorted, reversed and equal input, unsigned
  and float items, stability) and the list methods, and the dict (20000 keys, removals and reinsertion,
  string keys that are different objects, list values, repeated literal keys, clone and equality).
* `tests/compile-fail/lowlevel_*.seto` check that a user program cannot use the low-level layer;
  `tests/run-pass/lowlevel_names_are_free.seto` that a program may use those names for its own functions.
* The existing suite (`tests/run-pass`, `tests/modules`, ...) runs against the ported pieces unchanged:
  each port must leave it passing byte for byte, leak counter included.

## Porting guide

What is left in C++, per file, with the libc or C++ facility each function uses and what replaces it.
`./x test` must pass after every step (the mixed state is fine: ported functions are exported from Seto
and the C++ simply stops defining them). Work from the leaves up.

### Shared building blocks to write first

* **`core/buf.seto`: a growable byte buffer** (`buf_new`, `buf_push8`, `buf_append(p, n)`,
  `buf_append_int`, `buf_finish -> Str*`) on top of `rt_alloc`/`rt_realloc`. Every `std::string` used to
  build text (repr of lists/tuples/objects/dicts, `join`, `replace`, formatting) becomes this.
* **Decimal formatting of integers** (`u64_to_buf` in `core/print.seto` is the start) replaces
  `snprintf("%ld")`/`"%lu"`.
* **A merge sort** over words with a comparison callback (`call_ptr`) replaces `std::stable_sort`.
* **`rt_alloc`-based growable arrays** replace `std::vector` (the dict and the concurrency runtime).

### `rt.cpp` and `stdlib_rt.cpp` (what is left)

The objects, tuples, lists, strings and dict are ported (see above): `rt_drop`, the `rt_obj_*`, `rt_tuple_*`,
`rt_list_*`, `rt_str_*` families, the string and list methods, `rt_write_*` (except the float one) and the
dict, together with their C++ files' helpers (`std::string`, `std::vector`, `std::stable_sort`).
`dict_rt.cpp` is gone. What is still C++:

| Functions | C++ facility | Replace with |
|---|---|---|
| `rt_print_float` `rt_write_float` `rt_str_from_float` `fmt_float` | `snprintf("%.*e")`, `strtod`, `std::string`, `isnan`, `signbit`, `atoi` | **shortest round-trip printing** laid out like Rust's `{:?}` (`2.0`, `1e16`, `1.5e-7`, `-0.0`, `NaN`, `inf`): Ryu (needs `mulhi`) or Grisu with a fallback; it must reproduce the current ties-round-up rule (see the comment in `fmt_float`). The repr of a float in `objects.seto` calls `rt_str_from_float`, so nothing else changes. |
| `rt_float_rem` | `fmod` | exact `fmod` on the bits (align exponents, subtract) |
| `rt_f2i` `rt_u64_to_f64` | `ldexp`, `isnan` | bit tests and `f64_to_i64`; exact for the unsigned range |
| `rt_str_to_int` `rt_str_to_float` `rt_parse_int_ok/_val` `rt_parse_float_ok/_val` | `strtol`, `strtod`, `errno` | own integer parser (overflow detection as C's `strtol` does, `fatal("invalid literal for int()")`), own float parser (Eisel-Lemire with a big-integer fallback so it rounds correctly) |
| math: `rt_sqrt floor ceil round trunc sin cos tan asin acos atan exp log log10 log2 pow atan2 hypot fabs` (the `F1`/`F2` macros) | libm | `f64_sqrt` / `f64_floor` / `f64_ceil` / `f64_trunc` are single instructions; `round` is half away from zero (not `round_even`); the transcendental ones need fdlibm-style implementations. **Compare with glibc over a large sample**: tests print these values to 17 digits |
| `rt_gcd rt_ipow rt_rand_seed rt_rand_int` | `__int128` (inline) | straight port (xorshift state in a global) |
| `rt_time_ms` `rt_sleep_ms` | `gettimeofday`, `usleep` | `clock_gettime` (228), `nanosleep` (35) |
| `rt_args` | `fopen("/proc/self/cmdline")`, `std::string` | `rt_argc()` / `rt_argv()` |
| `rt_rl_next rt_io_take` | `getline`, `free` (libc), `std::string g_io` | a buffered read loop on fd 0 with `rt_read`; a global `buf.seto` buffer |
| `rt_file_read rt_file_write` | `fopen`, `fread`, `fwrite`, `fclose`, `strerror` | `open` 2, `read`, `write`, `close`; **a table of the `strerror` messages** the tests and users see (`No such file or directory`, ...): index by errno |
| `rt_env_get` | `getenv` | `rt_getenv` |
| `rt_tcp_open` | `getaddrinfo`, `socket`, `fcntl`, `connect`, `poll`, `getsockopt`, `close`, `freeaddrinfo`, `errno` | raw syscalls: `socket` 41, `fcntl` 72 (`O_NONBLOCK`), `connect` 42, `poll` 7, `getsockopt` 55, `close` 3; **a resolver of our own**: numeric addresses, then `/etc/hosts`, then a UDP query (A, then AAAA) to the first `nameserver` of `/etc/resolv.conf` (one retry, 1 s timeout) |
| `LeakInit` (static constructor), `rt_init_c`, `rt_set_leak_hook` | `atexit`, `environ` | disappears: `rt_start` does it |

The remaining C++ builds strings and lists through `str_alloc` / `mkstr` / `list_alloc` / `list_push`, which
are one-line shims over `rt_str_alloc`, `rt_list_new` and `rt_list_append`.

### `conc.cpp` (242 lines)

| Functions | C++ facility | Replace with |
|---|---|---|
| `rt_spawn rt_task_join rt_wait_all` | `pthread_create`, `pthread_join`, `std::vector<Task*>`, `std::mutex` | `rt_clone` (flags `0x50F00 \| CLONE_CHILD_CLEARTID`), a stack from `mmap` (with a guard page) per task, the child's tid word as a futex that `join` waits on; **call `rt_alloc_set_threaded()` before the first clone** |
| `rt_chan_open release send recv try_recv word len close closed` | `std::mutex`, `std::condition_variable`, `std::deque` | a futex-based mutex and condition variable (words + syscall 202: `FUTEX_WAIT`/`FUTEX_WAKE`), a ring buffer |
| `rt_atomic_open release add get` | `std::atomic` | `atomic_add`, `atomic_load` |
| `fatal_c` | `std::exit` | `rt_fatal` |
| `rt_conc_live` | `std::atomic` | a global counter; register it with `rt_set_leak_hook` or fold it into `seto_g_LIVE` |

The program's `main` calls `rt_wait_all` before dropping its globals (code generator): keep it.

### `fmt.cpp` (160 lines)

`rt_fmt_int` (`{:>8}`, `{:08d}`, `{:x}`, `{:b}`, ... with fill, align, width, flags), `rt_fmt_float`
(`{:.2f}`, `{:e}`, ...), `rt_fmt_str`, `rt_fstr_join`, `rt_print_args`. Uses `snprintf` for integers and
floats: integers are radix conversion plus padding (straight port); fixed and scientific float
formatting need **exact decimal expansion with correct rounding** (a small big-integer or Ryu's
`d2fixed`), shared with the shortest printer in `rt.cpp`.

### The last step

When no C++ is left: delete `rt.cpp`, `stdlib_rt.cpp`, `conc.cpp`, `fmt.cpp` and the
`g++` branch of `link` in `compiler/src/main.rs`, make `--no-libc` the only mode, remove
`rt_init_c`/`rt_set_leak_hook` and the allocator shim of `tests/asan.sh` (there is no ASan without libc:
drop `tests/asan.sh` or keep only a UBSan-free variant; the debug mode and the leak counter replace
it), and run `./x all`.

### Suggested split between forks

1. **Objects and containers**: done (`buf.seto`, `objects.seto`, `strings.seto`, `lists.seto`, `dict.seto`).
2. **Numbers** (float printing and parsing, `fmt.cpp`, libm, integer parsing).
3. **Concurrency and time** (`conc.cpp`, `rt_clone` users, futexes, `rt_time_ms`, `rt_sleep_ms`).
4. **I/O and network** (`rt_rl_next`, files, `strerror`, `rt_tcp_open` with the resolver).

They touch different files, so they merge cleanly; the shared contracts are the ABI and layouts above,
`seto_g_LIVE` for the leak count, `rt_alloc_set_threaded()` before any thread, and `buf.seto` (fork 1
owns it; the others may call its functions once it lands, or write the little they need privately).
