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
  core/bignum.seto     bignums (32-bit limbs) for exact float conversion
  core/dtoa.seto       float -> text: shortest digits and exact fixed/exp digits
  core/strtod.seto     text -> float and integer (strtod, strtol), Eisel-Lemire fast path
  core/num.seto        integer text, f2i, fmod, gcd, ipow, random numbers, the clock
  core/fmt.seto        the f-string formatter, print(a, b, sep=, end=)
  core/math.seto       libm in double-double arithmetic (+ math_tables.seto, strtod_table.seto: generated)
  start.s              _start (only for programs linked without libc)
  thread.s             rt_clone, the way to start a thread
  rt.cpp, stdlib_rt.cpp, dict_rt.cpp, conc.cpp     the C++ that is left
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
| `memcpy(dst, src, n)` | `rep movsb` (regions must not overlap) |
| `memmove(dst, src, n)` | copy that handles overlap in either direction |
| `memset(p, byte, n)` | fill |
| `memcmp(a, b, n)` -> `i64` | `0`, or the difference of the first two bytes that differ |
| `memchr(p, byte, n)` | the address of the first `byte`, or `0` |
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

`rep movsb`, `std`/`cld` and the `rep` family clobber `rcx`, `rsi`, `rdi` (all caller-saved); no
generated code touches `rbx`, `rbp` (other than as the frame pointer), `r12`-`r15`, so System V's
callee-saved registers are always preserved and C++ may call into Seto and back freely.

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

### Numbers (`core/num.seto`, `bignum`, `dtoa`, `strtod`, `fmt`, `math`)

No libc: every conversion between numbers and text, and the math library, is Seto code.

* **Float -> text** (`dtoa.seto`, exported `rt_float_text`, `rt_str_from_float`, `rt_print_float`,
  `rt_write_float`). The digits come from exact bignum arithmetic (`bignum.seto`: 32-bit limbs, one per
  64-bit word). The *shortest* string that reads back as the same double is generated Steele-White /
  Burger-Dybvig style (boundaries are inclusive when the mantissa is even, the gap below a power of two is
  half the gap above); among the shortest strings the closest wins and an exact tie rounds up. The layout
  is Rust's `{:?}`: positional for `1e-4 <= |x| < 1e16`, `1e16` / `1.5e-7` otherwise, `2.0`, `-0.0`, `NaN`,
  `inf`. `rt_float_text(bits, buf)` writes into a 40-byte buffer for C++ that still needs the text.
  Because the generator is exact, it prints Rust's digits also for the powers of two, where the C++
  printer it replaces (fewest digits that round-trip *at the nearest p-digit decimal*) was sometimes one
  digit too long: 46 of 10052 test values, e.g. `7.1202363472230444e-307` against Rust's
  `7.120236347223045e-307`.
* **Exact fixed and exponent digits** (`dt_gen`, modes 1 and 2): the digits of `{:.Nf}` and `{:.Ne}`
  with correct rounding (ties to even) of the exact binary value, any precision; `fm_fast_fixed`
  (`fmt.seto`) does `{:.Nf}` without a bignum when `|v| < 2^53` and `N <= 19`, in exact 128-bit integer
  arithmetic.
* **Text -> float** (`strtod.seto`, `rt_strtod(p, n, out)`, `rt_str_to_float`, `rt_parse_float_*`): C's
  `strtod` syntax (white space, sign, `inf`, `infinity`, `nan`, `nan(...)`, hex floats) and always the
  nearest double. Three paths: Clinger (mantissa below 2^53, power of ten up to 22: one multiplication),
  `sd_fast` (Eisel-Lemire's idea with a table of 128-bit powers of five, `strtod_table.seto`, with its own
  error analysis: it answers unless the rounding is within 3 units of half-way) and `sd_slow` (exact
  bignum division, up to 800 digits plus a sticky bit). `rt_str_to_int` / `rt_parse_int_*` are `strtol`.
  *Behaviour changes*: `int("   ")` and `float("   ")` (only spaces) used to return 0 by accident and now
  stop with `invalid literal for int()`/`float()`, as Python does.
* **Formatting** (`fmt.seto`): `rt_fmt_int`, `rt_fmt_float`, `rt_fmt_str`, `rt_fstr_join`,
  `rt_print_args`, byte for byte what `fmt.cpp` did (fill, alignment, width, `0` padding, `,` grouping,
  `+`, `x X b o`, `nan`/`inf` as printf writes them). Width and precision count UTF-8 characters.
  Precision is capped at 1,000,000 digits (the C++ silently truncated its output at 511 bytes).
