# Option

An `Option` makes the missing case visible at the call site. If a lookup returns `None`,
decide what would help the person using the program, such as skipping an optional field or
explaining which key was missing.

Many operations may have no answer. The first element of an empty list, the position of a name that is not
in the list, the value of a setting that was never set: in each case "no value" is a perfectly normal
outcome and not an error. `Option[T]` is the type for it.

An `Option[T]` is exactly one of two things:

* `Some(value)`, which holds a value of type `T`, or
* `None`, which holds nothing.

Because the possibility of "nothing" is part of the *type*, the compiler makes you handle it. There is no
way to use the value of an `Option[i64]` as if it were an `i64` by accident.

## Producing an Option

A function that may find nothing returns an `Option`:

```seto
def find(xs: ref[list[i64]], target: i64) -> Option[i64]:
    for i in range(len(xs)):
        if xs[i] == target:
            return Some(i)
    return None

nums = [10, 20, 30]
print(find(nums, 20))
print(find(nums, 99))
```

Output:

```text
Option[i64].Some(1)
Option[i64].Nothing
```

`Some(i)` wraps the index and `None` is the empty case. The printed form shows the full type,
`Option[i64].Some(1)` and `Option[i64].Nothing`: the variants of `Option` are really called `Some` and
`Nothing`, and `None` is the short way to write `Nothing` when the type is known from the context (here, the
function's return type).

### None needs a type

`None` by itself does not say what the option would have held, so it needs a place where the type is
known: a return type, a parameter, or an annotation on the variable.

```text
x = None
```

The compiler says:

```text
main.seto: error: line 1: cannot infer the type parameter T of Option; write Option[...] or give the value a type
     1 | x = None
       | ^^^^^^^^
```

Say what the option holds and the error goes away:

```seto
x: Option[str] = None
y: Option[f64] = None
z = Some(3)
print(x)
print(y)
print(z)
```

Output:

```text
Option[str].Nothing
Option[f64].Nothing
Option[i64].Some(3)
```

`Some(3)` needs no annotation because the argument gives the type.

## Taking an Option apart with match

The basic way to look inside an option is `match`, with one case for each possibility:

```seto
def describe(o: Option[str]) -> str:
    match o:
        case Some(s):
            return "got " + s
        case None:
            return "nothing"

print(describe(Some("a" + "b")))
print(describe(None))
```

Output:

```text
got ab
nothing
```

In the `Some(s)` case, `s` is a new variable holding the wrapped value. The compiler checks that the
cases are exhaustive. Leave one out and the program does not compile:

```text
x: Option[i64] = Some(1)
match x:
    case Some(v):
        print(v)
```

The compiler says:

```text
main.seto: error: line 2: non-exhaustive match: not covered: Option[i64].Nothing (add the missing cases or `case _:`)
     2 | match x:
       | ^^^^^^^^
```

That is the point of the type: forgetting the empty case is a compile-time error, not a surprise at run
time. More about `match` is in [Enums and match](ch05-00-enums-and-match.md).

## The methods of Option

For the common patterns there are methods, so you do not have to write a `match` every time.

| Method | Returns | What it does |
|---|---|---|
| `is_some()` | `bool` | `True` for `Some` |
| `is_none()` | `bool` | `True` for `None` |
| `unwrap()` | `T` | the value; **stops the program** if there is none |
| `expect(msg)` | `T` | the value; stops the program with `msg` if there is none |
| `unwrap_or(default)` | `T` | the value, or `default` if there is none |
| `unwrap_or_else(f)` | `T` | the value, or the result of calling `f()` |
| `map(f)` | `Option[U]` | applies `f` to the value inside a `Some`; `None` stays `None` |
| `and_then(f)` | `Option[U]` | like `map`, but `f` itself returns an `Option` |

Here they are at work:

```seto
def find(xs: ref[list[i64]], target: i64) -> Option[i64]:
    for i in range(len(xs)):
        if xs[i] == target:
            return Some(i)
    return None

nums = [10, 20, 30]

r = find(nums, 30)
print(r.is_some())
print(r.is_none())

print(find(nums, 10).unwrap())
print(find(nums, 5).unwrap_or(-1))
print(find(nums, 7).unwrap_or_else(lambda: 0 - 1))

print(find(nums, 20).map(lambda i: i * 100))
print(find(nums, 7).map(lambda i: i * 100))

print(find(nums, 20).and_then(lambda i: find(nums, i + 10)))
print(find(nums, 10).and_then(lambda i: find(nums, i + 20)))
```

Output:

```text
true
false
0
-1
-1
Option[i64].Some(100)
Option[i64].Nothing
Option[i64].Nothing
Option[i64].Some(1)
```

Reading the last two lines: `find(nums, 20)` is `Some(1)`. `and_then` calls the lambda with `1`, which looks
for `11` and finds nothing. `find(nums, 10)` is `Some(0)`, the lambda looks for `20` and finds it at index
1. When the first step already gave `None`, the lambda is never called.

`map` and `and_then` differ only in what the function returns: `map` takes a function from a plain value to
a plain value and wraps the result in `Some` again; `and_then` takes a function that already returns an
`Option`, so it does not add a second layer.

### unwrap and expect

`unwrap` is for the situation where `None` would mean the program has a bug. If the option is empty, the
program stops with a message:

```text
x: Option[i64] = None
print(x.unwrap())
```

Running it prints this and exits with status 1:

```text
seto: panic: called unwrap() on a Nothing value
```

`expect` does the same with your own message, which is more useful when there are several `unwrap`s:

```text
x: Option[i64] = None
print(x.expect("the value was required"))
```

Running it prints this and exits with status 1:

```text
seto: panic: the value was required
```

Use `unwrap_or` or `match` when `None` is a normal case; reserve `unwrap` and `expect` for "this cannot
happen".

## Options own their contents

The methods that take the value out, `unwrap`, `expect`, `unwrap_or`, `map` and the others, *consume* the
option: the value moves out of it, and the option is gone. This follows the ownership rules of
[chapter 3](ch03-00-ownership.md). Using the option again is an error, even when it holds only an integer:

```text
x: Option[i64] = Some(5)
print(x.unwrap())
print(x.unwrap())
```

The compiler says:

```text
main.seto: error: line 3: use of moved value 'x' (moved at line 2)
     3 | print(x.unwrap())
       | ^^^^^^^^^^^^^^^^^
```

`is_some` and `is_none` only look, so they leave the option in place. Looking first and unwrapping once is
fine:

```seto
x: Option[str] = Some("hello")
if x.is_some():
    print("has a value")
print(x.unwrap())
```

Output:

```text
has a value
hello
```

### Matching without consuming

`match` on a variable only borrows it, so the option is still there afterwards, and a function that takes
`ref[Option[T]]` can look inside an option that the caller keeps:

```seto
def describe(o: ref[Option[i64]]) -> str:
    match o:
        case Some(v):
            return "some " + str(v)
        case None:
            return "none"

a: Option[i64] = Some(4)
print(describe(a))
print(describe(a))
print(describe(None))
```

Output:

```text
some 4
some 4
none
```

By contrast, a parameter of type `Option[str]` (not `ref`) *takes* the option:

```text
def show(o: Option[str]) -> str:
    match o:
        case Some(s):
            return "got " + s
        case None:
            return "none"

a: Option[str] = Some("hi")
print(show(a))
print(show(a))
```

The compiler says:

```text
main.seto: error: line 10: use of moved value 'a' (moved at line 9)
    10 | print(show(a))
       | ^^^^^^^^^^^^^^
```

Choose `ref[Option[T]]` when the function only needs to look.

## Options of anything

`Option[T]` works for any `T`, including strings, lists and your own classes, and it can be stored in
lists and fields like any other value:

```seto
names: list[Option[str]] = [Some("ada"), None, Some("grace")]
for n in names:
    match n:
        case Some(s):
            print(s)
        case None:
            print("-")

print(Some(1) == Some(1))
print(Some(1) == Some(2))
print(Some(1) == None)
```

Output:

```text
ada
-
grace
true
false
false
```

Options compare with `==`: two options are equal when both are empty or both hold equal values.

## Passing None up: try_

A function that returns an `Option` often calls another function that returns one, and wants to give up as
soon as any step finds nothing. The method `try_()` does exactly this: if the option holds a value, `try_()`
is that value; if it is `None`, the **enclosing function returns `None` immediately**.

```seto
def half(n: i64) -> Option[i64]:
    if n % 2 == 0:
        return Some(n // 2)
    return None

def quarter(n: i64) -> Option[i64]:
    h = half(n).try_()
    return half(h)

print(quarter(8))
print(quarter(6))
print(quarter(7))
```

Output:

```text
Option[i64].Some(2)
Option[i64].Nothing
Option[i64].Nothing
```

`quarter(8)`: `half(8)` is `Some(4)`, so `h` is `4`, and `half(4)` is `Some(2)`. `quarter(6)`: `half(6)` is
`Some(3)`, but `half(3)` is `None`. `quarter(7)`: the first `half` already gives `None`, so `try_()` returns
`None` from `quarter` at once and the second line never runs.

`try_()` needs the enclosing function to return an `Option`, because that is what it returns on failure.
It works the same way for `Result`, where it is explained properly in
[Result and the try_ Method](ch06-03-result-and-try.md).

## Check your understanding

Write down which inputs to a lookup produce `Some` and which produce `None`. Run one of each
and check that both arms lead to a useful outcome.

## Summary

* `Option[T]` is `Some(value)` or `None`; a function that may have no answer returns one.
* `None` needs a known type: a return type, a parameter or an annotation.
* `match` takes an option apart, and the compiler insists on both cases.
* `unwrap_or`, `map`, `and_then`, `is_some` and friends cover the common patterns; `unwrap` and `expect`
  stop the program on `None` and belong to "cannot happen" situations.
* Methods that take the value out consume the option; `match` and `ref[Option[T]]` borrow it.
* `try_()` passes a `None` up to the caller in one word.
