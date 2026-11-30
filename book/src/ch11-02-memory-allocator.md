# Memory and the Allocator

Follow a list and its backing storage separately. A list can own values that need cleanup of
their own. When the list is dropped, the runtime has to account for those values as well as
the memory that held them.

Numbers, booleans and floats live in registers and in the function's stack frame; they cost nothing to
create and nothing to free. Strings, lists, dictionaries, class instances and enum values are different:
their size is not known when the program is compiled, and they may outlive the function that made them.
These live on the **heap**, and the heap needs two things: a way to get memory (the **allocator**) and a
rule for giving it back.

Seto's rule is ownership: every heap value has exactly one owner, and it is freed when the owner goes out
of scope or the value is moved into something that is. Nothing keeps a count or scans memory looking for
unused values. This page shows how that rule becomes machine code, how the allocator works, and which
safety nets catch a bug in either.

## Ownership at the machine level

Here is a program with a class whose destructor reports when it runs:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def scope():
    a = Noisy("a")
    b = Noisy("b")
    print("in scope")

scope()
print("after scope")

xs: list[Noisy] = []
xs.append(Noisy("one"))
xs.append(Noisy("two"))
print("list built")
```

It prints:

```text
in scope
drop b
drop a
after scope
list built
drop one
drop two
```

Three rules show in the output:

* variables are dropped **in reverse order** of their declaration, at the end of their scope (`b` before
  `a`);
* a value is dropped **exactly once**, at the point where its owner dies;
* the top-level variable `xs` is dropped when the program ends, and a list drops its elements in order.

There is no collector and no hidden call. The compiler wrote every drop into the function. This is the
tail of `scope` in the generated assembly:

```text
.Lret_seto_scope:
    mov [rbp - 56], rax          # save the return value
    mov rdi, [rbp - 48]
    call rt_drop
    mov rdi, [rbp - 40]
    call rt_drop
    mov rdi, [rbp - 32]
    call rt_drop
    mov rdi, [rbp - 24]
    call rt_drop
    mov rdi, [rbp - 16]
    call rt_drop
    mov rdi, [rbp - 8]
    call rt_drop
    mov rax, [rbp - 56]          # restore it
    leave
    ret
```

Every heap-valued variable (and every temporary that holds one) has a slot in the frame. The epilogue
loads each slot, highest first, and calls `rt_drop`. A slot that was never assigned, or whose value was
**moved** elsewhere, holds zero, and `rt_drop` ignores zero. That is all a move is at run time: the
compiler stores zero in the old slot. Take a function that gives a string to another function:

```seto
def take(s: str) -> i64:
    return len(s)

def run():
    s = "hi"
    n = take(s)
    print(n)

run()
```

This is `run` as generated (the comments are added here):

```text
seto_run:
    push rbp
    mov rbp, rsp
    sub rsp, 32
    mov qword ptr [rbp - 8], 0      # s starts empty
    mov qword ptr [rbp - 16], 0     # so does the temporary
    lea rax, [rip + .LC44]          # the literal "hi" (an immortal object in the data)
    push rax
    mov rdi, [rbp - 8]
    sub rsp, 8
    call rt_drop                    # assigning to s first drops what s held: nothing
    add rsp, 8
    pop rax
    mov [rbp - 8], rax              # s = "hi"
    test rax, rax
    jnz .Lbound54                   # the guard: does s hold a value?
    lea rdi, [rip + .LC45]
    call rt_die
.Lbound54:
    mov qword ptr [rbp - 8], 0      # the move: s no longer owns it ...
    mov [rbp - 16], rax
    mov rdi, rax                    # ... the callee receives it ...
    mov qword ptr [rbp - 16], 0
    call seto_take                  # ... and is responsible for dropping it
    mov rdi, rax
    call rt_print_int
