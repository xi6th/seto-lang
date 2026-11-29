# Closures and Functions as Values

Think of a helper that adds an adjustment chosen earlier. Returning a closure lets you hand
that helper to another part of the program with the adjustment attached. Two closures made by
the same function can remember different adjustments.

So far a function has been something you define and call. In Seto a function is also a *value*: you can give
it a name, store it in a list, pass it to another function and return it from one. Functions that take or
return other functions are called *higher-order*, and they make it possible to separate *what* is done to each
item from *how* the items are visited.

This page covers function values, the `Callable` type that describes them, `lambda` expressions for writing
small functions inline, and *closures*: functions that remember variables from the place where they were
created.

## Functions are values

Writing the name of a function without parentheses gives you the function itself, not a call to it. You can
store it in a variable and call it through that variable:

```seto
def double(x: i64) -> i64:
    return x * 2

f = double
print(f(21))

g: Callable[[i64], i64] = double
print(g(4))
```

Output:

```text
42
8
```

### The Callable type

The type of a function value is `Callable[[parameter types], return type]`. `double` above takes one `i64`
and returns an `i64`, so its type is `Callable[[i64], i64]`. A function with two parameters has two entries in
the list, `Callable[[i64, str], bool]`, and one with no parameters has an empty list, `Callable[[], i64]`.

A function that returns nothing is written with `None` as its result: `Callable[[], None]`.

```seto
def hello():
    print("hello")

def run(action: Callable[[], None]):
    action()

run(hello)
run(hello)
```

Output:

```text
hello
hello
```

### Passing a function to a function

The parameter of type `Callable[[i64], i64]` accepts any function with that shape. The function that receives
it does not know or care which one it gets:

```seto
def twice(f: Callable[[i64], i64], x: i64) -> i64:
    return f(f(x))

def double(x: i64) -> i64:
    return x * 2

def decrement(x: i64) -> i64:
    return x - 1

print(twice(double, 5))
print(twice(decrement, 5))
```

Output:

```text
20
3
```

The compiler checks the shape. Passing a function with the wrong parameters or result is an ordinary type error,
reported at the call.

### Keeping functions in a list

Function values can be collected like any other value, which is handy for tables of operations:

```seto
def double(x: i64) -> i64:
    return x * 2

def inc(x: i64) -> i64:
    return x + 1

steps: list[Callable[[i64], i64]] = [double, inc, double]

value = 5
for step in steps:
    value = step(value)
print(value)
```

Output:

```text
22
```

## Lambda expressions

Defining a whole function with `def` just to pass it once is heavy. A `lambda` is a function written as an
expression: the word `lambda`, the parameter names, a colon and the result:

```seto
def apply(f: Callable[[i64], i64], x: i64) -> i64:
    return f(x)

print(apply(lambda x: x * x, 7))
print(apply(lambda x: x + 100, 7))
```

Output:

```text
49
107
```

A lambda has no type annotations of its own. Its parameter and result types come from the place it is used:
here `apply` expects a `Callable[[i64], i64]`, so `x` is an `i64`. When there is nothing to take the types
from, the compiler asks you to supply them, and shows how:

```text
f = lambda x: x + 1
```

The compiler stops with:

```text
example.seto: error: line 1: cannot tell the types of this lambda; use it where a Callable is expected, or declare it: f: Callable[[i64], i64] = lambda x: x + 1
     1 | f = lambda x: x + 1
       | ^^^^^^^^^^^^^^^^^^^
```

Declaring the variable gives the lambda the context it needs:

```seto
f: Callable[[i64], i64] = lambda x: x + 1
print(f(1))
print(f(2))
```

Output:

```text
2
3
```

A lambda body is a single expression. For anything longer, use a nested `def`.

## Closures

A function defined inside another function (or a lambda) may use the variables of the function that created
it. When it does, the variables it uses become part of the function value, and the value is called a
*closure*. The classic example is a function that makes functions:

```seto
def make_adder(n: i64) -> Callable[[i64], i64]:
    return lambda x: x + n

add5 = make_adder(5)
add100 = make_adder(100)
print(add5(1))
print(add100(1))
print(add5(10))
```

Output:

```text
6
101
15
```

`make_adder` has already returned by the time `add5` is called, and yet `add5` still knows that `n` was 5.
The value 5 was stored inside the closure when it was created. Each call to `make_adder` produces a closure with
its own `n`, which is why `add5` and `add100` behave differently.

### What a closure captures

A closure takes what it uses *at the moment it is created*. For numbers and booleans that means a copy of the
value at that moment. Changing the original variable afterwards does not affect the closure:

