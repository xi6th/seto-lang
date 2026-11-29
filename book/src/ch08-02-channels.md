# Channels

A message can have a new owner after a send. Follow it through the queue and into the
receiver, then consider what should happen when the last message has already been read.

A **channel** is a queue that connects threads. One thread puts values in with `send`, another takes them
out with `recv`. Values are *moved* through the channel: after `send` the sender no longer has the value,
and `recv` gives the receiver sole ownership of it. That is why no two threads can ever hold the same value
and no locking of the data is needed.

`Channel[T]` is generic: a `Channel[i64]` carries integers, a `Channel[str]` carries strings, a
`Channel[list[i64]]` carries whole lists.

## Creating a channel

The element type has to be known, since nothing else would say what the channel carries:

```text
ch = Channel()
```

The compiler says:

```text
main.seto: error: line 1: cannot infer the type parameter T of Channel; write Channel[...](...)
     1 | ch = Channel()
       | ^^^^^^^^^^^^^^
```

Write it in brackets or give the variable a type. The optional argument is the **capacity**:

* `Channel[T]()` is unbounded: `send` never waits.
* `Channel[T](n)` is *bounded*: it holds at most `n` values, and `send` waits while the channel is full.

Used within one thread, a channel is a simple queue:

```seto
ch = Channel[i64]()
ch.send(1)
ch.send(2)
print(len(ch))
print(ch.recv())
print(ch.recv())
print(ch.try_recv())
```

Output:

```text
2
Option[i64].Some(1)
Option[i64].Some(2)
Option[i64].Nothing
```

`recv` returns an `Option`, here `Some(1)` and `Some(2)`; `len` is the number of waiting values. The last
call, `try_recv`, is the non-waiting version: it returns `None` straight away when the channel is empty.

## The operations

Picture a sender that sends two values and closes the channel before the receiver wakes up.
The receiver can still take both queued values. It sees the end of the stream only after it
has drained them.

| Call | Meaning |
|---|---|
| `Channel[T](capacity)` | create a channel; `0` (the default) means unbounded |
| `ch.send(value)` | move a value in; waits if a bounded channel is full; returns `False` if the channel is closed |
| `ch.recv()` | take the oldest value, waiting if there is none; `None` once the channel is closed *and* empty |
| `ch.try_recv()` | like `recv`, but returns `None` at once instead of waiting |
| `ch.close()` | no more values will be sent |
| `ch.is_closed()` | `True` after `close()` |
| `len(ch)` | the number of values waiting |
| `ch.share()` / `ch.clone()` | another handle to the same channel |

Two points deserve emphasis.

**`recv` waits.** If the channel is empty and open, `recv` blocks until another thread sends something or
closes the channel. If nobody ever will, the program waits forever; there is no deadlock detection. The
rule of thumb is that every `recv` loop needs a thread that eventually `close`s the channel (below), or a
known number of values to read.

**Sending moves the value.** A string put into a channel belongs to the channel until someone receives it:

```text
ch = Channel[str]()
msg = "hi" + "!"
ch.send(msg)
print(msg)
```

The compiler says:

```text
main.seto: error: line 4: use of moved value 'msg' (moved at line 3)
     4 | print(msg)
       | ^^^^^^^^^^
```

## Closing a channel

`close()` tells receivers that no more values are coming. Values that were already sent are still
delivered; only after they have all been received does `recv` return `None`. Sending to a closed channel
does nothing and returns `False`:

```seto
ch = Channel[i64](3)
ch.send(1)
ch.send(2)
ch.close()
print(ch.recv())
print(ch.recv())
print(ch.recv())
print(ch.is_closed())
print(ch.send(3))
```

Output:

```text
Option[i64].Some(1)
Option[i64].Some(2)
Option[i64].Nothing
true
false
```

This is the signal that ends a receiving loop. A receiver reads until it gets `None`:

