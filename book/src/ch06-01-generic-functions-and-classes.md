# Generic Functions and Classes

Read `T` as a place to put a concrete type. When a helper receives a list of integers, follow
that integer type through its parameters and result. The same reading works when you call the
helper with strings.

A **generic** definition has *type parameters*: placeholders for types that are filled in later, where the
definition is used. This page covers generic functions, generic classes, how the compiler turns them into
ordinary code, and the rules that follow from that.

## The problem generics solve

Suppose you need the largest element of a list of integers:

```seto
def largest_int(xs: ref[list[i64]]) -> i64:
    best = xs[0]
    for x in xs:
        if x > best:
            best = x
    return best

print(largest_int([3, 9, 4]))
```

Output:

```text
9
```

The same loop is just as correct for a list of `f64`. Without generics you would copy the function and
change the types, once for every type you need, and then keep all the copies in step forever. A generic
function is written once.

## Generic functions

Type parameters go in square brackets after the function name. Inside the function, the parameter can be
used wherever a type is expected:

```seto
def largest[T](xs: ref[list[T]]) -> T:
    best = xs[0].clone()
    for x in xs:
        if x > best:
            best = x.clone()
    return best

print(largest([3, 9, 4]))
print(largest([1.5, 0.5, 2.25]))
print(largest([200, 100]))
```

Output:

```text
9
2.25
200
```

`T` stands for "whatever type the list holds". Each call works out `T` for itself: the first call sees a
list of `i64` and uses `T = i64`, the second sees `f64`.

Two details in the body are worth a moment:

* `xs[0].clone()` and `x.clone()`. `xs` is a `ref[list[T]]`, a borrowed list, and a borrowed list cannot
  give its elements away: the list still owns them. For integers, which are copied freely, `.clone()` costs
  nothing; for a type such as `str` it makes a real copy. Because `T` could be any type, the generic
  version always asks for the copy.
