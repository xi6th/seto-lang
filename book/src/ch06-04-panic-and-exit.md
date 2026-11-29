# Panics and Exit Codes

Think about what the caller can do next. A missing file might lead to a different path or a
message asking for another file. A failed internal assertion tells you to investigate the
program's assumptions.

`Option` and `Result` are for failures a caller can reasonably deal with. Some failures are not like that:
an index past the end of a list, an integer that does not fit its type, a `panic` that the programmer wrote
because "this should never happen". These **stop the program** with a message. This page covers what they
look like, how to cause one deliberately, and how a program tells the shell whether it succeeded.

## panic

`panic(message)` stops the program at once. The message is printed to the standard error stream, prefixed
with `seto: panic:`, and the program exits with status 1:

```text
print("before")
panic("something went wrong")
print("after")
```

Running it prints this and exits with status 1:

```text
before
seto: panic: something went wrong
```

`before` is printed, the panic ends the program, and `after` never runs. The argument must be a string:

```text
panic(5)
```

The compiler says:

```text
main.seto: error: line 1: panic expects ref[str], got i64
     1 | panic(5)
       | ^^^^^^^^
```

A panic is the right response to a bug: a state the program should never reach. It is not a way to report
an expected failure; for that, return a `Result`.

### What a panic does not do

A panic stops the whole process immediately. Functions further up the call stack do not get to continue,
and calls registered with `defer` do **not** run:

```text
def f():
    defer(print("deferred in f"))
    panic("failed")

f()
```

Running it prints this and exits with status 1:

```text
seto: panic: failed
```

Nothing is printed except the panic message. A panic inside a thread started with `spawn` also ends the
whole program, not only that thread; see [Threads with spawn](ch08-01-spawn-and-tasks.md).

## assert and assert_eq

`assert` and `assert_eq` check a condition that must hold and panic if it does not. They are built in.

`assert(condition)` panics with `assertion failed` when the condition is false:

```text
x = 2
assert(x == 3)
```

Running it prints this and exits with status 1:

```text
seto: panic: assertion failed
```

`assert_eq(left, right)` compares two values and, when they differ, prints both, which is usually what you
want to see:

```text
assert_eq(1 + 1, 3)
```

Running it prints this and exits with status 1:

```text
seto: panic: assertion failed: left != right
  left: 2
 right: 3
```

```text
assert_eq([1, 2], [1, 3])
```

Running it prints this and exits with status 1:

```text
seto: panic: assertion failed: left != right
  left: [1, 2]
 right: [1, 3]
```

It works for numbers, strings, lists and the other comparable types. When the assertions hold, they print
nothing and the program carries on:

```seto
x = 10
assert(x > 3)
assert_eq(x, 10)
assert_eq("a" + "b", "ab")
print("all assertions passed")
```

Output:

```text
all assertions passed
```

Assertions are checks, not error handling. Use them to state what you believe is true at a point in the
program, in tests, and for conditions that only a bug could violate.

## Run-time errors

The language itself panics when an operation cannot be carried out. You never have to write these checks
yourself, and the program never continues with a wrong answer. Each message is printed as
`seto: <message>`, and the exit status is 1.

### Integer overflow

Integer arithmetic is checked. Adding to a `u8` that holds 200 would give 300, which a `u8` cannot hold:

```text
b: u8 = 200
print(b + 100)
```

Running it prints this and exits with status 1:

```text
seto: integer overflow
```

The same happens for every type and operator that can overflow: `+`, `-`, `*`, unary `-`, `**` and `<<`,
at every width. The largest and smallest values of each type are covered in
[Integer Types](ch02-02-integers.md).

Checking has a small cost, so there is a switch to turn it off. A program built with `--release` *wraps
around* instead, as machine arithmetic does, and the same line prints `44`:

```text
$ seto prog.seto --release
44
```

Casts between integer types never panic: `u8(300)` is `44` in both modes. They exist to say "wrap here on
purpose".

### Division by zero

Integer division and remainder by zero are errors, whatever the operands:

```text
x = 5
y = 0
print(x // y)
```

Running it prints this and exits with status 1:

```text
seto: integer division or modulo by zero
```

(Floating-point division does not stop; it follows the usual rules for infinities and NaN.)

### Index and key errors

Reading outside a list or string, or asking a dictionary for a key it does not hold, panics with the line
of the access:

```text
xs = [1, 2, 3]
print(xs[1])
print(xs[3])
```

Running it prints this and exits with status 1:

```text
2
seto: line 3: list index out of range
```

```text
d: dict[str, i64] = {"a": 1}
print(d["b"])
```

Running it prints this and exits with status 1:

```text
seto: line 2: key not found: 'b'
```

Negative indexes count from the end, so `xs[-1]` is the last element of `xs`. When a missing key is a normal
possibility, use `get`, which returns an `Option` and never panics:

```seto
d: dict[str, i64] = {"a": 1}
print(d.get("a"))
print(d.get("b"))
print(d.get("b").unwrap_or(0))
```

Output:

```text
Option[i64].Some(1)
Option[i64].Nothing
0
```

Other operations that stop the program include popping from an empty list, `chr` with a value outside 0 to
255, a shift by 64 or more, and `**` with a negative exponent. Each has its own message, and each has a
non-panicking counterpart or a check you can make first (`len(xs) > 0`, for example).

## Exit codes

When a program ends, it hands the shell a number, the **exit status**. By convention `0` means success and
anything else means failure, and scripts and build tools rely on it.

* A program that reaches its end exits with `0`.
* A panic or a failed run-time check exits with `1`.
* `exit(code)` ends the program at once with the status you choose.

```text
def run(code: i64):
    print("exiting with", code)
    exit(code)

run(7)
print("not reached")
```

Running it prints this and exits with status 7:

```text
exiting with 7
```

`exit` flushes what was printed and then stops, and like `panic` it does not run deferred calls. Use it in
the places where a command-line program has decided that it cannot continue:

```text
def check_args(args: ref[list[str]]):
    if len(args) < 1:
        print("usage: prog <name>")
        exit(2)

check_args(args())
print("have an argument")
```

With no command-line arguments, this prints the usage line and exits with status 2:

```text
usage: prog <name>
```

`args()` returns the command-line arguments as a list of strings (not counting the program's own name); see
[The Process, Time and Random Numbers](ch09-07-process-and-time.md).

The shell makes the status available as `$?`:

```text
$ ./prog
usage: prog <name>
$ echo $?
2
```

## Which one should I use?

| Situation | Use |
|---|---|
| A search may find nothing | `Option` |
| An operation can fail and the caller should know why | `Result` |
| A mistake in the program, "cannot happen" | `panic`, `assert`, `unwrap` / `expect` |
| The user gave bad input and the program should stop | print a message and `exit(code)` |
| A condition that tests should confirm | `assert`, `assert_eq` |

## Check your understanding

Consider a missing input file and an impossible internal state separately. Decide which one a
caller could recover from and which is evidence of a programming error.

## Summary

* `panic(message)` stops the program with `seto: panic: message` and status 1. It runs no deferred calls.
* `assert(cond)` and `assert_eq(a, b)` panic when a check fails; `assert_eq` shows both values.
* Overflow, division by zero, bad indexes and missing keys stop the program with a message; `--release`
  turns overflow checking into wrap-around.
* `unwrap` and `expect` turn an empty `Option` or an `Err` into a panic.
* A program's exit status is `0` for success, `1` after a panic, and whatever you pass to `exit(code)`.