```seto
def producer(ch: Channel[i64], n: i64):
    for i in range(n):
        ch.send(i)
    ch.close()

def consumer(ch: Channel[i64], result: Channel[i64]):
    total = 0
    while True:
        match ch.recv():
            case Some(v):
                total += v
            case None:
                break
    result.send(total)

pipe = Channel[i64](4)
result = Channel[i64]()
p = spawn(producer, pipe.share(), 100)
c = spawn(consumer, pipe.share(), result.share())
p.join()
c.join()
print(result.recv().unwrap())
```

Output:

```text
4950
```

The producer sends 0 to 99 and closes the channel. The consumer adds them up, leaves its loop when `recv`
returns `None`, and sends the total (4950) over a second channel. The pipe has capacity 4, so the producer
cannot get more than four values ahead; when it is ahead, `send` waits for the consumer. A bounded channel is
how you keep a fast producer from filling the memory while a slow consumer catches up.

## Moving heap values

A channel moves whole strings, lists and objects without copying their contents. The receiver gets
ownership, and can change what it receives:

```seto
def make(out: Channel[list[i64]]):
    out.send([1, 2, 3])
    out.send([4, 5])

out = Channel[list[i64]]()
spawn(make, out.share()).join()
a = out.recv().unwrap()
b = out.recv().unwrap()
print(a, b)
a.append(0)
print(a)
```

Output:

```text
[1, 2, 3] [4, 5]
[1, 2, 3, 0]
```

## A pipeline

Channels compose: one thread's output channel is the next thread's input. Here three stages run at once, and
the main thread is the last one, summing the squares of 1 to 5:

```seto
def numbers(out: Channel[i64]):
    for i in range(1, 6):
        out.send(i)
    out.close()

def squares(inp: Channel[i64], out: Channel[i64]):
    while True:
        match inp.recv():
            case Some(v):
                out.send(v * v)
            case None:
                break
    out.close()

a = Channel[i64](2)
b = Channel[i64](2)
s1 = spawn(numbers, a.share())
s2 = spawn(squares, a.share(), b.share())

total = 0
while True:
    match b.recv():
        case Some(v):
            total += v
        case None:
            break
s1.join()
s2.join()
print(total)
```

Output:

```text
55
```

Each stage closes its output when its input ends, and the close travels down the chain: `numbers` closes
`a`, `squares` sees `None` and closes `b`, and the loop in `main` ends. The result, 1 + 4 + 9 + 16 + 25, is
55.

## A pool of workers

To spread many jobs over a few threads, start the workers first, feed the jobs into one channel, and collect
the answers from another. All workers receive from the same job channel, and the channel hands each job to
exactly one of them:

```seto
def worker(jobs: Channel[i64], results: Channel[i64]):
    while True:
        match jobs.recv():
            case Some(n):
                results.send(n * n)
            case None:
                break

jobs = Channel[i64](10)
results = Channel[i64](10)
workers: list[Task] = []
for i in range(3):
    workers.append(spawn(worker, jobs.share(), results.share()))

for n in range(1, 7):
    jobs.send(n)
jobs.close()

for w in workers:
    w.join()

total = 0
for i in range(6):
    total += results.recv().unwrap()
print(total)
```

Output:

```text
91
```

Which worker takes which number varies from run to run, so the program prints only the sum, 91, which does
not. That is a good habit in concurrent code: print results that do not depend on which thread was faster.
Closing `jobs` after the last job is what lets every worker leave its loop.

## Check your understanding

Trace one message from the sender to the receiver in the pipeline example. Then trace what the
receiver does when there is no more work and the channel closes.

## Summary

* A `Channel[T]` is a queue between threads; `Channel[T]()` is unbounded and `Channel[T](n)` holds at most
  `n` values.
* `send` moves a value in, `recv` moves one out and returns an `Option`; `try_recv` never waits.
* `close()` ends the stream: pending values are still delivered, then `recv` returns `None`.
* `recv` on an empty open channel waits as long as it takes, so make sure someone will send or close.
* Pass `ch.share()` to threads to keep your own handle.
* Channels carry strings, lists and objects without copying, and make pipelines and worker pools easy.
