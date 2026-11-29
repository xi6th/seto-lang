# Mutex and Atomic

If the shared job is incrementing one counter, focus on that single update. If the job is
moving a value between two fields while preserving their total, protect the whole change with
the same lock.

Channels move values between threads, but sometimes several threads need to work on one *shared* value: a
counter, a table of results, a log. Seto has two tools for that.

* A **`Mutex[T]`** holds a value of type `T` that only one thread can have at a time.
* An **`Atomic`** is a shared whole number with operations that are safe to run from many threads at once.

## Mutex

`mutex(value)` creates a mutex holding `value`. To use the value, a thread calls `lock()`, which **takes the
value out** of the mutex and hands it over. When the thread is done it puts the value back with
`unlock(value)`. While one thread holds the value, any other thread's `lock()` waits.

Used within one thread it looks like this:

```seto
m = mutex([1, 2])
v = m.lock()
v.append(3)
m.unlock(v)

w = m.lock()
print(w)
m.unlock(w)
```

Output:

```text
[1, 2, 3]
```

`m.lock()` gave out the list, the thread appended to it, and `m.unlock(v)` returned it. Notice what this
means for ownership: while the thread holds `v`, the value is *not in the mutex*, so nobody else can reach
it. The rule that every value has one owner holds even for shared state.

### Sharing a mutex between threads

A mutex is shared the same way as a channel: pass `m.share()` to each thread. The classic example is a
counter that many threads increase:

```seto
def bump(m: Mutex[i64], n: i64):
    for i in range(n):
        v = m.lock()
        m.unlock(v + 1)

m = mutex(0)
tasks: list[Task] = []
for i in range(4):
    tasks.append(spawn(bump, m.share(), 1000))
for t in tasks:
    t.join()
print(m.lock())
```

Output:

```text
4000
```

Four threads each do one thousand take-and-return cycles. Because only one thread can hold the value at a
time, no increment is lost, and the program prints 4000 on every run.

The `lock`/`unlock` pair has to stay a pair. A thread that locks and never unlocks keeps the value forever,
and every other thread waiting for it waits forever too. Two things follow:

* Keep the time between `lock` and `unlock` short, and do not wait for anything else (a channel, another
  lock) while holding it.
* Do not lock a mutex you already hold: the second `lock()` waits for the first to be undone, which only
  your own thread could do. This kind of deadlock is not detected; the program simply stops making progress.

### Unlocking with defer

When the code between `lock` and `unlock` has more than one way out (an early `return`, a `try_()`), it is
easy to forget the `unlock` on one of them. `defer` fixes that: the call is registered once, right after the
lock, and runs however the function ends.

```seto
def read_total(m: ref[Mutex[i64]]) -> i64:
    v = m.lock()
    defer(m.unlock(v))
    if v > 100:
        return 100
    return v

m = mutex(250)
print(read_total(m))
print(read_total(m))
```

Output:

```text
100
100
```

Both calls take and return the lock correctly, through the early `return` and the normal one. A function
that borrows the mutex (`ref[Mutex[i64]]`) can lock it; only threads need their own handle from `share()`.
[defer and with](ch08-04-defer-and-with.md) explains `defer` in full.

### What a mutex can hold

`Mutex[T]` works for any `T`: a number, a string, a list, an object. Because `lock()` hands the whole value
over, a thread can change it in place, as the list example above showed.

A shared log is a typical case:

```seto
def record(m: Mutex[list[i64]], value: i64):
    log = m.lock()
    log.append(value)
    m.unlock(log)

empty: list[i64] = []
m = mutex(empty)
tasks: list[Task] = []
for i in range(1, 6):
    tasks.append(spawn(record, m.share(), i * 10))
for t in tasks:
    t.join()

log = m.lock()
total = 0
for v in log:
    total += v
print(len(log), total)
m.unlock(log)
```

Output:

```text
5 150
```

Five threads append to the same list, in an order that changes from run to run; the count and the total do
not.

## Atomic

For a plain shared counter a mutex is more than you need. An `Atomic` is a whole number (`i64`) that threads
can change without taking a lock:

| Call | Meaning |
|---|---|
| `Atomic()` / `Atomic(n)` | a new atomic, starting at `0` or at `n` |
| `a.add(n)` | adds `n` and returns the new value |
| `a.get()` | the current value |
| `a.share()` | another handle to the same atomic |

```seto
def count(a: Atomic, n: i64):
    for i in range(n):
        a.add(1)

hits = Atomic()
tasks: list[Task] = []
for i in range(4):
    tasks.append(spawn(count, hits.share(), 1000))
for t in tasks:
    t.join()
print(hits.get())

a = Atomic(10)
print(a.add(5))
print(a.get())
```

Output:

```text
4000
15
15
```

Every `add` happens as one indivisible step, so concurrent additions never overwrite each other. `add`
returns the new value, which makes an atomic a handy way to hand out unique numbers:

```seto
def worker(next_id: Atomic, out: Channel[i64]):
    out.send(next_id.add(1))

next_id = Atomic()
out = Channel[i64]()
tasks: list[Task] = []
for i in range(4):
    tasks.append(spawn(worker, next_id.share(), out.share()))
for t in tasks:
    t.join()

total = 0
for i in range(4):
    total += out.recv().unwrap()
print(total)
```

Output:

```text
10
```

Whichever worker runs first receives 1, the next 2, and so on, up to 4, each exactly once; their sum is
always 10.

## Which tool when?

| You want to... | Use |
|---|---|
| hand a value from one thread to another | `Channel` |
| let threads share one counter | `Atomic` |
| let threads share a larger value (list, table, object) | `Mutex` |
| give each thread its own part of the work | arguments to `spawn`, results over a `Channel` |

Prefer the first and last: giving each thread its own data and collecting results through a channel needs no
shared state at all, and is the easiest to reason about.

## Check your understanding

For a counter, identify the shared update that must happen atomically. For a set of related
fields, identify the whole sequence that needs protection under one lock.

## Summary

* `mutex(value)` makes a `Mutex[T]`; `lock()` takes the value out, `unlock(value)` puts it back, and other
  threads wait in between.
* Always pair `lock` with `unlock`, keep the interval short, never lock twice, and use `defer` for early
  exits.
* An `Atomic` is a shared `i64` with `add` (returning the new value) and `get`, and needs no lock.
* Share handles with `.share()`; a function that only borrows the handle may use it directly.