```seto
def demo() -> i64:
    n = 5
    get: Callable[[], i64] = lambda: n * 2
    n = 100
    return get()

print(demo())
```

Output:

```text
10
```

The closure saw `n` as 5, so the answer is 10, not 200. The same is true of a nested `def`:

```seto
def demo() -> i64:
    n = 5
    def get() -> i64:
        return n
    n = 100
    return get()

print(demo())
```

Output:

```text
5
```

Closures that capture *heap values* (strings, lists, class instances) work differently, because a heap value has
exactly one owner. Capturing one *moves* it into the closure, and the original name can no longer be used:

```seto
def make_greeter(name: str) -> Callable[[], str]:
    return lambda: "hello, " + name

greet = make_greeter("ada")
print(greet())
print(greet())
```

Output:

```text
hello, ada
hello, ada
```

Here `name` moved into the closure, which keeps it alive for as long as the closure exists, and frees it when the
closure itself is dropped. The closure can be called any number of times, because calling it only reads
`name`.

Trying to use a variable after a closure has taken it is the usual use-after-move error:

```text
def f() -> i64:
    data = ["a"]
    g: Callable[[], i64] = lambda: len(data)
    return len(data) + g()

print(f())
```

The compiler stops with:

```text
example.seto: error: line 4: use of moved value 'data' (moved at line 3)
     4 |     return len(data) + g()
       |     ^^^^^^^^^^^^^^^^^^^^^^
```

If you need the original as well as the closure, give the closure a copy: `data.clone()`. Ownership and moves
are explained in [chapter 3](ch03-00-ownership.md).

A closure also cannot capture something that is only *borrowed*, such as a `ref[...]` parameter, because the
closure could outlive the borrow. Capture a clone, or pass the data to the closure as an argument:

```text
def f(xs: ref[list[i64]]) -> Callable[[], i64]:
    return lambda: len(xs)

print(f([1])())
```

The compiler stops with:

```text
example.seto: error: line 2: cannot capture 'xs': it is only borrowed here (a closure owns what it captures). Capture a .clone() of it, or write the lambda directly as the argument of a function that takes a ref[Callable[...]]
     2 |     return lambda: len(xs)
       |     ^^^^^^^^^^^^^^^^^^^^^^
```

### Closures that change their own state

A closure may assign to a variable it captured, if it first declares that with `nonlocal`. The closure then
changes *its own copy*, and the change lasts between calls. This makes a counter:

```seto
def make_counter() -> Callable[[], i64]:
    count = 0
    def next() -> i64:
        nonlocal count
        count += 1
        return count
    return next

a = make_counter()
b = make_counter()
print(a())
print(a())
print(a())
print(b())
```

Output:

```text
1
2
3
1
```

Every closure returned by `make_counter` carries a private `count`, so `a` and `b` count independently. Assigning
to a captured name without `nonlocal` is rejected, because it would otherwise be unclear whether you meant a
new local variable or the captured one:

```text
def make() -> Callable[[], i64]:
    n = 0
    def inc() -> i64:
        n += 1
        return n
    return inc

print(make()())
```

The compiler stops with:

```text
example.seto: error: line 4: unknown variable 'n' (to assign a variable of the enclosing function, declare `nonlocal n` first)
     4 |         n += 1
       |         ^^^^^^
```

`nonlocal` is only meant for a nested function. Using it anywhere else is an error.

Captured lists can be changed in the same way. This closure remembers every number it has seen:

```seto
def collector() -> Callable[[i64], i64]:
    seen: list[i64] = []
    def add(x: i64) -> i64:
        nonlocal seen
        seen.append(x)
        return len(seen)
    return add

record = collector()
print(record(7))
print(record(8))
print(record(9))
```

Output:

```text
1
2
3
```

## Composing functions

Closures make it easy to build new functions out of old ones. `compose` returns a function that applies `f` and
then `g`. Both functions are moved into the closure, which owns them from then on:

```seto
def compose(f: Callable[[i64], i64], g: Callable[[i64], i64]) -> Callable[[i64], i64]:
    return lambda x: g(f(x))

def double(x: i64) -> i64:
    return x * 2

inc_then_double = compose(lambda x: x + 1, double)
print(inc_then_double(5))
print(inc_then_double(0))
```

Output:

```text
12
2
```

## Borrowing a function parameter

A parameter of type `Callable[...]` takes the function *by value*: the callee owns it. Often the callee only
needs to call it, and the caller would like to keep using whatever the lambda mentions. Declaring the parameter
`ref[Callable[...]]` means "I only look at it". A lambda passed straight to such a parameter then *borrows*
what it uses, instead of taking it:

