# Functions

A function gives a name to a piece of work you want to call again. Read the signature as a
promise from the function to its caller. It names the values you can hand in and, when there
is a return type, the kind of value you get back.

Functions are the main way to organise a Seto program. You have already used one, `print`, and you have
seen the `def` keyword that defines new ones. This page covers everything about functions that does not
involve ownership of strings and lists (that is the subject of [chapter 3](ch03-00-ownership.md)):
parameters, return values, default and keyword arguments, recursion, nested functions and global variables.

## Defining and calling a function

A function starts with `def`, a name, a parenthesised list of parameters and a colon. The indented lines
that follow are its body:

```seto
def square(n: i64) -> i64:
    return n * n

print(square(7))
print(square(12) + 1)
```

Output:

```text
49
145
```

Three things are worth noticing:

* **Every parameter has a type.** Seto checks each call against these types at compile time, so there is no
  way to pass a string where a number is expected. Leaving the type out is an error: `parameter 'n' needs a
  type, e.g. n: int`.
* **The return type follows `->`.** `square` promises to hand back an `i64`, and the compiler checks
  every `return` against that promise.
* **A call is an expression.** `square(12) + 1` calls the function and then adds one to its result.

A function may be defined before or after the code that calls it, and functions may call each other freely,
including in a circle. The compiler reads the whole file first:

```seto
def is_even(n: i64) -> bool:
    if n == 0:
        return True
    return is_odd(n - 1)

def is_odd(n: i64) -> bool:
    if n == 0:
        return False
    return is_even(n - 1)

print(is_even(10))
print(is_odd(7))
print(is_even(7))
```

Output:

```text
true
true
false
```

## Return values

### Functions that return nothing

A function with no `->` returns no value. It is called for what it does, not for what it gives back:

```seto
def banner(title: str):
    print("== " + title + " ==")

banner("report")
banner("summary")
```

Output:

```text
== report ==
== summary ==
```

You can still leave such a function early with a bare `return`:

```seto
def report(count: i64):
    if count == 0:
        print("nothing to report")
        return
    print("reporting " + str(count) + " items")

report(0)
report(3)
```

Output:

```text
nothing to report
reporting 3 items
```

### Returning early

`return` ends the function immediately, wherever it appears. A common style is to deal with special cases
first and finish with the general case:

```seto
def describe(n: i64) -> str:
    if n < 0:
        return "negative"
    elif n == 0:
        return "zero"
    return "positive"

print(describe(-5))
print(describe(0))
print(describe(41))
```

Output:

```text
negative
zero
positive
```

### Every path must return

When a function promises a value, every way of leaving it must provide one. The compiler follows all the
branches, and if one of them can fall off the end it refuses to continue:

```text
def sign(x: i64) -> i64:
    if x > 0:
        return 1
    if x < 0:
        return -1
```

The compiler stops with:

```text
example.seto: error: line 1: function 'sign' may end without returning a value
     1 | def sign(x: i64) -> i64:
       | ^^^^^^^^^^^^^^^^^^^^^^^^
```

The fix is to cover the remaining case, here `x == 0`, with a final `return 0`.

The same check applies to the type of the value. Returning a number from a function declared to return a
string is rejected at the `return`:

```text
def label(x: i64) -> str:
    return x
```

The compiler stops with:

```text
example.seto: error: line 2: function returns str, found i64
     2 |     return x
       |     ^^^^^^^^
```

### Several results at once

A function that has to give back more than one value returns a tuple, and the caller unpacks it into
separate names. Tuples are the subject of [their own page](ch02-09-tuples.md); here is the idea in brief:

```seto
def divmod_of(a: i64, b: i64) -> tuple[i64, i64]:
    return a // b, a % b

q, r = divmod_of(17, 5)
print(q)
print(r)
```

Output:

```text
3
2
```

## Parameters

### Arguments are copied

Numbers and booleans are *copied* into the parameter. The function works on its own copy, so changing the
parameter has no effect on the caller's variable:

```seto
def bump(n: i64):
    n += 1
    print("inside: " + str(n))

v = 5
bump(v)
print("outside: " + str(v))
```

Output:

```text
inside: 6
outside: 5
```

If you do want a function to change the caller's number, say so in the parameter's type with `mut[i64]`.
That is a *borrow*, and it is explained in [References and Borrowing](ch03-01-references-and-borrowing.md).

### Checking the call

The compiler checks every call: the number of arguments, and the type of each one. Each mistake has a
message that names the function and the problem:

```text
def add(a: i64, b: i64) -> i64:
    return a + b

print(add(1))
```

The compiler stops with:

```text
example.seto: error: line 4: add() is missing the argument 'b'
     4 | print(add(1))
       | ^^^^^^^^^^^^^
```

```text
def add(a: i64, b: i64) -> i64:
    return a + b

print(add(1, 2, 3))
```

The compiler stops with:

```text
example.seto: error: line 4: add takes 2 argument(s), got 3
     4 | print(add(1, 2, 3))
       | ^^^^^^^^^^^^^^^^^^^
```

```text
def add(a: i64, b: i64) -> i64:
    return a + b

print(add(1, "2"))
```

The compiler stops with:

```text
example.seto: error: line 4: add expects i64, got str
     4 | print(add(1, "2"))
       | ^^^^^^^^^^^^^^^^^^
```

## Default arguments

A parameter can have a default value, written after an `=`. A caller may leave that argument out and get the
default:

```seto
def power(base: i64, exponent: i64 = 2) -> i64:
    result = 1
    for i in range(exponent):
        result *= base
    return result

print(power(5))
print(power(2, 10))
```