```

The zero stored in `[rbp - 8]` is the whole of the move. After it, the epilogue's `rt_drop` of that slot
does nothing, and the one place that frees the string is inside `take`. The checker already knows
statically which variables hold a live value at each point, so the zeroing is the only dynamic part. The
guard (`variable 's' used before assignment`) exists for the case where an assignment sits behind a branch
that did not run.

## What `rt_drop` does

`rt_drop` is in `runtime/core/objects.seto`. Its job is to free a value and everything the value owns.

```text
rt_drop(p):
    if p is null:            return
    if p's rc is negative:   return            # an immortal literal in the program's data
    if p is a string:        count it dead, rt_free(p), return     # the common case
    otherwise:               drop_node(p)
```

For anything but a string, `drop_node` looks at the **kind** word at offset 8 of the header and acts on it:

| Kind | What `drop_node` does |
|---|---|
| list (2) | if the elements are heap values, drop each; free the array of words; free the header |
| class instance or enum (3, 4) | call the class's `__del__` through the descriptor **while the object is still whole**; drop each field that is a heap value; free the object |
| tuple (20) | drop each heap element (a moved-out element is null); free the tuple |
| dict (40) | drop keys and values, free the tables |

A class with a destructor therefore sees its fields intact when `__del__` runs, and they are freed
immediately afterwards. The kind of each field comes from its **tag**, a small number stored with the
value: `0` int, `1` unsigned, `2` float, `3` bool, and `4` and above are pointers to heap values.

### Dropping a very deep structure

Dropping is recursive by nature: a node owns the next node, which owns the next. A recursive function that
follows a chain of a million nodes would use a million stack frames and crash. The runtime avoids that. It
recurses for the first 512 levels, and anything deeper is parked on a **worklist**, a growable array on the
heap that is emptied after the recursion has unwound. The stack use stays constant.

```seto
class Node:
    def __init__(self, v: i64, nxt: list[Node]):
        self.v = v
        self.nxt = nxt

def chain(n: i64) -> list[Node]:
    head: list[Node] = []
    for i in range(n):
        head = [Node(i, head)]
    return head

def build_and_drop() -> i64:
    xs = chain(1000000)
    return xs[0].v

print(build_and_drop())
```

```text
999999
```

A million nested objects are built, and `build_and_drop` drops them all on return, without a stack
overflow and without a leak. (`__del__` methods run in the usual depth-first order up to the 512th level,
and in worklist order beyond it.)

## The allocator

Under `rt_drop` is `rt_free`, and under every constructor is `rt_alloc`. They are in
`runtime/core/mem.seto`, about 250 lines, which hold the complete logic; the common case of each is also written
in assembly in `runtime/alloc.s`, which jumps to the Seto code for everything else. The design aims at one thing: **the common case, an allocation
in a single-threaded program that reuses a block just freed, should be a few instructions.**

### Size classes

Requests are rounded up to one of **96 size classes**, each with its own free list:

```text
class      0      1      2   ...    63      64      65      66      67      68  ...      95
size      16     32     48   ...  1024    1280    1536    1792    2048    2560  ...  262144
          |---- 16-byte steps ----|  |---- four classes per doubling ------------------|
```

Up to 1 KiB the classes are 16 bytes apart. Above that there are four classes between each power of two
(1280, 1536, 1792, then 2048; then 2560, 3072, 3584, then 4096; and so on) up to 256 KiB. The class of a
request of `n` bytes is found with arithmetic and one `bsr` instruction, the bit-scan that gives the
position of the highest set bit:

```text
def size_class(n):
    if n <= 1024:
        return (n + 15) / 16 - 1
    lg = bsr(n - 1)                     # n is in (2^lg, 2^(lg+1)]
    step = 1 << (lg - 2)
    k = (n - (1 << lg) + step - 1) >> (lg - 2)      # 1..4
    return 64 + (lg - 10) * 4 + k - 1
```

Rounding wastes at most 15 bytes below 1 KiB, and at most about a fifth of the block above it (a request
for 1,025 bytes gets 1,280). A string of five characters is allocated as 5 + 25 bytes (a 24-byte header, the
characters and a zero byte), so it takes a 32-byte block; an object with three
fields is 32 + 3 x 8 = 56 bytes and takes a 64-byte block.

### Blocks and headers

Every block has a **16-byte header** just before the address the caller receives, so every pointer is
16-byte aligned:

```text
        user pointer
             |
             v
 ... [ capacity | tag | class ][ payload ................... ] ...
      -16       -8             +0
