# defer and with

When a function acquires a resource, look for every way it can leave the current scope.
Keeping the cleanup close to acquisition makes it easier to see what happens on an early
return.

Some actions must happen when a piece of code is finished, however it finishes: close a file, release a
lock, print a final line, destroy a connection. Putting the action at the end of the function works until
the function gains a second way out, an early `return` or a failure passed up by `try_()`, and then it is
forgotten on one path.

`defer` and `with` attach the cleanup to the *start* of the work instead. This page covers both. They are
in the concurrency chapter because that is where cleanup mistakes (a lock never released) hurt most, but
they work everywhere.

## defer

`defer(call)` registers a call to run when the enclosing function exits:

```seto
def work():
    defer(print("cleanup"))
    print("working")
    print("still working")

work()
```

Output:

```text
working
still working
cleanup
```

`cleanup` is registered first but runs last, after the body has finished.

### Order

Deferred calls run in **reverse order of registration**: the last one registered runs first. That mirrors
how things are usually set up and torn down, because the last thing opened should be the first closed:

```seto
def order():
    defer(print("first deferred"))
    defer(print("second deferred"))
    defer(print("third deferred"))
    print("body")

order()
```

Output:

```text
body
third deferred
second deferred
first deferred
```

### Arguments are evaluated when `defer` runs

The arguments of the deferred call are worked out at the moment of the `defer` statement, not when the call
finally happens:

```seto
def show(n: i64):
    print("n=" + str(n))

def args_now():
    x = 1
    defer(show(x))
    x = 2
    print("x is " + str(x))

args_now()
```

Output:

```text
x is 2
n=1
```

The deferred call captured `x` when it was `1`, even though `x` is `2` by the time the function ends.

### Every way out

The deferred call runs on *every* exit from the function: falling off the end, an early `return`, or a
failure handed up by [`try_()`](ch06-03-result-and-try.md):

```seto
def early(flag: bool) -> i64:
    defer(print("cleanup"))
    if flag:
        return 1
    print("not early")
    return 2

def parse(text: ref[str]) -> Result[i64, str]:
    defer(print("done parsing " + text))
    n = parse_int(text).try_()
    return Ok(n * 2)

print(early(True))
print(early(False))
print(parse("21"))
print(parse("x"))
```

Output:

```text
cleanup
1
not early
cleanup
2
done parsing 21
Result[i64, str].Ok(42)
done parsing x
Result[i64, str].Err('invalid integer: x')
```

`cleanup` is printed before each value that `print` shows, because the function (and so its deferred call)
finished before `print` received the result.

### Resources

The natural use is releasing a resource right after acquiring it, so the two stay together on the page:

```seto
class Resource:
    def __init__(self, name: str):
        self.name = name
        print("open " + self.name)

    def close(self):
        print("close " + self.name)

def use():
    a = Resource("a")
    defer(a.close())
    b = Resource("b")
    defer(b.close())
    print("using a and b")

use()
```

Output:

```text
open a
open b
using a and b
close b
close a
```

`b` is closed before `a`, the reverse of the order they were opened.

### The rules of defer

* **It takes a call.** `defer(1)` is rejected; you defer a function or method call.
* **It cannot appear in a loop.** A deferred call runs when the *function* exits, so a `defer` in a loop
  would pile up one call per iteration. The compiler refuses rather than guess what you want:

```text
def f():
    for i in range(2):
        defer(print("x"))

f()
```

The compiler says:

```text
main.seto: error: line 3: defer inside a loop is not supported (it would run once per iteration at function exit)
     3 |         defer(print("x"))
       |         ^^^^^^^^^^^^^^^^^
```

* **A borrowed variable must live until the end.** If the deferred call only borrows a variable (a `ref`
  parameter), the variable must still exist when the call runs, so it has to be declared at the top level of
  the function, not inside an `if` or a block that ends sooner:

```text
def look(s: ref[str]):
    print(s)

def f():
    if True:
        inner = "a" + "b"
        defer(look(inner))

f()
```

The compiler says:

