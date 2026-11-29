# Threads with spawn

A task handle gives you a place to collect the result of work you started earlier. Look for
something the original thread can do between spawning and joining. If it joins immediately, it
waits before doing any other work.

`spawn(function, arguments...)` starts the function on a new thread, passing it the arguments, and returns
immediately with a `Task`. The calling thread carries on while the new one runs. `task.join()` waits until
the task's function has returned.

```seto
def hello(id: i64):
    print("hello from thread " + str(id))

t = spawn(hello, 1)
t.join()
print("main continues")
```

Output:

```text
hello from thread 1
main continues
```

The program prints the greeting from the new thread, then, because `main` called `join`, continues. Without
the `join` the two threads would run side by side and either line could come first.

## What can be spawned

`spawn` takes the *name* of a function, followed by the arguments the function expects, in order. The
function must be an ordinary, non-generic function at the top level, and it must not return a value. The
compiler checks all of it.

The argument types are checked as for a normal call:

```text
def f(x: i64):
    print(x)

spawn(f, "s")
```

The compiler says:

```text
main.seto: error: line 4: f expects i64, got str
     4 | spawn(f, "s")
       | ^^^^^^^^^^^^^
```

```text
def f(x: i64):
    print(x)

spawn(f)
```

The compiler says:

```text
main.seto: error: line 4: f() is missing the argument 'x'
     4 | spawn(f)
       | ^^^^^^^^
```

A function with a result is rejected, because there would be nowhere to put it. A thread reports back
through a channel instead (see [Channels](ch08-02-channels.md)):

```text
def f() -> i64:
    return 1

spawn(f)
```

The compiler says:

```text
main.seto: error: line 4: a spawned function cannot return a value; send results through a Channel
     4 | spawn(f)
       | ^^^^^^^^
```

## Arguments move into the thread

The arguments of `spawn` are moved into the new thread, exactly like arguments of any function that takes
ownership. A list handed to a thread belongs to that thread, which may even change it:

```seto
def total(xs: list[i64], out: Channel[i64]):
    t = 0
    for x in xs:
        t += x
    out.send(t)

data = [1, 2, 3, 4, 5]
out = Channel[i64]()
spawn(total, data, out.share()).join()
print(out.recv().unwrap())
```

Output:

```text
15
```

`data` has been moved into the thread, so the starting thread must not touch it afterwards. This is the
rule that keeps threads from sharing memory by accident, and the compiler enforces it:

```text
def total(xs: list[i64], out: Channel[i64]):
    out.send(len(xs))

data = [1, 2, 3]
out = Channel[i64]()
spawn(total, data, out.share())
print(len(data))
```

The compiler says:

```text
main.seto: error: line 7: use of moved value 'data' (moved at line 6)
     7 | print(len(data))
       | ^^^^^^^^^^^^^^^^
```

If both threads need the data, give the thread a copy, `spawn(total, data.clone(), ...)`, and keep the
original, or have the thread send its result back.

Objects move in the same way, along with everything they own:

```seto
class Job:
    def __init__(self, name: str, n: i64):
        self.name = name
        self.n = n

def run(job: Job, out: Channel[str]):
    out.send(job.name + " ran " + str(job.n))

out = Channel[str]()
spawn(run, Job("build", 3), out.share()).join()
print(out.recv().unwrap())
```

Output:

```text
build ran 3
```

### Borrowed parameters are not allowed

Because the thread owns its arguments, the function it runs must *take* them. A `ref[...]` parameter is
a borrow, and a borrow cannot outlive the borrowing code, so the compiler refuses:

```text
def look(s: ref[str]):
    print(s)

spawn(look, "x")
```

The compiler says:

```text
main.seto: error: line 4: look borrows a parameter (ref[str]); a thread's arguments are moved into it, so take them by value
     4 | spawn(look, "x")
       | ^^^^^^^^^^^^^^^^
```

Declare the parameter by value (`s: str`) and the thread receives the string itself.

The same applies to a handle that someone else owns. A function that only *borrows* a channel cannot give
it away to a thread:

