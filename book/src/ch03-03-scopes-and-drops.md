# Scopes, Drops and Destructors

Watch the closing edge of a block as carefully as the lines inside it. A local owner can go
out of scope there even while the rest of the function keeps running. A destructor that prints
a message gives you a way to see that moment.

The ownership rules say that a value is dropped when its owner goes out of scope. This page makes that
precise: exactly *when* each kind of value is dropped, in *what order*, what dropping does, and how to run
your own code at that moment with a destructor. It ends with the tool Seto gives you to check that no
memory was forgotten.

To watch drops happen, the examples use a small class whose `__del__` method prints a message. `__del__` is
the *destructor*: the runtime calls it just before it frees the object.

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

n = Noisy("example")
print("created " + n.name)
```

Output:

```text
created example
drop example
```

The destructor ran at the very end of the program, when `n`, a top-level variable, went out of scope.

## What a scope is

A **scope** is a stretch of the program in which a variable exists. In Seto there are four kinds:

* the *body of a function*: its parameters and local variables live until the function returns;
* the *body of a block*, which is the indented part under an `if`, `elif`, `else`, `while` or `for`;
* the *body of a loop*, once per pass: a variable created inside a loop is new each time round;
* the *whole program*, for variables created at the top level of the file.

A variable's scope starts where it is first assigned and ends where its block ends. The variable cannot be seen
after that, which is also why the examples about `if` and `for` on the [control flow page](ch02-07-control-flow.md)
could not use a name created inside a block.

## Drops happen at the end of the scope

When a scope ends, every value its variables still own is dropped. Values are dropped in the *reverse* order of
their creation: the last variable created is the first one released.

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def scope():
    a = Noisy("a")
    b = Noisy("b")
    c = Noisy("c")
    print("end of scope")

scope()
```

Output:

```text
end of scope
drop c
drop b
drop a
```

Why reverse? A later variable may have been built from earlier ones, so it is safest to tear things down in the
opposite order to how they were built. If `c` needed `a` to exist, `a` is still there while `c` is released.

```text
   scope() starts          end of scope
   +------------+          drop c --> drop b --> drop a
   | a  b  c    |
   +------------+
```

A block ends its scope too, even in the middle of a function:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def demo():
    outer = Noisy("outer")
    if True:
        inner = Noisy("inner")
        print("in the block")
    print("after the block")

demo()
```

Output:

```text
in the block
drop inner
after the block
drop outer
```

`inner` is dropped when the `if` block ends, before `after the block` is printed, while `outer` lives until the
function returns.

## What dropping does

Dropping a value means: run its `__del__` method if it has one, then drop each of its fields, then free its memory.
The order for an object that owns other objects is *outside in*: the object's own destructor runs first, then
its fields are dropped in the order they were declared.

```seto
class Inner:
    def __del__(self):
        print("drop inner")

class Outer:
    def __init__(self):
        self.inner = Inner()

    def __del__(self):
        print("drop outer")

def demo():
    o = Outer()
    print("made")

demo()
```

Output:

```text
made
drop outer
drop inner
```

When there are several fields, they are dropped first to last:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

class Pair:
    def __init__(self, a: Noisy, b: Noisy):
        self.a = a
        self.b = b

    def __del__(self):
        print("drop pair")

def demo():
    p = Pair(Noisy("left"), Noisy("right"))
    print("made")

demo()
```

Output:

```text
made
drop pair
drop left
drop right
```

Lists and dictionaries drop their items. A list drops its items in order, from the first to the last:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def demo():
    xs = [Noisy("one"), Noisy("two")]
    ys = [Noisy("three")]
    print("built")