```text
main.seto: error: line 7: a deferred call may only borrow a variable that lives until the function ends (declare it at the top level of the function)
     7 |         defer(look(inner))
       |         ^^^^^^^^^^^^^^^^^^
```

```seto
def look(s: ref[str]):
    print(s)

def g():
    tag = "g" + "!"
    defer(look(tag))
    print("in g")

g()
```

Output:

```text
in g
g!
```

* **An owned value is moved into the deferred call.** If the call takes its argument by value, the value is
  handed over at the `defer` and cannot be used afterwards by the function.

### Where defer does *not* run

`defer` is about functions *finishing*. If the program is stopped, nothing finishes: a
[panic](ch06-04-panic-and-exit.md) or a call to `exit` ends the process at once, and deferred calls do not
run. Keep that in mind for cleanup that matters beyond the process (a file that must be flushed): do it on
the normal paths and make the panic the exception.

### In the main program

At the top level of a program, `defer` runs when the program ends, after all other threads have been
waited for:

```seto
defer(print("main deferred"))
print("end of main")
```

Output:

```text
end of main
main deferred
```

## with

A **`with` statement** gives a resource a clear, visible extent. The object is created at the top, used
in an indented block, and cleaned up by calling its `__exit__` method when the block ends:

```seto
class Conn:
    def __init__(self, name: str):
        self.name = name
        print("connect " + self.name)

    def __exit__(self):
        print("disconnect " + self.name)

with Conn("db") as c:
    print("querying " + c.name)
print("after")

with Conn("cache"):
    print("anonymous")
```

Output:

```text
connect db
querying db
disconnect db
after
connect cache
anonymous
disconnect cache
```

`as c` names the object inside the block; leave it out if the block does not need it. `__exit__` runs when
the block is finished, and before the line after it.

`with` statements nest, and clean up innermost first:

```seto
class Conn:
    def __init__(self, name: str):
        self.name = name

    def __exit__(self):
        print("disconnect " + self.name)

def f():
    with Conn("db") as c:
        with Conn("log") as l:
            print("inside both")
    print("done")

f()
```

Output:

```text
inside both
disconnect log
disconnect db
done
```

### The rules of with

The class must have an `__exit__` method:

```text
class R:
    n: i64

with R(1):
    pass
```

The compiler says:

```text
main.seto: error: line 4: R has no __exit__ method, so it cannot be used with `with`
     4 | with R(1):
       | ^^^^^^^^^^
```

And the block must run to its end. A `return`, `break` or `continue` inside would leave the block through the
side and skip the cleanup, so the compiler forbids them there:

```text
class R:
    n: i64

    def __exit__(self):
        pass

def f() -> i64:
    with R(1):
        return 5
    return 0

print(f())
```

The compiler says:

```text
main.seto: error: line 8: a with body cannot return, break or continue (the cleanup would be skipped); use defer or a destructor
     8 |     with R(1):
       |     ^^^^^^^^^^
```

Put the `return` after the block, or use `defer`, which has no such restriction.

## Choosing between defer, with and destructors

There are three ways to tie cleanup to a scope, and they fit different cases.

| Tool | Cleanup happens | Best for |
|---|---|---|
| `defer(call)` | when the function exits, in reverse order | a one-off action, releasing a lock, a final message |
| `with R() as r:` | at the end of the indented block | a resource with a clear, visible extent |
| `__del__` (destructor) | when the owning value is dropped | cleanup that belongs to a *type*, so it can never be forgotten; see [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md) |

When a type always needs cleaning up, give it a `__del__` and the cleanup happens automatically. Reach for
`defer` and `with` when the cleanup is a property of one particular piece of code.

## Check your understanding

Add an early return to a copy of a cleanup example. Predict the order in which cleanup runs
and verify it with printed messages.

## Summary

* `defer(call)` runs a call when the function exits, last-registered first, with arguments evaluated at the
  `defer`; it runs on every exit, including `return` and `try_()`.
* `defer` cannot be used in a loop, and a borrowed variable it uses must live until the end of the
  function.
* `with Resource() as r:` runs `r.__exit__()` at the end of the block; the block may not `return`, `break`
  or `continue`.
* A panic or `exit` ends the process without running deferred calls.
