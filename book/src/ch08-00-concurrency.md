# Concurrency

Before adding threads, draw the work each part can do independently and the information it
needs to pass back. This gives you a place to decide when to hand off a value and when to
share it.

A modern computer has several processor cores, and a program that uses only one of them leaves most of the
machine idle. **Concurrency** means doing several things at once: reading from the network while computing,
splitting a large calculation across cores, or serving many clients together.

Seto runs concurrent code on ordinary operating-system **threads**. A thread is an independent flow of
execution inside the program, with its own stack, scheduled by the operating system. Starting one is a
single call:

```seto
def square(n: i64, out: Channel[i64]):
    out.send(n * n)

results = Channel[i64]()
tasks: list[Task] = []
for i in range(1, 5):
    tasks.append(spawn(square, i, results.share()))
for t in tasks:
    t.join()

total = 0
for i in range(4):
    total += results.recv().unwrap()
print(total)
```

Output:

```text
30
```

Four threads each square a number and send the answer through a **channel**; the main thread waits for all
of them to finish (`join`), collects the answers and adds them up: 1 + 4 + 9 + 16 = 30. The pieces are the
subject of this chapter:

* `spawn` starts a thread and returns a `Task`; `join` waits for it.
* A `Channel` carries values from one thread to another.
* A `Mutex` lets threads take turns changing one shared value, and an `Atomic` is a shared counter.
* `defer` and `with` make sure cleanup happens however a function ends.
* Data parallelism, the last page, runs the *same* work on many elements at once with
  `for i in parallel(range(n)):`, and sorts and adds big lists on every core, with the same answers whatever the
  number of CPUs.

## Why concurrent programs are hard, and what Seto does about it

The classic danger in threads is the **data race**: two threads use the same piece of memory at the same
time and at least one of them changes it. The results are unpredictable and usually wrong in ways that
vary from run to run.

Seto removes the problem at the source with the rule you already know from
[chapter 3](ch03-00-ownership.md): **every value has exactly one owner**. Applied to threads, the rule
becomes:

* The arguments of `spawn` are **moved into** the new thread. After the call the starting thread no longer
  has them, and the compiler rejects any attempt to use them. A value cannot be seen by two threads at once
  because it only ever belongs to one.
* Threads that need to *talk* use a few special handles, `Channel`, `Mutex` and `Atomic`, which are made
  for sharing. A handle is passed on with `.share()`, which gives the new thread its own reference to the
  same channel, mutex or atomic. Values sent through a channel move from the sender to the receiver.

So there is no way, in ordinary code, to write a data race, and none of the programs in this chapter needs
a lock around plain data. The compiler's messages, shown on each page, are the enforcement.

## Who owns what

A picture of the example above makes the rules concrete. The main thread owns the `results` channel and the
list of tasks. Each `spawn` call hands a new thread its own *reference* to the channel (`results.share()`)
and its own number `i`. Nothing else is shared:

```text
main thread                      worker threads
-----------                      --------------
results  (channel)  <--------+   out  (a handle to the same channel)
tasks    (list of Task)      |   n    (the thread's own number)
                             +-- out.send(n * n)    the value moves into the channel
```

The only shared object is the channel, and it is built to be shared. The numbers that each thread works
with are not shared at all: `i` is *copied* into the thread, and the answer travels back as a message. A
program organised this way, with data owned by one thread and results sent as messages, does not need locks
and cannot race.

When state really must be shared, [`Mutex`](ch08-03-mutex-and-atomic.md) and
[`Atomic`](ch08-03-mutex-and-atomic.md) are the two ways in, and they follow the same rule: while a thread
is using the value, the value belongs to that thread.

## What is in this chapter

* [Threads with spawn](ch08-01-spawn-and-tasks.md): starting, joining and passing arguments.
* [Channels](ch08-02-channels.md): sending values between threads, pipelines and worker pools.
* [Mutex and Atomic](ch08-03-mutex-and-atomic.md): shared state and shared counters.
* [defer and with](ch08-04-defer-and-with.md): guaranteed cleanup, which matters most when something
  can fail halfway.

## Check your understanding

Sketch the values one worker creates, receives and returns. Mark each point where ownership
crosses a thread boundary.