```text
def w(c: Channel[i64]):
    c.send(1)

def outer(c: ref[Channel[i64]]):
    spawn(w, c)

outer(Channel[i64]())
```

The compiler says:

```text
main.seto: error: line 5: cannot move a borrowed Channel[i64] value out of its owner; use .clone() to copy it
     5 |     spawn(w, c)
       |     ^^^^^^^^^^^
```

## Handles are shared, not moved

A `Channel`, `Mutex` or `Atomic` is a handle to something shared. Passing the handle itself to `spawn` moves
it, so the starting thread loses it:

```text
def put(out: Channel[i64]):
    out.send(1)

out = Channel[i64]()
spawn(put, out).join()
print(out.recv())
```

The compiler says:

```text
main.seto: error: line 6: use of moved value 'out' (moved at line 5)
     6 | print(out.recv())
       | ^^^^^^^^^^^^^^^^^
```

To keep using the channel, pass `out.share()`. That creates another handle to the same channel and gives
*that* to the thread:

```seto
def put(n: i64, out: Channel[i64]):
    out.send(n)

out = Channel[i64]()
a = spawn(put, 1, out.share())
b = spawn(put, 2, out.share())
a.join()
b.join()
x = out.recv().unwrap()
y = out.recv().unwrap()
print(x + y)
```

Output:

```text
3
```

The two threads may send in either order, so the program adds the two values instead of printing them one
by one: the sum is the same on every run.

## Many threads

Collect the tasks in a list and join them all. The loop `for i in range(...)` in the example below starts
four threads before it waits for any of them, so they genuinely run together:

```seto
def add_many(a: Atomic, n: i64):
    for i in range(n):
        a.add(1)

hits = Atomic()
tasks: list[Task] = []
for i in range(4):
    tasks.append(spawn(add_many, hits.share(), 1000))
for t in tasks:
    t.join()
print(hits.get())
```

Output:

```text
4000
```

Each of the four threads adds one thousand times to the same `Atomic` counter; the total is always 4000.
([Atomic](ch08-03-mutex-and-atomic.md) is explained two pages on.)

A task can be joined more than once, and joining a task that has already finished returns at once.

## Tasks that are not joined

Joining is how a thread tells you it has finished, but you do not have to join every task. When `main`
reaches its end, the program **waits for all running threads** before it exits:

```seto
def work(a: Atomic):
    for i in range(1000):
        a.add(1)

def report(a: ref[Atomic]):
    print("total", a.get())

total = Atomic()
for i in range(4):
    spawn(work, total.share())
defer(report(total))
print("main is finishing")
```

Output:

```text
main is finishing
total 4000
```

`defer` (see [defer and with](ch08-04-defer-and-with.md)) runs the report at the end of the program, after
the waiting, which is why the total is complete. The message from `main` itself comes first.

## A panic in a thread ends the program

A thread that panics does not die quietly: the panic message is printed and the **whole program** exits
with status 1, even if the main thread was in the middle of something else.

```text
def boom():
    panic("worker failed")

t = spawn(boom)
t.join()
print("after join")
```

Running it prints this and exits with status 1:

```text
seto: panic: worker failed
```

`after join` is never printed. If a thread's job may fail in an expected way, return the failure to the main
thread through a channel as a `Result`, rather than panicking.

## How many threads?

Threads are real operating-system threads with their own stacks, so each one costs memory and a little time
to start. They are the right tool for a handful to a few hundred concurrent jobs. For a large number of small
jobs, start a fixed number of worker threads and give them the work through a channel; the
[next page](ch08-02-channels.md) shows how.

## Check your understanding

Spawn a function that computes a number, then use the task handle to retrieve it. Identify
which work the main thread can do before waiting for the result.

## Summary

* `spawn(f, args...)` runs the top-level function `f` on a new thread and returns a `Task`; `task.join()`
  waits for it.
* The function must be non-generic, take its parameters by value, and return nothing.
* The arguments move into the thread, so using them afterwards is a compile error; share channels, mutexes
  and atomics with `.share()`.
* Results come back through a `Channel`.
* At the end of `main` the program waits for unfinished threads.
* A panic in any thread ends the whole program.