Output:

```text
25
1024
```

The default is evaluated by the compiler, so it has to be a constant: a number, a string, a list of
constants, an enum variant. A variable is not allowed:

```text
x = 5

def f(a: i64 = x):
    pass
```

The compiler stops with:

```text
example.seto: error: line 3: the default of 'a' must be a constant
     3 | def f(a: i64 = x):
       | ^^^^^^^^^^^^^^^^^^
```

Parameters with defaults must come last. Once a parameter has a default, every parameter after it needs one
too, otherwise it would be unclear which argument a short call is leaving out:

```text
def f(a: i64 = 1, b: i64):
    pass
```

The compiler stops with:

```text
example.seto: error: line 1: parameter 'b' without a default follows one with a default
     1 | def f(a: i64 = 1, b: i64):
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^
```

## Keyword arguments

Any argument can be passed by name instead of by position. Keyword arguments make calls read like
sentences, and they let you skip over defaults you do not want to change:

```seto
def box(width: i64, height: i64 = 1, depth: i64 = 1) -> i64:
    return width * height * depth

print(box(2))
print(box(2, 3))
print(box(2, depth=5))
print(box(depth=2, width=4, height=3))
```

Output:

```text
2
6
10
24
```

The rules are simple. Positional arguments come first, in order. Keyword arguments follow and may appear in
any order. Naming a parameter that does not exist, or placing a positional argument after a keyword argument,
is a compile error:

```text
def greet(name: str, punctuation: str = "!") -> str:
    return name + punctuation

print(greet("Ada", nope="x"))
```

The compiler stops with:

```text
example.seto: error: line 4: greet() has no parameter named 'nope'
     4 | print(greet("Ada", nope="x"))
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

```text
def greet(name: str, punctuation: str = "!") -> str:
    return name + punctuation

print(greet(punctuation="?", "Ada"))
```

The compiler stops with:

```text
example.seto: error: line 4: in a call to greet(), a positional argument follows a keyword argument
     4 | print(greet(punctuation="?", "Ada"))
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

Keyword arguments work everywhere a call does: for ordinary functions, for methods and for constructors
(see [Classes](ch04-00-classes.md)).

## Recursion

A function can call itself. Each call gets its own copy of the parameters and local variables, so the calls
do not interfere with each other:

```seto
def factorial(n: i64) -> i64:
    if n <= 1:
        return 1
    return n * factorial(n - 1)

def fib(n: i64) -> i64:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print(factorial(10))
for i in range(10):
    print(f"fib({i}) = {fib(i)}")
```

Output:

```text
3628800
fib(0) = 0
fib(1) = 1
fib(2) = 1
fib(3) = 2
fib(4) = 3
fib(5) = 5
fib(6) = 8
fib(7) = 13
fib(8) = 21
fib(9) = 34
```

Every recursive function needs a *base case* that returns without recursing; `factorial` stops at 1 and
`fib` below 2. A function that never reaches its base case keeps using stack space until the program is
stopped by the operating system, so check your base case first when a recursive program crashes.

Because arithmetic is checked, overflow also stops a runaway computation early. `factorial(20)` is the
largest factorial that fits in an `i64`; asking for `factorial(21)` stops the program with an error instead
of printing a wrong answer (`--release` wraps instead, see [Build Options](ch10-07-build-options.md)):

```text
def factorial(n: i64) -> i64:
    if n <= 1:
        return 1
    return n * factorial(n - 1)

print(factorial(20))
print(factorial(21))
```

Running it prints:

```text
2432902008176640000
seto: integer overflow
[exit status 1]
```

## Functions inside functions

A `def` may appear inside another function. The inner function exists only while the outer one runs, and it
is useful for a small helper that nobody else needs:

```seto
def hypotenuse_squared(a: i64, b: i64) -> i64:
    def square(x: i64) -> i64:
        return x * x
    return square(a) + square(b)

print(hypotenuse_squared(3, 4))
```

Output:

```text
25
```

An inner function can also use the variables of the function around it. That makes it a *closure*, which is
covered in [Closures and Functions as Values](ch02-08-closures.md).

## Global variables

A variable assigned at the top level of the file is a *global*. Functions can read globals freely:

```seto
rate = 3
names = "ab"

def with_rate(n: i64) -> i64:
    return n * rate

print(with_rate(10))
```

Output:

```text
30
```

To *change* a global from inside a function, declare it with `global`. Without the declaration, an
assignment creates a new local variable that merely has the same name, and the global is untouched:

```seto
total = 0

def add_to_total(n: i64):
    global total
    total += n

def shadow() -> i64:
    total = 100
    return total

for i in range(5):
    add_to_total(i)
print(total)
print(shadow())
print(total)
```

Output:

```text
10
100
10
```

`shadow` returns its own local `total`, so the global stays at 10. Globals are convenient for small
programs, but prefer parameters and return values when a program grows: a function that only uses its
arguments is easier to understand and to test.

## Check your understanding

Call a function once with its default argument and once with that argument supplied by name.
Trace how each call binds the parameters before it reaches the body.

## Summary

* `def name(parameter: type, ...) -> type:` defines a function. Every parameter needs a type, and the return
  type follows `->`; leave it out for a function that returns nothing.
* The compiler checks the number and types of arguments, and that every path of a value-returning function
  returns.
* Default values must be constants and must come last. Arguments can be passed by keyword.
* Numbers and booleans are copied into parameters; use `mut[...]` to let a function change the caller's value.
* Functions may be defined in any order, call themselves and each other, and be nested.
* Assigning to a global from a function needs a `global` declaration.
