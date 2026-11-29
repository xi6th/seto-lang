# Threads and I/O

A program reading from a file or waiting on another thread can spend time waiting for the
operating system. Trace one request and pay attention to the result that causes the runtime to
keep working, finish normally or report an error.

A program is only useful if it can do two things beyond computing: run several things at once, and talk to
the world outside the process. On Linux both come down to the kernel. A thread is a task the kernel
schedules; a file, a terminal and a network connection are file descriptors the kernel owns. Other
languages reach the kernel through a C library. Seto's runtime reaches it directly, with the `syscall`
instruction.

This page shows how `spawn`, channels and mutexes are built from a handful of system calls and one
hand-written assembly routine, and how printing, files, standard input and the network work with no
library underneath.

## Threads

### What `spawn` compiles to

Take a program that starts one thread and waits for it:

```seto
def square(n: i64, out: Channel[i64]):
    out.send(n * n)

results = Channel[i64]()
t = spawn(square, 7, results.share())
t.join()
print(results.recv().unwrap())
```

```text
49
```

`spawn(square, 7, results.share())` becomes this, in the generated assembly of the top-level code:

```text
    mov rax, 7
    push rax                      # the arguments are pushed in order ...
    ...
    call seto_Channel_Li64_R__share
    mov [rbp - 16], rax           # the shared handle, owned by this temporary
    push rax
    lea rdi, [rip + seto_square]  # the function to run
    mov rsi, 2                    # the number of arguments
    mov rdx, rsp                  # where they are on the stack (first one deepest)
    call rt_spawn
    mov qword ptr [rbp - 16], 0   # the handle was moved into the task: this slot owns nothing now
```

Two things happen here that matter later. The arguments are **moved** into the thread: the compiler zeroes
the temporary's slot, exactly as it does for any other move, so the new thread is the only owner of the
channel handle. And the call into the runtime is an ordinary call: `rt_spawn(fn, n, args)`. Everything else
is in `runtime/core/conc.seto`.

### What `rt_spawn` does

1. **A task record** of 88 bytes is allocated: a thread-id word, a "joined" flag, the function, six argument
   words, the stack, and a thread-local block. Up to six arguments are supported, the number that fit in the
   argument registers.
2. **`rt_alloc_set_threaded()`** is called, so that from now on the allocator locks its free lists (page 2).
3. The task is recorded in a table, under a lock, and its **handle** is its table index plus one. That is
   the number a `Task` object holds.