demo()
```

Output:

```text
built
drop three
drop one
drop two
```

The two lists are released in reverse order of their variables (`ys`, then `xs`), and each list releases its items
in order.

You never write the freeing part. A class needs a `__del__` only if it has something to *do* when it dies, such
as printing, recording a statistic, or releasing something that is not memory. Without one the fields are still
dropped and the memory is still freed.

## Temporaries

A value can need cleanup even when you never assign it a name. Look for the point where the
expression creates the value, then follow its result. If another owner takes it, that owner is
responsible for cleanup.

A value that is never stored in a variable is a *temporary*. It lives until the end of the statement that made it
and is then dropped:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def demo():
    Noisy("temp")
    print("after the statement")

demo()
```

Output:

```text
drop temp
after the statement
```

The same holds for the result of a call that you do not use: the returned value is dropped right away. It is also
the reason a temporary can be lent to a function for exactly the length of a call and no longer.

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

items = [Noisy("one"), Noisy("two"), Noisy("three")]
print("built")
items.pop()
print("popped")
```

Output:

```text
built
drop three
popped
drop one
drop two
```

`items.pop()` returns the last object, and since nothing receives it, it is dropped immediately. `one` and `two` live
on until the program ends.

## Assignment drops the old value

Assigning to a variable that currently owns something drops that value on the spot, before the new value is stored:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

x = Noisy("first")
print("made first")
x = Noisy("second")
print("made second")
```

Output:

```text
made first
drop first
made second
drop second
```

The same happens when a list item or a dictionary entry is overwritten:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

d: dict[str, Noisy] = {}
d["k"] = Noisy("v1")
d["k"] = Noisy("v2")
print("replaced")
```

Output:

```text
drop v1
replaced
drop v2
```

If the variable has been *moved from*, there is nothing to drop: the old owner is empty, and the value now lives
elsewhere.

## Moved values are dropped by their new owner

A value is dropped exactly once, by whoever owns it when *that* scope ends. Moving it into a function means the
function drops it:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def consume(n: Noisy):
    print("consuming " + n.name)

x = Noisy("x")
consume(x)
print("after consume")
```

Output:

```text
consuming x
drop x
after consume
```

Returning a value moves it out, so it is *not* dropped when the function ends:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def make() -> Noisy:
    n = Noisy("made")
    return n

def demo():
    print("before")
    m = make()
    print("after")

demo()
print("end")
```

Output:

```text
before
after
drop made
end
```

The object was created in `make`, survived it, and was dropped at the end of `demo`, where its new owner `m` lived.

A closure that captures an object owns it, and drops it when the closure itself is dropped.

## Early exits

A `return` leaves the function immediately, and every local that still owns a value is dropped on the way out, in the
usual reverse order. The value being returned is the exception, since it has moved out:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def f() -> i64:
    a = Noisy("a")
    b = Noisy("b")
    return 7

print(f())
```

Output:

```text
drop b
drop a
7
```

This is what makes a destructor a dependable cleanup tool. Whichever `return` a function takes, the locals are
released:

```seto
class Guard:
    def __init__(self, label: str):
        self.label = label
        print("enter " + self.label)

    def __del__(self):
        print("exit " + self.label)

def risky(n: i64):
    g = Guard("risky")
    if n > 2:
        print("too big")
        return
    print("ok")

risky(1)
risky(5)
```

Output:

```text
enter risky
ok
exit risky
enter risky
too big
exit risky
```

Both calls print `exit risky`, whether the function ran to its end or returned early.

## Drops inside loops

A variable created inside a loop body belongs to the body, so it is dropped at the end of each pass. `break` and
`continue` also end the body's scope, and drop what it owns immediately:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

for i in range(4):
    t = Noisy("t" + str(i))
    if i == 1:
        print("continue")
        continue
    if i == 2:
        print("break")
        break
    print("end of body " + str(i))
print("after loop")
```

Output:

```text
end of body 0
drop t0
continue
drop t1
break
drop t2
after loop
```

```text
   pass 0:  create t0 -- body -- drop t0
   pass 1:  create t1 -- continue -- drop t1
   pass 2:  create t2 -- break -- drop t2 -- leave the loop
