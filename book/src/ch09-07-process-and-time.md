# The Process, Time and Random Numbers

This page covers the built-ins that deal with the running program itself: how it ends (`exit` and `panic`),
how long things take (`time_ms` and `sleep_ms`), and random numbers (`rand_seed` and `rand_int`). Command-line
arguments and environment variables, the other things a process knows about itself, are on
[Files and the Console](ch09-05-files-and-console.md).

| Function | Result | What it does |
|---|---|---|
| `exit(code)` | never returns | end the program with this exit status |
| `panic(message)` | never returns | print `seto: panic: message` to standard error and end with status 1 |
| `time_ms()` | `i64` | milliseconds since 1 January 1970 (UTC) |
| `sleep_ms(n)` | nothing | pause for `n` milliseconds |
| `rand_seed(n)` | nothing | start the random number sequence from the seed `n` |
| `rand_int(lo, hi)` | `i64` | the next random integer from `lo` to `hi`, **both included** |

## Exit status

Every program ends with an **exit status**, a number from 0 to 255 that tells whoever ran it whether it
worked. By convention 0 means success and anything else means failure. A Seto program ends in one of
three ways:

* It **reaches the end** of its statements: the status is 0.
* It calls **`exit(code)`**: the status is `code`, and nothing after the call runs. Only the low 8 bits
  count, so `exit(256)` is 0 and `exit(-1)` is 255.
* It **stops with an error**: a `panic`, an integer overflow, a division by zero, an index out of range, a
  failed `assert`, a `.unwrap()` of an empty `Option`. The message goes to standard error and the status is 1.

```seto
def run() -> i64:
    print("working")
    return 0

status = run()
if status != 0:
    exit(status)
print("finished normally")
```

Output:

```text
working
finished normally
```

`exit` is how a command-line tool reports a problem to the shell, so scripts can test `$?`:

```text
a = args()
if len(a) == 0:
    print("usage: tool FILE")
    exit(2)
print("processing " + a[0])
```

```sh
$ seto tool.seto; echo "status $?"
usage: tool FILE
status 2
$ seto tool.seto data.txt; echo "status $?"
processing data.txt
status 0
```

(`seto tool.seto` returns the program's own exit status.)

### Panics

`panic(message)` is the way to say "this should never happen". It writes `seto: panic: ` followed by the
message to standard error and ends the program with status 1. Everything that fails at run time uses the
same shape, with its own message:

```text
print("before")
panic("something is badly wrong")
```

Output before the failure:

```text
before
```

The program stops with exit status 1 and:

```text
seto: panic: something is badly wrong
```

```text
xs = [1, 2, 3]
print(xs.pop(10))
```

The program stops with exit status 1 and:

```text
seto: pop index out of range
```

A panic ends the program on the spot: it does not unwind the stack, calls scheduled with `defer` do not
run (the same is true of `exit`), and it cannot be caught. If a failure is something a caller could reasonably handle, return a `Result` instead
([Result and the try_ Method](ch06-03-result-and-try.md)); the full story of panics is in
[Panics and Exit Codes](ch06-04-panic-and-exit.md).

### Assertions

`assert(condition)` stops the program with `assertion failed` when the condition is false.
`assert_eq(a, b)` compares two values of the same type and, when they differ, prints both:

```seto
assert(1 + 1 == 2)
assert_eq(2 * 3, 6)
assert_eq("a" + "b", "ab")
assert_eq([1, 2], [1, 2])
print("all assertions hold")
```

Output:

```text
all assertions hold
```

```text
assert_eq(1 + 1, 3)
```

The program stops with exit status 1 and:

```text
seto: panic: assertion failed: left != right
  left: 2
 right: 3
```

These are the building blocks of `seto test`; see [Testing](ch10-06-testing.md).

## Time

`time_ms()` returns the current time as milliseconds since the Unix epoch, in UTC. It is a wall-clock time
(it follows the system clock), so it is good for timestamps and for timing things that take a noticeable
time, but it is not a high-resolution timer. `sleep_ms(n)` pauses the calling thread for at least `n`
milliseconds; zero or a negative number returns at once.

```seto
start = time_ms()
sleep_ms(50)
elapsed = time_ms() - start
print(elapsed >= 50)
print(time_ms() > 1700000000000)
```

Output:

```text
true
true
```

A helper that times a piece of work:

```seto
def fib(n: i64) -> i64:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

t0 = time_ms()
result = fib(30)
t1 = time_ms()
print(result)
print("took at most a few seconds: " + str(t1 - t0 < 5000))
```

Output:

```text
832040
took at most a few seconds: true
```

There is no calendar support (no dates, time zones or formatting): `time_ms()` gives you the number, and
turning it into a date is up to your program. Because `sleep_ms` only pauses the calling thread, other
threads started with `spawn` keep running while one sleeps ([Concurrency](ch08-00-concurrency.md)).

## Random numbers

The random numbers come from a fast pseudo-random generator, not from the operating system. Two things
follow from that:

* **The sequence is reproducible.** Seeding with `rand_seed(n)` starts the sequence at a fixed place, so
  the same seed always gives the same numbers. That is exactly what you want for tests.
* **The sequence is the same on every run unless you seed it.** A program that never calls `rand_seed`
  starts from the same default seed each time, so it prints the same "random" numbers on every run. To get
  different numbers each run, seed it from the clock: `rand_seed(time_ms())`.

`rand_int(lo, hi)` returns an integer from `lo` to `hi` *inclusive* (a die is `rand_int(1, 6)`). If `lo` is
greater than `hi` the program stops with an error.

```seto
rand_seed(42)
print(rand_int(1, 6), rand_int(1, 6), rand_int(1, 6))
rand_seed(42)
print(rand_int(1, 6), rand_int(1, 6), rand_int(1, 6))
print(rand_int(5, 5))
```

Output:

```text
2 6 6
2 6 6
5
```

The two lines are identical because the seed was reset in between. Over many draws the values are spread
evenly over the range:

```seto
rand_seed(1)
counts = [0] * 6
for i in range(6000):
    counts[rand_int(1, 6) - 1] += 1
for face in range(6):
    print(str(face + 1) + ": " + str(counts[face]))
```

Output:

```text
1: 959
2: 957
3: 957
4: 960
5: 959
6: 958
```

```seto
rand_seed(time_ms())
secret = rand_int(1, 100)
print(secret >= 1 and secret <= 100)
```

Output:

```text
true
```

### Shuffling a list

There is no built-in shuffle, but with `rand_int` it takes a few lines (swap each position with a random
earlier one):

```seto
def shuffle(xs: mut[list[i64]]):
    i = len(xs) - 1
    while i > 0:
        j = rand_int(0, i)
        tmp = xs[i]
        xs[i] = xs[j]
        xs[j] = tmp
        i -= 1

rand_seed(7)
cards = [1, 2, 3, 4, 5, 6]
shuffle(cards)
print(sorted(cards))
```

Output:

```text
[1, 2, 3, 4, 5, 6]
```

The generator is not suitable for anything that needs unpredictable numbers, such as passwords or keys.

## Summary

* A program ends with status 0 at the end of its statements, with the status you give to `exit`, or with
  status 1 after a `panic` or a run-time error.
* `assert` and `assert_eq` stop the program with a message when a check fails.
* `time_ms()` is wall-clock milliseconds since 1970; `sleep_ms(n)` pauses the calling thread.
* `rand_seed(n)` and `rand_int(lo, hi)` give a reproducible pseudo-random sequence; `lo` and `hi` are both
  possible results, and the default seed is the same on every run.