```seto
def count_matching(xs: ref[list[i64]], test: ref[Callable[[i64], bool]]) -> i64:
    total = 0
    for x in xs:
        if test(x):
            total += 1
    return total

numbers = [1, 5, 8, 12, 3]
limit = 4
print(count_matching(numbers, lambda x: x > limit))
print(count_matching(numbers, lambda x: x % 2 == 0))
print(numbers)
```

Output:

```text
3
2
[1, 5, 8, 12, 3]
```

The lambdas mention `limit` and nothing that gets consumed, and `numbers` is still ours after the calls.

The same borrowing rule is what lets a lambda use a list the caller still needs:

```seto
def keep(xs: ref[list[i64]], test: ref[Callable[[i64], bool]]) -> list[i64]:
    out: list[i64] = []
    for x in xs:
        if test(x):
            out.append(x)
    return out

allowed = [2, 4, 9]
numbers = [1, 2, 3, 4, 5, 6]
print(keep(numbers, lambda x: x in allowed))
print(allowed)
```

Output:

```text
[2, 4]
[2, 4, 9]
```

## Generic helpers: map and filter

The earlier pages made higher-order functions for `i64`. With generics (see
[Generic Functions and Classes](ch06-01-generic-functions-and-classes.md)) one definition serves every type,
and the compiler works out the result type from the lambda:

```seto
def map_list[T, U](xs: ref[list[T]], f: ref[Callable[[T], U]]) -> list[U]:
    out: list[U] = []
    for x in xs:
        out.append(f(x.clone()))
    return out

def filter_list[T](xs: ref[list[T]], keep: ref[Callable[[T], bool]]) -> list[T]:
    out: list[T] = []
    for x in xs:
        if keep(x.clone()):
            out.append(x.clone())
    return out

nums = [1, 2, 3, 4, 5, 6]
words = ["a", "bb", "ccc"]
print(map_list(nums, lambda x: x * x))
print(filter_list(nums, lambda x: x % 2 == 0))
print(map_list(words, lambda w: len(w)))
print(map_list(words, lambda w: w + "!"))
```

Output:

```text
[1, 4, 9, 16, 25, 36]
[2, 4, 6]
[1, 2, 3]
['a!', 'bb!', 'ccc!']
```

`Option` and `Result` also come with function-taking helpers such as `map`, `and_then`, `unwrap_or_else`,
`map_err` and `or_else`; they are covered in [Option](ch06-02-option.md) and
[Result and the try_ Method](ch06-03-result-and-try.md):

```seto
print(Some(4).map(lambda x: x * 10))
print(Some(4).map(lambda x: x * 10).unwrap_or(0))
```

Output:

```text
Option[i64].Some(40)
40
```

## Functions stored in objects

Function values can be fields of a class, which is how callbacks are often written:

```seto
class Button:
    def __init__(self, label: str, on_click: Callable[[str], i64]):
        self.label = label
        self.on_click = on_click

    def click(self) -> i64:
        return self.on_click(self.label.clone())

b = Button("ok", lambda s: len(s) * 10)
print(b.click())
print(b.on_click("xyz"))
```

Output:

```text
20
30
```

## A limitation: functions with borrowed parameters

A function whose parameters are `ref[...]` or `mut[...]` borrows its arguments. A borrow cannot be stored in a
`Callable`, which does not know how long the borrow lasts, so such a function cannot be turned into a function
value:

```text
def peek(s: ref[str]) -> i64:
    return len(s)

f: Callable[[str], i64] = peek
```

The compiler stops with:

```text
example.seto: error: line 4: 'peek' takes a ref[...] or mut[...] parameter, so it cannot be used as a function value
     4 | f: Callable[[str], i64] = peek
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

Take the argument by value instead (`s: str`), or wrap the call in a lambda that does the borrowing itself.

## Check your understanding

Build two closures with different captured values and call them with the same argument.
Predict their results from the values in their separate environments.

## Summary

* A function is a value of type `Callable[[parameter types], result]`; a function with no result has `None`
  there. Names without parentheses are values, and values are called with `f(args)`.
* A `lambda` is a function written as an expression. It needs a context that fixes its types.
* A closure captures what it uses when it is created: numbers by copy, heap values by move. Use `.clone()` if
  you still need the original.
* `nonlocal` lets a closure change its own copy of a captured variable, so closures can keep state between
  calls.
* A `ref[Callable[...]]` parameter lets a lambda borrow instead of capture. Functions with `ref` or `mut`
  parameters cannot be used as function values.