```

Memory use therefore stays flat in a loop: one new value per pass, and one dropped per pass.

## Writing a destructor

A destructor is an ordinary method with a fixed shape: it takes only `self` and returns nothing. The compiler checks
both:

```text
class Resource:
    def __init__(self, name: str):
        self.name = name

    def __del__(self, force: i64):
        pass
```

The compiler stops with:

```text
example.seto: error: line 5: __del__ takes self and 0 more parameter(s)
     5 |     def __del__(self, force: i64):
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

```text
class Resource:
    def __init__(self, name: str):
        self.name = name

    def __del__(self) -> i64:
        return 1
```

The compiler stops with:

```text
example.seto: error: line 5: __del__ must return nothing
     5 |     def __del__(self) -> i64:
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^
```

You do not call `__del__` yourself. The runtime calls it exactly once, when the value's owner goes out of scope.
Inside it you can read the fields, print, and call other functions. Because the object is being destroyed, do not
try to keep it alive by storing it somewhere.

Destructors are for work that must happen when an object goes away: updating a counter, writing a closing message,
or releasing a resource other than memory, such as a file or a network connection. They run on every path out of a
scope, so you cannot forget them.

## Deep structures

A long chain of objects, each owning the next, is dropped without trouble. The runtime does not follow the chain
recursively, which would exhaust the call stack for a chain of a million nodes. It keeps a worklist of what
is left to drop, so a list a million objects deep is released without a crash. The `deep_drop` test in the Seto test
suite builds exactly such chains.

## What happens when a program stops early

Dropping runs when a scope *ends normally*. If the program is stopped from the middle, by `exit(...)` or by a
run-time error such as a list index out of range, nothing more runs: no destructors, no frees. The operating system
reclaims the memory as the process ends, so this is harmless in practice, but it explains what the leak checker
below reports.

```text
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

n = Noisy("n")
print("running")
exit(3)
```

Running it prints:

```text
running
[exit status 3]
```

`drop n` never appears: `exit` ended the program before the end of the scope that owns `n`.

## Checking for leaks: SETO_DEBUG_LEAKS

The compiler decides where every block is freed, so a correct program frees every block it allocates. Seto can
check this. Set the environment variable `SETO_DEBUG_LEAKS=1` when you run a program, and the allocator does two
extra things:

* it fills every freed block with a recognisable pattern, so a read through a stale handle returns obvious
  garbage instead of plausible data;
* it counts the heap objects that are still alive when the program ends, and reports them on standard error.

A program that releases everything prints nothing extra. Every example in this book was run this way. The case
that does report is a program stopped early while it still owns something, because the early stop skips the
drops:

```text
def work():
    xs = [1, 2, 3]
    print("working")
    exit(1)

work()
```

Running it with `SETO_DEBUG_LEAKS=1` prints:

```text
working
seto: leaked 1 object(s)
```

The line `leaked 1 object(s)` says that one block was still allocated at exit: the list `xs`. Here that is expected,
since `exit` skips the drop. If you see a leak report from a program that ends normally, it is a bug in the
compiler or the runtime and worth reporting.

The test suite of Seto itself runs every test program with leak checking on, and fails any program that leaks.

## Check your understanding

Trace the destructor example through a normal exit and an early return. Predict which owner
goes out of scope first, then use the printed messages to check the order.

## Summary

* A value is dropped when its owner's scope ends: at the end of a function, a block, a loop pass, or the program.
* Variables are dropped in reverse order of creation. An object's `__del__` runs first, then its fields are dropped
  in declaration order; a list drops its items first to last.
* Temporaries are dropped at the end of their statement, and assigning over a variable or an item drops its old value
  immediately.
* A moved value is dropped by its new owner; `return` moves a value out so that the function does not drop it.
* `return`, `break` and `continue` drop what the scope owns on the way out, so a `__del__` is a reliable cleanup
  hook. It takes only `self` and returns nothing.
* `exit()` and run-time errors skip destructors. `SETO_DEBUG_LEAKS=1` poisons freed memory and reports the objects
  still alive at exit.
