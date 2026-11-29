# Concurrency

`spawn(f, args...)` runs a top-level function on a new OS thread and returns a `Task`; the
arguments are *moved* into the thread, so two threads never own the same value. Threads talk
through shared handles: `Channel[T]`, `Mutex[T]` and `Atomic`, each given to a thread with `.share()`.
`defer(call)` runs a call when the function exits (last deferred first), whichever way it leaves,
and `with resource as r:` calls `r.__exit__()` at the end of the block.

```seto
def square(n: i64, out: Channel[i64]):
    out.send(n * n)

def produce(count: i64, ch: Channel[i64]):
    for i in range(count):
        ch.send(i)
    ch.close()

def total_of(ch: Channel[i64], result: Channel[i64]):
    t = 0
    while True:
        match ch.recv():
            case Some(v):
                t += v
            case None:
                break
    result.send(t)

def work():
    defer(print("cleanup"))
    print("working")

results = Channel[i64]()
tasks: list[Task] = []
for i in range(1, 5):
    tasks.append(spawn(square, i, results.share()))
for t in tasks:
    t.join()
total = 0
for i in range(4):
    total += results.recv().unwrap()
print(total)                                  # 30

pipe = Channel[i64](2)                        # bounded: the producer waits for the consumer
answer = Channel[i64]()
p = spawn(produce, 100, pipe.share())
c = spawn(total_of, pipe.share(), answer.share())
p.join()
c.join()
print(answer.recv().unwrap())                 # 4950
work()
```