```

* at `-16`, the capacity of the block in bytes (or, for a large block, the size of its mapping plus 1);
* at `-8`, a **tag** in the high half and the size class in the low half. The tag is `0xA110C8ED` while the
  block is allocated and `0xF4EEF4EE` once it has been freed.

A freed block is put on the free list of its class, linked through its first payload word, **last in, first
out**. The next request of the same class takes it straight back.

### The fast path

Here is the Seto version of `rt_alloc` (`rt_alloc_slow` in the runtime, the complete logic and the reference).
The assembly `rt_alloc` of `runtime/alloc.s` does exactly the steps of its "common case, inline" part, in a dozen
instructions without a stack frame, and jumps to this function for a request over 1024 bytes, for a program with
several threads, for an empty free list, and for anything odd:

```text
@export("rt_alloc_slow")
def alloc_entry(n: i64) -> ptr:
    if n > 1024:
        if n > 262144:
            return big_alloc(n)
        return alloc_class(size_class(n))
    c = (n + 15) >> 4
    if c > 0:
        c -= 1
    if THREADED != 0:
        return alloc_class(c)
    # the common case, inline: one thread, a block waiting on the free list
    slot = FREE_LISTS + (c << 3)
    p = load64(slot)
    if p == 0:
        return alloc_class(c)
    store64(slot, load64(p))
    store64(p - 8, TAG_ALLOC | c)
    if POISON != 0:
        count_alloc(p)
    return p
```

For a small request in a single-threaded program that has freed a block of that class before, this is one
load of the list head, one load of the next link, two stores and a few compares. No lock, no system call.

### Chunks: where the memory comes from

When a free list is empty, the allocator **carves** a fresh block from the current **chunk**, a 1 MiB
region obtained from the kernel with `mmap`:

```text
m = syscall(9, 0, 1048576, 3, 34, -1, 0)    # mmap(NULL, 1 MiB, PROT_READ|PROT_WRITE, PRIVATE|ANONYMOUS)
```

Carving moves a pointer forward. When the chunk is full, a new one is mapped and the small tail of the old
one is abandoned. Freed blocks go back to their free list, **never to the kernel**: the heap grows to the
program's peak and stays there. The pages of a chunk are only given physical memory when they are first
touched, so an unused tail costs address space, not RAM.

### Large blocks

A request over 256 KiB gets a mapping of its own, rounded up to 4 KiB pages, with the size recorded in the
header. Freeing it calls `munmap`, so large buffers do go back to the system, and `rt_realloc` of a large
block uses `mremap`, which can grow the mapping without copying a byte. The threshold was chosen by
measurement: when blocks above 32 KiB were mapped individually, a program that builds an 80 KB string one
byte at a time ran 13 times slower.

### `realloc`

`rt_realloc(p, n)` returns the same block if the new size still fits its class. Otherwise it allocates a
new block, copies the smaller of the two sizes, and frees the old one. This is what makes `list.append`
amortized constant time: a full list doubles its capacity (`rt_list_grow` calls `rt_realloc` once per
doubling), so most appends never reach the allocator at all.

### Threads

The free lists are shared state. Once a program has more than one thread they are protected by a
**spin lock**: a word that a thread takes with an atomic exchange and releases with a store, pausing
briefly while it waits. But the lock costs an atomic operation on every allocation, so a program that never
starts a thread does not take it. `rt_spawn` calls `rt_alloc_set_threaded()` before creating the first
thread, and from then on the slow path locks. Anything that starts a thread must call it first; the single
global flag `THREADED` is all the state it sets.

## Safety nets

The allocator is the part of the runtime where a bug corrupts memory silently, so it carries checks.

### The tag: wild pointers and double frees

`rt_free` reads the tag at `p - 8` and compares the high half with `0xA110C8ED` before it does anything.
A block that was already freed has the other tag; a pointer that never came from the allocator has neither.
Both stop the program immediately. Here a runtime-mode program frees a block twice (it is
`tests/runtime/fail_double_free.seto`):

```text
@extern("rt_alloc")
def alloc(n: i64) -> ptr:
    pass