* **Integers** (`num.seto`): `rt_str_from_int/uint`, `rt_write_int/uint`, `rt_int_text`/`rt_uint_text`
  (for C++), `rt_f2i` and `rt_u64_to_f64` (the saturating `as` casts), `rt_float_rem` (an exact `fmod` by
  shifting and subtracting mantissas), `rt_gcd`, `rt_ipow` (square-and-multiply with exact overflow
  detection; wrapping mode computes mod 2^64), `rt_rand_seed/int` (xorshift), `rt_time_ms`
  (`clock_gettime`). `rt_num_release(s)` frees a string and counts it as dropped, for runtime-mode tests.
* **libm** (`math.seto`: `rt_sin cos tan asin acos atan atan2 exp log log2 log10 pow hypot sqrt floor ceil
  trunc fabs round`). Everything is computed in *double-double* arithmetic (an unevaluated sum `hi + lo`,
  about 106 bits; `two_sum` and Veltkamp splitting, no FMA needed), so the result is the correctly rounded
  double except when the exact value is within about 2^-100 of a rounding boundary. exp reduces by
  `ln 2` and sums the Taylor series; log is `2 atanh((m-1)/(m+1))` plus `e ln 2`; sin and cos reduce
  by `pi/2` (Cody-Waite with four 33-bit pieces below `|x| = 10^6`, Payne-Hanek with 1280 bits of
  `2/pi` above), asin/acos/atan2 are built on atan (three half-angle steps then a series), pow is
  `exp(y log x)` in double-double (square-and-multiply for small integer exponents), hypot scales and
  uses a double-double square root. Subnormal results are rounded once (`lm_scale_dd`). Special values
  follow C99 Annex F (signed zeros, `pow(-1, +-inf) = 1`, `pow(x, +-0) = 1`, domain errors give the default
  NaN). The series tails are summed in plain double where they are below 2^-52 of the result.
  The constants and coefficients are generated, not typed (`tools/fuzz/gen_math_consts.py`,
  `gen_strtod_table.py`).

Accuracy, measured with `tools/fuzz/math_diff.py 8000 21` (glibc 2.41 through `ctypes`, plus exact decimal
references for a subsample), over each function's whole domain, tiny and huge arguments, the neighbourhood
of multiples of pi/2, of 1 and of the overflow and underflow limits, and the special values:

