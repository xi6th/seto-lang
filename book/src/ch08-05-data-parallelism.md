# Data Parallelism

[Threads with spawn](ch08-01-spawn-and-tasks.md) are for doing *different* things at the same time: one thread
reads a file while another waits for the network. A great many programs have a different problem: they do the
*same* thing to a lot of data, such as computing a value for each of a million elements, sorting a big list or
adding it up. Doing the elements one after another leaves every core but one idle.

Seto has a few tools for that, and all of them keep one promise: **the program means the same thing whether
one thread or sixty-four run it.** The answers do not depend on the number of CPUs, and the compiler refuses
code for which that could not be promised.

* the `parallel` loop, `for i in parallel(range(n)):`, runs the iterations on all CPUs;
* `sort()`, `sorted()` and `sum()` switch to parallel versions on their own when a list is big enough;
* `par_sort()` and `par_sum()` ask for the parallel versions explicitly.

## The parallel loop

Write `parallel(...)` around the iterable of a `for` loop:

```seto
n = 8
squares: list[i64] = []
for i in range(n):
    squares.append(0)

for i in parallel(range(n)):
    squares[i] = i * i
print(squares)
```

Output:

```text
[0, 1, 4, 9, 16, 25, 36, 49]
```

The range is cut into chunks, and the chunks are shared out among a pool of worker threads. The thread that
started the loop works on chunks too, and returns when the last chunk is done. A thread that gets fast
iterations takes more chunks, so uneven work balances itself. The workers are created the first time any
parallel feature is used, one per CPU less one, and reused afterwards; they end when the program does.

You can use `range(stop)` or `range(start, stop)`; a step is not allowed. The bounds are evaluated once, before
the loop starts, and must be `i64`.

### What the body may do

Running iterations at the same time is only correct if no iteration depends on another. The compiler checks
that from the text of the body, and the rules are short.

**An iteration works on its own variables.** Everything the body assigns for the first time, and the loop
variable, belongs to that iteration alone. Each worker has its own copy, so a body can have loops, branches,
local lists and calls. This example counts, for every row of a picture, the points that belong to a set:

```seto
size = 400
limit = 100
rows: list[i64] = []
for i in range(size):
    rows.append(0)

for py in parallel(range(size)):
    ci = 2.0 * f64(py) / f64(size) - 1.0
    inside = 0
    for px in range(size):
        cr = 3.0 * f64(px) / f64(size) - 2.0
        zr = 0.0
        zi = 0.0
        k = 0
        while k < limit and zr * zr + zi * zi <= 4.0:
            t = zr * zr - zi * zi + cr
            zi = 2.0 * zr * zi + ci
            zr = t
            k += 1
        if k == limit:
            inside += 1
    rows[py] = inside

total = 0
for r in rows:
    total += r
print(total, rows[0], rows[200])
```

Output:

```text
41295 0 301
```

**It may read anything that exists outside the loop.** Variables of the enclosing function, top-level
variables, lists, strings, objects, and the functions and methods that only read them. While the loop runs the
thread that started it is waiting, so nothing changes under the workers.

**It may store into an outer list, but only at its own index.** `out[i] = value`, where `i` is the loop
variable itself, writes a slot that no other iteration touches. That is how a parallel loop returns its
results. It works for a list in the enclosing function or a top-level list:

```seto
def scale(xs: ref[list[f64]], out: mut[list[f64]], k: f64):
    for i in parallel(range(len(xs))):
        out[i] = xs[i] * k

xs: list[f64] = [1.0, 2.0, 3.5, 4.0]
out: list[f64] = [0.0, 0.0, 0.0, 0.0]
scale(xs, out, 2.5)
print(out)
```

Output:

```text
[2.5, 5.0, 8.75, 10.0]
```

A list that the body stores into with `out[i] = ...` may be used in no other way in the body: not as `out[j]`,
not in `len(out)`. Otherwise one iteration could read what another is writing.

**It may share state through `Atomic`, `Mutex` and `Channel`.** These synchronize, so they are safe to use from
every iteration. The order in which the iterations reach them is not defined, so look at the result only
after the loop, and sort or total it first if the order would show.

### Looping over the elements of a list

`for x in parallel(xs)` walks a list of numbers or booleans. `x` is a copy of the element. Because there is no
index to keep stores apart, the body cannot store into an outer list; it shares what it finds through an
`Atomic`, a `Mutex` or a `Channel`:

```seto
numbers: list[i64] = []
for i in range(1000):
    numbers.append(i)

evens = Atomic(0)
total = Atomic(0)
for x in parallel(numbers):
    total.add(x)
    if x % 2 == 0:
        evens.add(1)
print(evens.get(), total.get())
```

Output:

```text
500 499500
```

For a list of strings or objects write `for i in parallel(range(len(xs))):` and use `xs[i]`.

A `Channel` collects results in no particular order, which is fine when you sort them afterwards:

```seto
results = Channel[i64]()
for i in parallel(range(100)):
    results.send(i * i)
results.close()

got: list[i64] = []
while True:
    match results.recv():
        case Some(v):
            got.append(v)
        case None:
            break
got.sort()
print(len(got), got[0], got[99], sum(got))
```

Output:

```text
100 0 9801 328350
```

### What the compiler rejects

Anything that could make an iteration depend on another is an error, with the reason and the line. Assigning a
variable that exists outside the loop, the commonest mistake, would give every worker its own private copy:

```text
total = 0
for i in parallel(range(10)):
    total += i
```

```text
error: line 3: this parallel loop cannot run its iterations on several threads at once: it assigns 'total',
which exists outside the loop (each worker would change its own copy). Store each result with out[i] = ..., or
share a counter through an Atomic
```

