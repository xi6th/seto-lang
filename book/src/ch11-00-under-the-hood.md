# Under the Hood

Keep a one-line Seto program on hand here. You'll follow that same line through the compiler,
the executable and the runtime, so each new layer has a familiar piece of source to come back
to.

Every other chapter of this book treats Seto as a language: what you can write and what it means. This
chapter opens the box. It explains what the machine actually does when you run `seto hello.seto`, from
the first byte the compiler reads to the last system call the program makes.

You do not need any of this to write Seto programs. It is here for three reasons:

* **To trust the language.** Seto promises no garbage collector, no hidden threads and no interpreter.
  The promise is easier to believe once you have seen the machine code and the handful of system calls
  that back it.
* **To debug and tune.** When a program is slower than you expect or stops with an unfamiliar message, you
  can look at what the compiler generated and ask the runtime what it is holding.
* **To contribute.** The compiler and the runtime are ordinary programs in this repository, and the
  chapters that follow are the map.

## The whole system on one page

Two programs cooperate. The **compiler**, `setoc`, turns your `.seto` file into x86-64 assembly. The
**runtime** is a library of functions that this assembly calls for everything that is not plain
arithmetic: memory, strings, lists, printing, threads, files, the network. The runtime is written in Seto
too, and `setoc` compiles it with the same code generator. The GNU tools `as` and `ld` do the last two
steps.

```text
                        your program                         the runtime
                        ------------                         -----------
                        hello.seto                    runtime/core/*.seto  (Seto)
                            |                         runtime/*.s          (assembly)
                            v                                  |
                  +--------------------+                       v
                  |  setoc             |             +--------------------+
                  |  lexer -> parser   |             |  setoc --runtime   |   once, then cached
                  |  -> check + emit   |             |  (embedded in the  |
                  |  -> optimizers     |             |   compiler binary) |
                  +--------------------+             +--------------------+
                            |  assembly text                   |  assembly text
                            v                                  v
                           as  ---> prog.o              as  ---> rtseto.o, start.o, thread.o
                            \                                 /
                             +-----------  ld  --------------+
                                   -static -nostdlib
                                          |
                                          v
                              hello  (one static ELF file:
                              no libc, no loader, no interpreter)
```

At run time there is only the executable and the kernel:

```text
kernel  ->  _start  ->  rt_start  ->  your top-level code (main)  ->  rt_exit  ->  exit_group
            (start.s)   (sys.seto)    (compiled from hello.seto)
                            \_______ calls rt_alloc, rt_print_str, rt_drop, ... as it goes ______/
```

There is no virtual machine and nothing is interpreted: after `ld` finishes, the file contains the
instructions the CPU will execute, and nothing else is needed to run it.

## A small program, followed all the way down

Take this program:

```seto
names = ["ada", "grace"]
for n in names:
    print("hello, " + n)
```

It prints:

```text
hello, ada
hello, grace
```

Here is what happened, in order. The numbers refer to the pages of this chapter that explain each step.

1. **`seto` ran `setoc`** (page 4). The lexer cut the text into tokens and turned the indentation into
   explicit block markers. The parser built a tree. The checker walked the tree once, checked every type and
   every ownership rule, and wrote assembly as it went.
2. **The optimizers rewrote the assembly** (page 5): a pass over the instructions, then a register
   allocator. This program has no numeric hot loop, so the changes are small.
3. **`as` and `ld` made an executable** (pages 1 and 6). The runtime object was already cached from an
   earlier compile, so only the program itself was assembled.
4. **The kernel started the process** at `_start` (page 1). The start-up code saved the arguments and
   called `rt_start`, which looked at the environment and jumped into the compiled program.
5. **The program called the runtime** (pages 1 and 2). The list literal became one call to
   `rt_list_from_rev`; each `"hello, " + n` became a call to `rt_str_concat`; each `print` a call to
   `rt_print_str`, which built the whole line in a buffer and wrote it with a single `write` system call.
   When a value went out of scope the code called `rt_drop`, which freed it. At the end `rt_wait_all`
   waited for any threads (there were none) and the process left with `exit_group`.

You can see those calls yourself. `seto asm` writes the assembly next to the source file, and a `grep`
shows every call into the runtime made by the program's top-level code:

```sh
seto asm names.seto
sed -n '/^main:/,/^seto_parse_int:/p' names.s | grep call
```

```text
    call rt_list_from_rev
    call rt_drop
    call rt_die
    call rt_die
    call rt_str_concat
    call rt_print_str
    call rt_drop
    call rt_wait_all
    call rt_drop
    call rt_drop
    call rt_drop
    call rt_drop
```

The two `rt_die` calls are the compiler's own stops: before it uses a heap value the code checks that the
variable holds one (the message is `variable 'n' used before assignment`), a guard that never fires in a
program the checker accepted. The `rt_drop` calls are the ownership system at work: the program frees what
it owns, exactly once, with no garbage collector deciding when.

## The map of this chapter

| Page | Question it answers |
|---|---|
| [The Runtime](ch11-01-runtime-overview.md) | What is the runtime, why is it written in Seto, and how does a process start with no C library? |
| [Memory and the Allocator](ch11-02-memory-allocator.md) | Where does memory come from, what does a drop do, and how are leaks and use-after-free caught? |
| [Threads and I/O](ch11-03-threads-and-io.md) | How do `spawn`, channels and mutexes work without a threading library, and how does a program talk to files, the console and the network? |
| [The Compiler Pipeline](ch11-04-compiler-pipeline.md) | What does each stage of `setoc` do, in what order, and why is checking fused with code generation? |
| [The IR and the Optimizer](ch11-05-ir-and-optimizer.md) | How does the compiler make numeric code fast, and how does it prove that an overflow check can never fire? |
| [Reading the Generated Assembly](ch11-06-reading-assembly.md) | How do you read the output of `--emit-asm`, `--emit-ir` and `--dump-types`, line by line? |

## Tools for looking inside

Everything in this chapter can be reproduced with commands you already have. These are the ones used:

| Command | What it shows |
|---|---|
| `seto asm prog.seto` | the generated assembly, written to `prog.s` |
| `setoc prog.seto --emit-ir -o prog.s` | the same, with a comment for every register-allocation decision |
| `setoc prog.seto --dump-types -o prog.s` | the same, with a `# types:` comment per variable: type, ownership, frame slot |
| `setoc prog.seto --emit-asm --no-opt -o prog.s` | the code generator's raw output, before any optimizer |
| `SETOC_IR=0 setoc ...` | everything except the IR back end, to compare the two |
| `SETO_DEBUG_LEAKS=1 ./prog` | leak report at exit, and freed memory filled with a pattern |
| `setoc --emit-runtime -o rt.s` | the assembly of the whole runtime |
| `objdump -d -M intel prog` | the machine code in the finished executable |
| `readelf -h prog`, `nm prog`, `size prog` | the shape of the executable |

## Check your understanding

Build the same small program once for execution and once for assembly inspection. Identify
which output the operating system runs and which output you can read as compiler text.

## Summary

* `setoc` compiles your program to assembly; the runtime, written in Seto and compiled by the same
  compiler, provides memory, strings, threads and I/O; `as` and `ld` produce one static executable.
* At run time there is only your program, the runtime code linked into it, and the kernel.
* The remaining pages go through the pieces in the order a program meets them: the runtime, memory,
  threads and I/O, the compiler, the optimizer, and finally the assembly itself.