| function | samples | differs from glibc | by more than 1 ulp | checked against the exact value | ours wrong | glibc wrong |
|---|---|---|---|---|---|---|
| sin | 8028 | 12 | 0 | 594 | 0 | 1 |
| cos | 8028 | 4 | 0 | 595 | 0 | 0 |
| tan | 8028 | 8 | 0 | 595 | 0 | 0 |
| asin | 8028 | 5 | 0 | 493 | 0 | 1 |
| acos | 8028 | 6 | 0 | 472 | 0 | 0 |
| atan | 8028 | 3 | 0 | 595 | 0 | 0 |
| exp | 8028 | 6 | 0 | 578 | 0 | 1 |
| log | 8035 | 0 | 0 | 592 | 0 | 0 |
| log2 | 8035 | 4 | 0 | 592 | 0 | 0 |
| log10 | 8035 | 523 | 0 | 592 | 0 | 35 (glibc's log10 is not correctly rounded) |
| pow | 8055 | 3 | 0 | 543 | 0 | 0 |
| atan2 | 8055 | 2 | 0 | 543 | 0 | 0 |
| hypot | 8055 | 13 | 0 | 579 | 0 | 0 |
| fmod | 8055 | 0 | 0 | exact | 0 | 0 |
| sqrt floor ceil trunc fabs round | 8028 each | 0 | 0 | exact | 0 | 0 |

Every function is within 1 ulp of glibc on every sample, and ours is the correctly rounded double on every
sample that was checked against the exact value (glibc itself is off by one ulp on a few).

Speed (`bench/runtime/run.sh`, release, seconds; old = the C++/glibc runtime before this port):
float printing 1.16 vs 3.47 (3x faster: the old printer ran snprintf and strtod up to 17 times), float
parsing 0.037 vs 0.044, `{:.3f}`/`{:e}`/`{:>8}` formatting 0.44 vs 0.28 (`{:e}` still uses the bignum
path), libm 1.5 vs 0.017: **about 1 microsecond per transcendental call against 25 ns for glibc**. That
is the price of exact rounding in a stack-machine code generator without FMA; a Ziv-style fast path
(a table-driven double evaluation with an error bound, double-double only when the rounding is close)
would recover most of it.

Differential tools (all need the built `setoc`, and python3; none run in CI because they are long):
`tools/fuzz/math_diff.py [n] [seed] [functions]` (libm), `parse_diff.py [n] [seed]` (strtod and the
printer, against Python's `float` and `repr`), `fmt_diff.py [n] [seed]` ({:.Nf}/{:e} against Python's `%`).
The committed tests are generated by `tools/fuzz/gen_float.py` (Rust, Python and the reference C++
`ref_numfmt.cpp` as oracles) and `gen_math.py`.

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
  runtime, linked with `ld`, and print `ok    name` lines compared with the `.out` file. They run
  twice, normally and with `SETO_DEBUG_LEAKS=1` (debug mode). A file whose first line is
  `# expect: message` must stop with that message instead. `tests/runtime/lib/rtest.seto` has the helpers.
  They cover each intrinsic, the process services, the allocator (every size class, patterns that
  survive, alignment, no overlap, reuse, realloc growth and shrinkage, calloc, large blocks, a double
  free, out of memory) and the allocator from six threads started with `rt_clone`.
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

### `rt.cpp` (784 lines, plus `stdlib_rt.cpp` and `dict_rt.cpp`, which it `#include`s)

Static helpers used everywhere: `list_alloc`, `list_push`, `obj_alloc`, `tuple_alloc`, `val_eq`,
`clone_val`, `repr_val` (these use `std::string`), `tag_heap`, `ext_drop`/`ext_clone`/`ext_eq`/`ext_repr`
(hooks for the dict). Port these first (as exported Seto functions) and the rest follows.

| Functions | C++ facility | Replace with |
|---|---|---|
| `rt_drop` | recursion over the descriptor | straight port (layouts above); keep `seto_g_LIVE` accounting |
| `rt_obj_from_rev` `rt_obj_new` `rt_obj_new_dyn` `rt_itable` `rt_implements` `rt_isinstance` `rt_obj_clone` `rt_obj_eq` `rt_print_obj` `rt_str_from_obj` | `malloc`(done), `std::string` | straight port; repr via `buf.seto` |
| `rt_tuple_from_rev` `rt_tuple_clone` `rt_tuple_eq` `rt_print_tuple` `rt_str_from_tuple` | `std::string` | `buf.seto` |
| `rt_list_*` (`from_rev append len get addr set pop slice concat eq contains clone`) `rt_str_from_list` `rt_print_list` | `memcpy`/`memcmp`, `std::string` | intrinsics, `buf.seto` |
| `rt_str_*` (`index contains len eq concat slice clone`) `rt_str_from_bool` (`rt_str_from_int/uint` are in `core/num.seto`) | `memcmp`, `memchr` | intrinsics, `u64_to_buf` |
| `rt_sleep_ms` | `usleep` | `nanosleep` (syscall 35) |
| `rt_tcp_open` | `getaddrinfo`, `socket`, `fcntl`, `connect`, `poll`, `getsockopt`, `close`, `freeaddrinfo`, `errno` | raw syscalls: `socket` 41, `fcntl` 72 (`O_NONBLOCK`), `connect` 42, `poll` 7, `getsockopt` 55, `close` 3; **a resolver of our own**: numeric addresses, then `/etc/hosts`, then a UDP query (A, then AAAA) to the first `nameserver` of `/etc/resolv.conf` (one retry, 1 s timeout) |
| `LeakInit` (static constructor), `rt_init_c`, `rt_set_leak_hook` | `atexit`, `environ` | disappears: `rt_start` does it |

### `stdlib_rt.cpp` (560 lines)

| Functions | C++ facility | Replace with |
|---|---|---|
| `rt_str_upper lower capitalize strip lstrip rstrip startswith endswith find rfind count replace split split_ws splitlines join isupper islower ljust rjust zfill repeat`, `rt_list_repeat` | `std::string`, `toupper`/`tolower`/`isupper`/`islower`, `memcmp` | ASCII tables (`table8`), `buf.seto`, `memcmp` |
| `rt_ord rt_chr` | none | straight port |
| `rt_args` | `fopen("/proc/self/cmdline")` | `rt_argc()` / `rt_argv()` |
| `rt_rl_next rt_io_take` | `getline`, `free` (libc), `std::string g_io` | a buffered read loop on fd 0 with `rt_read`; a global `buf.seto` buffer |
| `rt_file_read rt_file_write` | `fopen`, `fread`, `fwrite`, `fclose`, `strerror` | `open` 2, `read`, `write`, `close`; **a table of the `strerror` messages** the tests and users see (`No such file or directory`, ...): index by errno |
| `rt_env_get` | `getenv` | `rt_getenv` |
| `rt_write_bool/str/list/obj` (print without a newline; `rt_write_int/uint/float` are in `core/num.seto`) | `std::string`, `snprintf` | the same helpers as `rt_print_*` |
| `rt_list_sort sorted reverse reversed clear insert remove pop_at index count extend min max sum_int sum_float` | `std::stable_sort`, `std::reverse` | merge sort, loops; keep the exact error messages (`min() of an empty list`, ...) |

### `dict_rt.cpp` (249 lines)

`DictImpl` is four `std::vector`s and a `new`/`delete`: replace with four word arrays managed with
`rt_alloc`/`rt_realloc` (the layout of `Dict` at `+40` points at the implementation, which can simply
become a Seto-defined struct). `mix64`, `hash_key` and the probing are pure arithmetic (straight port).
Functions: `rt_dict_from_rev len has get set take keys values clear clone eq`, `rt_write_dict`,
`rt_print_dict`, `rt_str_from_dict`. repr uses `std::string` (`buf.seto`).

### `conc.cpp` (242 lines)

| Functions | C++ facility | Replace with |
|---|---|---|
| `rt_spawn rt_task_join rt_wait_all` | `pthread_create`, `pthread_join`, `std::vector<Task*>`, `std::mutex` | `rt_clone` (flags `0x50F00 \| CLONE_CHILD_CLEARTID`), a stack from `mmap` (with a guard page) per task, the child's tid word as a futex that `join` waits on; **call `rt_alloc_set_threaded()` before the first clone** |
| `rt_chan_open release send recv try_recv word len close closed` | `std::mutex`, `std::condition_variable`, `std::deque` | a futex-based mutex and condition variable (words + syscall 202: `FUTEX_WAIT`/`FUTEX_WAKE`), a ring buffer |
| `rt_atomic_open release add get` | `std::atomic` | `atomic_add`, `atomic_load` |
| `fatal_c` | `std::exit` | `rt_fatal` |
| `rt_conc_live` | `std::atomic` | a global counter; register it with `rt_set_leak_hook` or fold it into `seto_g_LIVE` |

The program's `main` calls `rt_wait_all` before dropping its globals (code generator): keep it.

### `fmt.cpp`, the number parts of `rt.cpp` and `stdlib_rt.cpp`

Done: see *Numbers* above (`core/num.seto`, `dtoa`, `strtod`, `fmt`, `math`). `fmt.cpp` is gone. What remains of the
C++ calls into them through `rt_float_text`, `rt_int_text` and `rt_uint_text`.

### The last step

When no C++ is left: delete `rt.cpp`, `stdlib_rt.cpp`, `dict_rt.cpp`, `conc.cpp` and the
`g++` branch of `link` in `compiler/src/main.rs`, make `--no-libc` the only mode, remove
`rt_init_c`/`rt_set_leak_hook` and the allocator shim of `tests/asan.sh` (there is no ASan without libc:
drop `tests/asan.sh` or keep only a UBSan-free variant; the debug mode and the leak counter replace
it), and run `./x all`.

### Suggested split between forks

1. **Objects and containers** (`rt.cpp` drop/clone/eq/repr for objects, tuples, lists, strings; the
   string methods of `stdlib_rt.cpp`; `buf.seto`; `dict_rt.cpp`).
2. **Numbers** (float printing and parsing, `fmt.cpp`, libm, integer parsing): done.
3. **Concurrency and time** (`conc.cpp`, `rt_clone` users, futexes, `rt_time_ms`, `rt_sleep_ms`).
4. **I/O and network** (`rt_rl_next`, files, `strerror`, `rt_tcp_open` with the resolver).

They touch different files, so they merge cleanly; the shared contracts are the ABI and layouts above,
`seto_g_LIVE` for the leak count, `rt_alloc_set_threaded()` before any thread, and `buf.seto` (fork 1
owns it; the others may call its functions once it lands, or write the little they need privately).