4. **A stack** is obtained: 8 MiB from `mmap` (with the flags that mean "private, anonymous, no
   reservation, stack"), and then `mprotect` makes the lowest page inaccessible. That page is the
   **guard page**: a thread that recurses too deeply runs into it and stops with a fault instead of
   silently overwriting other memory. The 8 MiB is a reservation of address space; only pages the thread
   touches use memory.
5. **`rt_clone`** creates the thread.

The system calls that a program makes while it does exactly this are, in order (traced with a debugger that
stops at each one):

```text
arch_prctl   rt_tls_install      main thread: point GS at its thread-local block
mmap         seto_refill         the allocator's first 1 MiB chunk
mmap         seto_stack_get      8 MiB for the new thread's stack
mprotect     seto_stack_get      the guard page at the bottom of it
clone        rt_clone            create the thread
  arch_prctl rt_tls_install      (in the new thread) its own thread-local block
futex        seto_futex          main thread: wait for the other thread to finish
exit         rt_clone            (in the new thread) the thread ends
futex        seto_futex          ... woken by the kernel when it did (see the note below)
write        rt_write            print(...)
munmap       rt_wait_all         free the stack when the program ends
exit_group   rt_exit             the process ends
```

(The real trace shows a second, immediate `futex` call after the first one returns; how many `futex` calls
a run makes depends on how the two threads happen to interleave.)

### `rt_clone`: the one routine that has to be assembly

`clone` is the system call behind a thread. After it returns, **two** threads are running the next
instruction, one on the old stack and one on a stack the caller chose. The new thread has no meaningful
stack frame to return into. So the instructions after `clone` cannot be an ordinary function. This is all of
`rt_clone` in `runtime/thread.s`:

```text
rt_clone:
    and rdx, -16                  # the child's stack, 16-byte aligned
    sub rdx, 16
    mov [rdx], rdi                # fn and arg wait on the child's stack
    mov [rdx + 8], rsi
    mov rdi, rcx                  # clone(flags, child_stack, parent_tid, child_tid, tls)
    mov rsi, rdx
    mov r10, r8                   # child_tid: the futex word of CLONE_CHILD_CLEARTID
    xor edx, edx
    xor r8d, r8d
    mov eax, 56                   # SYS_clone
    syscall
    test rax, rax
    jnz 1f                        # the parent: rax is the child's id, or -errno
    xor ebp, ebp                  # the child: outermost frame
    mov rax, [rsp]
    mov rdi, [rsp + 8]
    call rax                      # fn(arg), with rsp 16-byte aligned at the call
    mov edi, eax
    mov eax, 60                   # SYS_exit: this thread only
    syscall
    ud2
1:
    ret
```

Before the call, the function and its argument are written onto the top of the new stack. After the
`syscall`, the parent sees a nonzero result (the child's thread id) and returns; the child sees zero, picks
the function and argument off its own stack, calls it, and when it returns ends **only that thread** with
`exit`, not the whole process.

The flags passed to `clone` are `0x250F00`, which is the sum of:

| Flag | Value | Meaning |
|---|---|---|
| `CLONE_VM` | `0x100` | share the address space |
| `CLONE_FS` | `0x200` | share the working directory |
| `CLONE_FILES` | `0x400` | share the open files |
| `CLONE_SIGHAND` | `0x800` | share signal handlers |
| `CLONE_THREAD` | `0x10000` | be a thread of this process |
| `CLONE_SYSVSEM` | `0x40000` | share System V semaphore state |
| `CLONE_CHILD_CLEARTID` | `0x200000` | when the thread exits, zero a word and wake whoever waits on it |

The last flag is how `join` works.

### Joining a thread

The task record starts with a 32-bit word that holds `1` while the thread runs. `rt_clone` passes its
address to the kernel as the thread's `child_tid`. When the thread exits, the kernel **stores zero in that
word and wakes anyone sleeping on it with `futex`**. So `rt_task_join` is:

```text
def wait_task(t):
    v = atomic_load32(t)
    while v != 0:
        futex(t, FUTEX_WAIT, v)        # sleep until the word changes
        v = atomic_load32(t)
    ...                                # then give the stack back and free the thread-local block
```

There is no polling, no thread library, no condition variable: the kernel itself reports that the thread has
ended. The first joiner wins; a second `join` on the same task, or one with a bad handle, returns at once.

A joined thread's stack is not unmapped at once. It goes onto a **cache** of up to 32 stacks, linked through
the word just above the guard page, so a loop that spawns and joins thousands of threads maps stacks only
the first time. When `main` finishes, `rt_wait_all` joins every thread nobody joined (including threads
those threads started), frees the records and unmaps the cached stacks.

### Thread-local storage

Each thread needs a few words of its own. The x86-64 `GS` segment register provides them: each thread
points its `GS` base at a 64-byte block it owns, with the `arch_prctl` system call, and reads and writes
words with `mov rax, gs:[offset]`. Seto has no way to write a `gs:` access, so three tiny assembly
routines do it (`rt_tls_install`, `rt_tls_load`, `rt_tls_store`, in `thread.s`). The main thread installs
its block at start-up and every new thread installs its own on entry (`task_entry`, the first function a
thread runs). Word 0 is the "last word received" slot that a channel receive uses.

## Locks and waiting

Everything else in concurrency is built from a **futex**, a kernel facility with two operations on a
32-bit word in memory: *wait* (sleep, if the word still has this value) and *wake* (wake up to N sleepers).
Since the word lives in user memory, uncontended locking never enters the kernel.

### The mutex

The runtime's mutex is one 32-bit word with three states:

```text
0   free
1   locked, nobody waiting
2   locked, somebody may be sleeping
```

```text
def mu_lock(m):
    c = atomic_cmpxchg32(m, 0, 1)        # fast path: 0 -> 1, no system call
    if c == 0:
        return
    spins = 0
    while spins < 100 and c != 0:        # a short spin first
        cpu_pause()
        if atomic_load32(m) == 0:
            c = atomic_cmpxchg32(m, 0, 1)
        spins += 1
    if c == 0:
        return
    if c != 2:
        c = atomic_xchg32(m, 2)          # announce that we are about to sleep
    while c != 0:
        futex(m, FUTEX_WAIT_PRIVATE, 2)  # sleep while it stays 2
        c = atomic_xchg32(m, 2)

def mu_unlock(m):
    if atomic_add32(m, -1) != 1:         # it was 2: somebody sleeps on it
        atomic_store32(m, 0)
        futex(m, FUTEX_WAKE_PRIVATE, 1)
```

The locking uncontended is one `lock cmpxchg`. Unlocking uncontended is one `lock xadd`. The spin of 100
`pause` instructions before sleeping was chosen by measuring: hand-offs between running threads are cheaper
that way, and the sleep path stays for long waits. The design is the standard one for futex mutexes (Ulrich
Drepper's "Futexes Are Tricky", version 2).

### Conditions and channels

Waiting for a condition ("the channel is not empty") needs a second primitive. A **condition** is a sequence
word and a count of waiters. To wait, a thread holds the mutex, counts itself, reads the sequence, unlocks,
sleeps on the futex *while the sequence is unchanged*, and locks again. To signal, a thread holding the
mutex bumps the sequence if anyone is waiting, and makes the wake system call **after releasing the mutex**
so the woken thread does not wake up only to block on the mutex its waker still holds. Spurious wake-ups are
harmless because every wait is inside a loop that re-checks the condition. A send or receive that nobody is
waiting for makes no system call at all.

A **channel** is a record of 104 bytes:

```text
Chan  +0 mutex          +8 not_empty seq    +16 not_full seq
      +24 not_empty waiters   +32 not_full waiters
      +40 capacity (0 = unbounded)   +48 closed   +56 heap (the words are owned heap pointers)
      +64 references    +72 head   +80 count   +88 ring size (a power of two)   +96 ring (words)
```

Items are 64-bit words in a **ring buffer** that doubles whenever it fills. A capacity limits how many items
may *wait*: `send` blocks while a bounded channel is full, and returns false (dropping the value) if the
channel is closed; `recv` blocks while the channel is empty and open, and returns nothing once it is closed
and drained. A channel carries a **reference count**, because `.share()` hands out more handles to the same
record; the channel is freed when the last handle is released, and any heap values nobody received are
dropped then. Moving a value into a channel moves its ownership, so the receiver gets the only handle.

### `Mutex` and `Atomic` are small

The language's `Mutex[T]` has no lock inside it. Look at `library/core/prelude.seto`:

```text
class Mutex[T]:
    def __init__(self, ch: Channel[T]):
        self.ch = ch

    def lock(self) -> T:
        match self.ch.recv():
            case Some(v):
                return v
            case None:
                panic("the mutex is closed")

    def unlock(self, v: T):
        self.ch.send(v)

def mutex[T](value: T) -> Mutex[T]:
    ch = Channel[T](1)
    ch.send(value)
    return Mutex(ch)
```

A mutex is **a channel of capacity one that holds the protected value**. `lock` takes the value out (and
blocks while someone else has it), `unlock` puts it back. Because the value is *moved* out and back, the
type system makes it impossible to touch the data without holding the lock: you do not have it.

`Atomic` is the one thing here that is not a channel: a two-word record holding the value and a reference
count, updated with `lock xadd`.

This program uses both from four threads, 1,000 increments each:

```seto
def worker(m: Mutex[i64], hits: Atomic, rounds: i64):
    for i in range(rounds):
        v = m.lock()
        m.unlock(v + 1)
        hits.add(1)

counter = mutex(0)
hits = Atomic(0)
tasks: list[Task] = []
for i in range(4):
    tasks.append(spawn(worker, counter.share(), hits.share(), 1000))
for t in tasks:
    t.join()
print(counter.lock())
print(hits.get())
```

```text
4000
4000
```

And a producer and consumer over a bounded channel, where the producer blocks whenever four items are
waiting:

```seto
def produce(count: i64, ch: Channel[i64]):
    for i in range(count):
        ch.send(i)
    ch.close()

def consume(ch: Channel[i64], result: Channel[i64]):
    total = 0
    while True:
        match ch.recv():
            case Some(v):
                total += v
            case None:
                break
    result.send(total)

queue = Channel[i64](4)
result = Channel[i64]()
p = spawn(produce, 100, queue.share())
c = spawn(consume, queue.share(), result.share())
p.join()
c.join()
print(result.recv().unwrap())
```

```text
4950
```

Both programs are leak-free under `SETO_DEBUG_LEAKS=1`: tasks, channels and atomics count as live
objects, so a forgotten join or a lost channel would show in the report.

## Input and output

### Everything is a system call

Printing is the simplest case. `rt_print_str` builds the whole line, text plus newline, in a buffer and
writes it with **one** `write` system call, so lines printed by different threads never interleave
mid-line:

```text
def rt_print_str(s):
    n = load64(s + 16)
    buf = rt_alloc(n + 1)
    memcpy(buf, s + 24, n)
    store8(buf + n, 10)
    rt_write(1, buf, n + 1)
    rt_free(buf)
```

`rt_write` itself loops, because a `write` may write less than asked, or be interrupted:

```text
def rt_write(fd, p, n):
    done = 0
    while done < n:
        r = syscall(1, fd, p + done, n - done)
        if r == -4:                     # EINTR: try again
            continue
        if r < 0:
            return r                    # -errno
        done += r
    return done
```

The system calls the runtime uses, and where:

| Number | Call | Used for |
|---|---|---|
| 0, 1, 2, 3 | `read` `write` `open` `close` | console, files |
| 7 | `poll` | waiting for a connection to complete |
| 9, 10, 11, 25 | `mmap` `mprotect` `munmap` `mremap` | allocator chunks, thread stacks |
| 35 | `nanosleep` | `rt_sleep_ms`, the runtime's own pause (the thread tests use it) |
| 41, 42, 44, 45, 55 | `socket` `connect` `sendto` `recvfrom` `getsockopt` | the network |
| 56 | `clone` | threads |
| 158 | `arch_prctl` | the per-thread register |
| 202 | `futex` | locks, joins, waiting |
| 228 | `clock_gettime` | `time_ms()` |
| 231 | `exit_group` | the end of the process |
| 318 | `getrandom` | DNS query identifiers |

### Standard input, files, the environment

The library functions that read the outside world are thin **Seto wrappers over runtime primitives**. This
is `read_file` from `library/std/stdlib.seto`:

```text
def read_file(path: ref[str]) -> Result[str, str]:
    if _file_read(path):
        return Ok(_io_take())
    return Err(_io_take())
```

The runtime primitive `_file_read` does `open`, `read` and `close`, leaves its text (the file's contents,
or an error message) in a shared buffer, and answers true or false. `_io_take()` then copies the buffer into
a new string. The wrapper turns the pair into a `Result`, which is why file errors are ordinary values and
not exceptions:

```seto
path = "/tmp/seto-book-demo.txt"

match write_file(path, "line one\nline two\n"):
    case Ok(n):
        print("wrote " + str(n))
    case Err(e):
        print(e)

match read_file(path):
    case Ok(text):
        print(len(text))
        print(text.split("\n"))
    case Err(e):
        print(e)

match read_file("/nonexistent/file.txt"):
    case Ok(text):
        print(text)
    case Err(e):
        print(e)
```

```text
wrote 18
18
['line one', 'line two', '']
cannot open /nonexistent/file.txt: No such file or directory
```

The reason after the colon is the operating system's own text for the error number. With no C library there
is no `strerror`, so the runtime carries its own table of the 134 standard Linux error texts, generated from
the system's by `tools/tables/gen_strerror.py`.

Standard input is read by lines. `read_line()` and `input()` use `rt_rl_next`, which reads 8 KiB blocks into
a buffer and hands out one line at a time without its `\n` (and without one `\r` before it, so Windows line
endings read cleanly). A last line without a newline still counts, a line longer than the buffer is
assembled from several reads, and after the end of input it answers "no more" for good.

`env_var(name)` searches the environment block the kernel placed on the stack at start-up, and `args()`
builds a list from `argv`. Both read memory saved by `rt_start`; there is no system call.

## The network

`tcp_open(host, port)` asks one question, does this port accept a connection, and answering it needs name
resolution. Without a C library there is no `getaddrinfo`, so `runtime/core/net.seto` (about 1,000 lines)
contains everything a host name goes through, in the same order that library would use:

1. **`*`** means the loopback addresses.
2. **An address literal**: IPv4 in every traditional form (`127.1`, `0x7f.1`, `0177.0.0.1`,
   `2130706433`) and IPv6 with an optional zone name (`fe80::1%eth0`).
3. **`/etc/hosts`**: `address name alias...`, comments, names compared without regard to case.
4. **DNS**, using the nameservers, search domains and `ndots`/`timeout`/`attempts` options of
   `/etc/resolv.conf`. For each name the code builds a query packet, sends it by UDP and waits up to a
   second, tries the next server on a timeout, SERVFAIL or REFUSED, asks again over TCP when an answer is
   truncated, decodes compressed names in the reply (with a jump limit, since a hostile reply could loop),
   and follows CNAME chains. It asks for the IPv4 address first and the IPv6 address only if no IPv4
   address accepted the connection.
5. **The connect**: a non-blocking `socket` and `connect`, then `poll` for up to a second, then
   `getsockopt` to read whether the connection succeeded. Addresses are tried in turn; the first that
   accepts wins.

All the state of one call lives in a single 7,424-byte block allocated for it, which is why several threads
can call `tcp_open` at once. Nothing is cached between calls.

```seto
print(tcp_open("127.0.0.1", 1))
print(tcp_open("*", 1))
```

```text
false
false
```

Port 1 has nothing listening, so the connect is refused at once and the answer is false in both cases. The
runtime's tests do not depend on the real network. Two environment variables, `SETO_HOSTS` and
`SETO_RESOLV_CONF`, name other files than the system's, and the latter lets a nameserver carry a port, so the
test suite starts a fake DNS server on a high port. That server answers with deliberately awkward data:
CNAME chains, truncated answers, a dropped query, a wrong identifier first. The resolver is checked
against every one of them.

## Check your understanding

Follow one file read through the runtime. Identify the difference between successfully
reaching the end of the file and encountering an operating-system error.

## Summary

* A thread is a `clone` system call with the right flags, running on a stack the runtime `mmap`s with a
  guard page. The one assembly routine, `rt_clone`, exists because the new thread starts on a fresh stack.
* Joining is a futex wait on a word the kernel zeroes when the thread exits. Stacks are cached, and
  arguments are moved into the thread, so ownership crosses threads without sharing.
* Locking is a futex mutex that costs one atomic instruction when uncontended; conditions are a sequence
  word and a waiter count; channels are rings of words with a reference count; `Mutex[T]` is a channel of
  capacity one holding the value.
* Output, input and files are raw system calls; errors come back as ordinary `Result` values with the
  system's own message text.
* The network, including name resolution, is Seto code over `socket`, `connect`, `poll` and the DNS
  protocol, with no library underneath.