* The comparison `x > best` is written once but has to make sense for every `T` the function is used with.
  What that means is explained under [Generics are checked where they are used](#generics-are-checked-where-they-are-used).

### Type inference and explicit type arguments

Normally you do not write `T` at the call: the compiler infers it from the arguments. You can also give the
type arguments yourself in square brackets, which is how you ask for a specific instantiation:

```seto
def identity[T](x: T) -> T:
    return x

print(identity(5))
print(identity("text"))
print(identity[f64](2.0))
print(identity[u8](200))
```

Output:

```text
5
text
2.0
200
```

`identity[u8](200)` matters: without the explicit argument the literal `200` would be an `i64`. With
`[u8]` it is a `u8`, so the call returns a `u8` and arithmetic on it follows the rules of `u8`.

Sometimes there is nothing to infer from. A function whose type parameter appears only in its result needs
the explicit form:

```text
def make[T]() -> list[T]:
    out: list[T] = []
    return out

x = make()
```

The compiler says:

```text
main.seto: error: line 5: cannot infer the type parameter T of make; write make[...](...)
     5 | x = make()
       | ^^^^^^^^^^
```

Write the type argument and the call is fine:

```seto
def make[T]() -> list[T]:
    out: list[T] = []
    return out

a = make[i64]()
b = make[str]()
print(len(a))
print(len(b))
```

Output:

```text
0
0
```

### Several type parameters

A function can have as many type parameters as it needs, separated by commas. They are independent: `A`
and `B` may be the same type or different types.

```seto
def swap[A, B](pair: tuple[A, B]) -> tuple[B, A]:
    a, b = pair
    return b, a

print(swap((1, "one")))
print(swap(("x", 2.5)))
```

Output:

```text
('one', 1)
(2.5, 'x')
```

Passing functions to generic functions works too. In the next example `T` is the element type of the input
list and `U` is whatever the function returns for one element. The compiler infers `U` from the body of the
lambda:

```seto
def map_list[T, U](xs: ref[list[T]], f: ref[Callable[[T], U]]) -> list[U]:
    out: list[U] = []
    for x in xs:
        out.append(f(x.clone()))
    return out

nums = [1, 2, 3]
print(map_list(nums, lambda n: n * 10))
print(map_list(nums, lambda n: "#" + str(n)))
```

Output:

```text
[10, 20, 30]
['#1', '#2', '#3']
```

### When two arguments disagree

If one type parameter appears in several places, all the places must agree:

```text
def pick[T](a: T, b: T) -> T:
    return a

x = pick(1, 2.5)
```

The compiler says:

```text
main.seto: error: line 4: conflicting types for T: i64 and f64
     4 | x = pick(1, 2.5)
       | ^^^^^^^^^^^^^^^^
```

There are no implicit conversions between number types in Seto, so `1` (an `i64`) and `2.5` (an `f64`)
cannot both be a `T`. Convert one of them, `pick(f64(1), 2.5)`, or ask for the type you want with
`pick[f64](1.0, 2.5)`.

## How generics work: one copy per type

The compiler does not keep a single generic version of `largest` around and pass type information at run
time. Instead, **each distinct use creates its own ordinary function**. When the program above calls
`largest` with a list of `i64` and with a list of `f64`, the compiler produces two functions, one written
with `i64` everywhere `T` appeared and one with `f64`, and compiles each as if you had written it by hand.

This has three consequences you can rely on:

* **No run-time cost.** A call to a generic function is an ordinary call to an ordinary function. Values are
  not boxed and nothing is looked up while the program runs.
* **Different sizes are fine.** A `Box[u8]` and a `Box[list[str]]` can have completely different layouts,
  because they are compiled separately.
* **Unused instantiations cost nothing.** Only the types that are really used are compiled.

### Generics are checked where they are used

Because the compiler works with the real types, the body of a generic function is checked when it is
instantiated with a concrete type, and an error in it is reported on the line inside the generic body. The
`largest` function above works for numbers because `>` works for numbers. Strings cannot be compared with
`>`, so instantiating `largest` with strings fails:

```text
def largest[T](xs: ref[list[T]]) -> T:
    best = xs[0].clone()
    for x in xs:
        if x > best:
            best = x.clone()
    return best

print(largest(["pear", "apple", "zebra"]))
```

The compiler says:

```text
main.seto: error: line 4: '>' does not work on str values
     4 |         if x > best:
       |         ^^^^^^^^^^^^
```

The message names the operation and the type. The generic function itself is not at fault; the `str`
instantiation is. A second example: the function below multiplies by an integer literal, which is fine for
`i64` but is a type error when `T` is `f64`.

```text
def twice[T](x: T) -> T:
    return x * 2

print(twice(4))
print(twice(1.5))
```

The compiler says:

```text
main.seto: error: line 2: '*' needs both sides to have the same type, found f64 and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     2 |     return x * 2
       |     ^^^^^^^^^^^^
```

The error names the operands, `f64` and `i64`, and tells you how to fix it. If you want to write operations
like these and have the compiler check them *before* the function is used, constrain the type parameter
with a protocol; that is the subject of [Generic Bounds](ch07-04-generic-bounds.md).

## Generic classes

A class can have type parameters too, written after the class name. The class body then uses them like any
other type:

```seto
class Box[T]:
    def __init__(self, value: T):
        self.value = value

    def get(self) -> T:
        return self.value.clone()

b = Box(5)
print(b.get())
c = Box("hi")
print(c.get())
print(b)
print(c)
```

Output:

```text
5
hi
Box[i64](value=5)
Box[str](value='hi')
```

`Box(5)` infers `T = i64` from the argument to `__init__`, and `Box("hi")` infers `T = str`. These are two
different types, `Box[i64]` and `Box[str]`, as the printed forms show. You can name the type yourself in
the constructor, `Box[f64](1.5)`, or in a variable annotation:

```seto
class Box[T]:
    def __init__(self, value: T):
        self.value = value

x: Box[str] = Box("annotated")
print(x)
y = Box[f64](1.5)
print(y)
```

Output:

```text
Box[str](value='annotated')
Box[f64](value=1.5)
```

### Classes with several type parameters

A class made only of fields needs no `__init__`. The field types decide the constructor, in order:

```seto
class Pair[A, B]:
    first: A
    second: B

    def swapped(self) -> Pair[B, A]:
        return Pair(self.second.clone(), self.first.clone())

p = Pair(1, "one")
print(p)
print(p.first)
print(p.swapped())
print(p.swapped().swapped())

q: Pair[str, list[i64]] = Pair("xs", [1, 2])
print(q)
```

Output:

```text
Pair[i64, str](first=1, second='one')
1
Pair[str, i64](first='one', second=1)
Pair[i64, str](first=1, second='one')
Pair[str, list[i64]](first='xs', second=[1, 2])
```

Notice that `swapped` returns `Pair[B, A]`: a method of a generic class can mention the class's type
parameters in any way that makes sense, including in the result.

### A generic container: Stack

The classic use of generics is a container. A stack of any element type, with `push` and `pop`:

```seto
class Stack[T]:
    def __init__(self):
        self.items: list[T] = []

    def push(self: mut[Stack[T]], x: T):
        self.items.append(x)

    def pop(self: mut[Stack[T]]) -> Option[T]:
        if len(self.items) == 0:
            return None
        return Some(self.items.pop())

    def peek(self) -> Option[T]:
        if len(self.items) == 0:
            return None
        return Some(self.items[len(self.items) - 1].clone())

    def __len__(self) -> i64:
        return len(self.items)

s = Stack[i64]()
s.push(1)
s.push(2)
print(len(s))
print(s.peek())
print(s.pop())
print(s.pop())
print(s.pop())

words = Stack[str]()
words.push("a")
words.push("b")
print(words.pop())
```

Output:

```text
2
Option[i64].Some(2)
Option[i64].Some(2)
Option[i64].Some(1)
Option[i64].Nothing
Option[str].Some('b')
```

Three things to notice:

* `Stack[i64]()` has no argument to infer `T` from, so the type argument is written out.
* Methods that change the stack take `self: mut[Stack[T]]`; methods that only look take plain `self`,
  which is a shared borrow. The compiler enforces this exactly as it does for other classes (see
  [Methods and self](ch04-02-methods.md)).
* `pop` returns an `Option[T]` because an empty stack has nothing to give. That is exactly the situation
  [Option](ch06-02-option.md) is for.

### Methods with their own type parameters

A method of a generic class may have type parameters of its own, in addition to the class's. They are
written after the method name:

```seto
class Box[T]:
    def __init__(self, value: T):
        self.value = value

    def get(self) -> T:
        return self.value.clone()

    def with_label[U](self, label: U) -> Pair[T, U]:
        return Pair(self.get(), label)

class Pair[A, B]:
    first: A
    second: B

b = Box(5)
print(b.with_label("five"))
print(b.with_label(5.5))
print(b.with_label(True))
```

Output:

```text
Pair[i64, str](first=5, second='five')
Pair[i64, f64](first=5, second=5.5)
Pair[i64, bool](first=5, second=true)
```

`T` belongs to the box and is fixed when the box is created; `U` belongs to one call of `with_label` and
is inferred again from each argument.

### Static methods and class methods

`@staticmethod` and `@classmethod` work in generic classes, and they can be reached through the class with
its type argument, `Box[i64].of(5)`, or without it when the argument gives the type away:

```seto
class Box[T]:
    def __init__(self, value: T):
        self.value = value

    @staticmethod
    def of(v: T) -> Box[T]:
        return Box(v)

    @classmethod
    def make(cls, v: T) -> Box[T]:
        return cls(v)

print(Box[i64].of(5))
print(Box[str].make("s"))
print(Box.of(7))
```

Output:

```text
Box[i64](value=5)
Box[str](value='s')
Box[i64](value=7)
```

### Generic enums

Enums can be generic as well. `Option` and `Result` are examples, and you can define your own:

```seto
class Maybe[T](Enum):
    Just: T
    Nothing: None

    def or_else(self: Maybe[T], other: T) -> T:
        match move(self):
            case Maybe.Just(v):
                return v
            case Maybe.Nothing:
                return other

a = Maybe.Just(5)
print(a.or_else(0))
b: Maybe[i64] = Maybe.Nothing
print(b.or_else(7))
```

Output:

```text
5
7
```

`Maybe.Nothing` has no payload, so there is nothing to infer `T` from. Without the annotation the compiler
cannot tell which `Maybe` you mean:

```text
class Maybe[T](Enum):
    Just: T
    Nothing: None

x = Maybe.Nothing
```

The compiler says:

```text
main.seto: error: line 5: cannot infer the type parameter T of Maybe; write Maybe[...] or give the value a type
     5 | x = Maybe.Nothing
       | ^^^^^^^^^^^^^^^^^
```

The same happens with the library's own `None`, which is the empty case of `Option`; see
[Option](ch06-02-option.md).

## Mistakes the compiler catches

A generic class always needs its type arguments where a type is written. A bare `Box` is not a type:

```text
class Box[T]:
    v: T

x: Box = Box(1)
```

The compiler says:

```text
main.seto: error: line 4: 'Box' is generic and needs type arguments, e.g. Box[i64]
     4 | x: Box = Box(1)
       | ^^^^^^^^^^^^^^^
```

The number of type arguments must match the number of type parameters:

```text
class Box[T]:
    v: T

b = Box[i64, str](1)
```

The compiler says:

```text
main.seto: error: line 4: Box takes 1 type argument(s), got 2
     4 | b = Box[i64, str](1)
       | ^^^^^^^^^^^^^^^^^^^^
```

And the type arguments must agree with what you store. Here the annotation says `Box[i64]` but the
argument is a string:

```text
class Box[T]:
    v: T

x: Box[i64] = Box("s")
```

The compiler says:

```text
main.seto: error: line 4: conflicting types for T: i64 and str
     4 | x: Box[i64] = Box("s")
       | ^^^^^^^^^^^^^^^^^^^^^^
```

Because a generic `ref[list[T]]` parameter only borrows its list, returning an element of it without
`.clone()` is rejected for the same reason as in any other function:

```text
def first[T](xs: ref[list[T]]) -> T:
    return xs[0]

print(first(["a"]))
```

The compiler says:

```text
main.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 |     return xs[0]
       |     ^^^^^^^^^^^^
```

## Check your understanding

Call the same generic helper with two concrete types. At each call site, write out the
concrete parameter and result types the compiler uses.

## Summary

* Type parameters go in `[...]` after a function, method or class name: `def f[T](...)`,
  `class Box[T]`, `def m[U](self, ...)`.
* The compiler infers type arguments from the call; write them explicitly, `f[T](...)`, when there is
  nothing to infer from or you want a particular type.
* Each distinct use is compiled as its own ordinary code, so generics cost nothing at run time and a generic
  body is checked per instantiation.
* Generic classes (including enums) are written the same way, and their methods may have type parameters of
  their own.
* Generic code that borrows its input clones what it returns.