@extern("rt_free")
def free(p: ptr):
    pass

@export("main")
def main() -> i64:
    p = alloc(40)
    free(p)
    free(p)
    return 0
```

```text
seto: free of a pointer that is not an allocated block (double free?)
```

The process ends with status 1.

### The leak counter

Every heap object is counted when it is created (`rt_str_alloc` and the object allocators add one to a
global named `LIVE`) and when it is dropped (`rt_drop` subtracts one). At exit, `rt_exit` can compare:

```text
@extern("rt_str_alloc")
def str_alloc(n: i64) -> ptr:
    pass

@export("main")
def main() -> i64:
    a = str_alloc(10)
    b = str_alloc(20)
    return 0
```

Run normally, this program says nothing. Run with the debug switch it reports what it forgot:

```sh
SETO_DEBUG_LEAKS=1 ./leak
```

```text
seto: leaked 2 object(s)
```

In a normal Seto program ownership makes this count zero at exit; the test suite runs every program with
`SETO_DEBUG_LEAKS=1` and fails any that report a leak. Runtime code is written without the ownership
checker, which is why the leak counter and the tests have to catch its mistakes.

### Poisoning: use after free

In debug mode (`SETO_DEBUG_LEAKS` set) one more thing changes: `rt_free` fills a freed block with the byte
`0xDD`, except for the free-list link. A program that still reads a block it has freed then sees an
obviously wrong value instead of the old, plausible data. This runtime-mode program (declaring `alloc`,
`free` and `print_int` with `@extern`, as in the examples above) deliberately reads a block after freeing it:

```text
@export("main")
def main() -> i64:
    p = alloc(32)
    store64(p + 8, 12345)
    free(p)
    print_int(i64(load64(p + 8)))      # read after free
    q = alloc(32)
    print_int(i64(q == p))             # the next block of that class is the one just freed
    return 0
```

```sh
./uaf
SETO_DEBUG_LEAKS=1 ./uaf
```

```text
12345
1
-2459565876494606883
1
```

Without the switch the read still sees `12345`, the stale data. With it, the read returns `0xDDDDDDDDDDDDDDDD`
(that number, as a signed integer). The final `1` in both runs shows the LIFO free list: the second
allocation got the very same block back.

Debug mode also keeps two counters, `rt_alloc_live_blocks()` and `rt_alloc_live_bytes()`, for the runtime's
own tests.

These checks replace what an external memory checker would do. There is no AddressSanitizer for Seto (it
needs a C library); the block tags, the poison and the leak counter are built into the allocator instead, and
`tests/run.sh` turns the debug mode on for every program in the suite.

## What a program really does with memory

Putting the pieces together, for a program that builds a string in a loop:

1. The first `rt_alloc` finds an empty free list, calls `alloc_class`, which finds no chunk, calls `mmap`
   once for 1 MiB and carves the first block.
2. Each later allocation of the same class either pops a freed block (a few instructions) or carves the
   next one from the chunk (a pointer bump).
3. Each `rt_drop` or `rt_free` puts a block on its class's list, ready for the next allocation.
4. Only two things ever reach the kernel: a new 1 MiB chunk, when the current one is full, and a mapping
   for a block above 256 KiB.

For a typical program the number of memory system calls is tiny compared with the number of allocations.

## Check your understanding

Trace an owned list from allocation to scope exit. Identify when its elements need to be
dropped and when its backing memory can be returned to the allocator.

## Summary

* Numbers live in registers and frames; strings, lists, objects and dictionaries live on the heap, with one
  owner each.
* The compiler writes every drop into the function: at the end of a scope, in reverse order, with a moved
  value's slot set to zero so that `rt_drop` skips it.
* `rt_drop` frees a value and what it owns, calling `__del__` first, with constant stack use however deep
  the structure is.
* The allocator has 96 size classes with LIFO free lists, 1 MiB chunks from `mmap`, separate mappings above
  256 KiB, a 16-byte header with a tag, and a lock that is taken only once a second thread exists.
* A double free or wild pointer stops with a message; `SETO_DEBUG_LEAKS=1` reports leaked objects at exit
  and poisons freed memory with `0xDD`.