Storing anywhere but at the loop variable's own index is rejected, because two iterations could write the same
slot:

```text
out: list[i64] = [0, 0, 0, 0]
for i in parallel(range(3)):
    out[i + 1] = i
```

```text
error: line 3: this parallel loop cannot run its iterations on several threads at once: it stores into the
outer value 'out' other than as out[i] = ...; only the slot of the current iteration may be written
```

So is a method that changes a value from outside the loop:

```text
results: list[i64] = []
for i in parallel(range(4)):
    results.append(i)
```

```text
error: line 3: this parallel loop cannot run its iterations on several threads at once: it calls .append() on
a value that exists outside the loop, and that changes it
```

The full list of what a body cannot do:

* assign a variable that exists outside the loop, or store into an outer list other than as `out[i] = ...`
  (and then use that list in no other way);
* assign a field of an outer object, or call a method that changes an outer value: `append`, `extend`,
  `insert`, `pop`, `remove`, `clear`, `sort`, `reverse`, `update`, `setdefault`, `popitem`, or any method of your
  own whose `self` is `mut[...]`; pass an outer value to a `mut[...]` parameter;
* call a function (directly or through the functions it calls) that assigns a global variable;
* call a function value, or define a lambda or a nested function;
* use `return`, `break` (outside a loop of its own), `defer`, `spawn`, `global`, `nonlocal` or `with`;
* contain another `parallel` loop;
* call `input`, `read_line`, `read_file`, `write_file`, `env_var`, `rand_seed`, `rand_int` or `exit`, which use
  state shared by the whole process.

`continue` is fine: it skips the rest of the current iteration.

### Failures and printing

An overflow, a bounds check or a division by zero inside the body stops the whole program with the usual
message, exactly as in a sequential loop. If several iterations would fail, which one is reported first can
differ from run to run; they print the same kind of message, and only the first thread that fails prints it.

`print` works inside a parallel body and never corrupts memory, but the lines of different iterations can
appear in any order. If the order matters, store the results with `out[i] = ...` and print them after the loop.

### When it does not run in parallel

A parallel loop runs on the calling thread alone, with the same result, when

* `SETO_THREADS=1` is set, or the program may use only one CPU;
* the range has fewer than two iterations;
* it is started from inside the body of another parallel loop, or from a function that is itself called from
  one (a parallel loop does not wait for the pool, so nesting cannot deadlock);
* the pool is busy with the parallel loop of another thread.

## Sorting and adding up big lists

`sort()`, `sorted()` and `sum()` use the worker pool by themselves once a list is long enough to pay for it:
`sort()` and `sorted()` from 20,000 items, `sum()` of an integer list from 65,536. Below that they run on one
thread. Nothing in your program changes:

```seto
xs: list[i64] = []
seed = u64(1)
for i in range(100000):
    seed = (seed * 1103515245 + 12345) % 2147483648
    xs.append(i64(seed) % 1000)

total = sum(xs)
xs.sort()
print(xs[0], xs[50000], xs[99999], total == sum(xs))
```

Output:

```text
0 502 999 true
```

The parallel sort is a stable merge sort, so items that compare equal keep their order, and it gives exactly
the list the sequential sort gives. The parallel integer sum checks exactly what the sequential loop checks:
if an overflow of the type, or of a partial sum, could be involved it gives up and lets the sequential loop run
and stop where it would have stopped.

`xs.par_sort()` and `par_sum(xs)` ask for the parallel versions directly, for lists of any length above a few
thousand. `par_sum` also adds lists of floats. Floating-point addition rounds differently depending on the
order, so `sum()` of floats always adds from left to right, on one thread. `par_sum` adds fixed blocks of 8,192
numbers and then the blocks in order; the answer does not depend on the number of threads, but it can differ
from `sum()` in the last digits:

```seto
xs: list[i64] = []
for i in range(1000000):
    xs.append(i % 100)
print(sum(xs), par_sum(xs))

fs: list[f64] = []
for i in range(1000000):
    fs.append(1.0 / f64(i + 1))
print(sum(fs))
print(par_sum(fs))
```

Output:

```text
49500000 49500000
14.392726722864989
14.392726722865694
```

## How many threads

The pool uses one thread per CPU the program may run on (so it respects `taskset` and containers). The
environment variable `SETO_THREADS` overrides that: `SETO_THREADS=4 ./prog` uses four threads, and
`SETO_THREADS=1` runs everything sequentially without ever creating a thread, which is handy for debugging.
`par_threads()` tells a program how many threads the parallel features use:

```seto
print(par_threads() >= 1)
```

Output:

```text
true
```

Parallelism is not free: starting a job wakes the workers, and cutting the work into chunks costs a little. A
loop whose body takes a few nanoseconds does not get faster, and may get slower, from being parallel. It pays
when each iteration does real work, such as a computation of its own or a few hundred operations. On a
six-core machine with twelve hardware threads the benchmarks in `bench/parallel` run between 3.9 and 7.6
times faster than with `SETO_THREADS=1`.

## Summary

* `for i in parallel(range(n)):` runs the iterations on every CPU. The body may read anything, work on its own
  variables, store with `out[i] = ...` and share state through `Atomic`, `Mutex` and `Channel`. The compiler
  rejects everything else, and says why.
* `for x in parallel(xs)` walks the numbers or booleans of a list.
* `sort()`, `sorted()` and `sum()` go parallel by themselves on big lists, with the same results as before.
  `par_sort()` and `par_sum()` ask for it; `par_sum` on floats adds in a fixed block order.
* The answer never depends on the number of threads. `SETO_THREADS` chooses the number; `1` means none.
