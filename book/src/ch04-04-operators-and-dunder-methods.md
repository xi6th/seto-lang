# Operators and Dunder Methods

Before adding an operator to a class, say what the operation means for two actual instances.
Should equality include every field or only the identifier? A small example with two objects
makes that decision visible to the person reading the method.

Built-in types respond to `+`, `==`, `<`, `len(...)`, `x[i]` and `print(...)`. Your own classes can respond
to them too. You teach a class an operator by defining a *special method* with a fixed name, and from
then on the expression `a + b` means `a.__add__(b)`.

Special methods are called *dunder* methods ("double underscore"), because their names begin and end
with two underscores. You never call them by name; the language calls them for you when the matching
syntax appears. `__init__`, which you already know, is the most familiar one.

## Printing: `__str__` and `__repr__`

Every class prints by default as its name and fields. Define `__str__` to choose the text:

```seto
class Money:
    def __init__(self, cents: i64):
        self.cents = cents

    def __str__(self) -> str:
        return "$" + str(self.cents // 100) + "." + f"{self.cents % 100:02d}"

price = Money(1250)
print(price)
print(str(price))
print(f"total: {price}")
```

Output:

```text
$12.50
$12.50
total: $12.50
```

`__str__` is used by `print`, by `str(...)`, and by f-strings. It must take only `self` and return a `str`.

A second method, `__repr__`, gives the text used when an object is shown *inside* another value, such as
a list. It is meant to be an unambiguous form for debugging:

```seto
class Vec2:
    def __init__(self, x: f64, y: f64):
        self.x = x
        self.y = y

    def __str__(self) -> str:
        return "(" + str(self.x) + ", " + str(self.y) + ")"

    def __repr__(self) -> str:
        return "Vec2<" + str(self.x) + "," + str(self.y) + ">"

v = Vec2(1.0, 2.0)
print(v)
print([v.clone(), Vec2(3.0, 4.0)])
```

Output:

```text
(1.0, 2.0)
[Vec2<1.0,2.0>, Vec2<3.0,4.0>]
```

If you define neither, the default rendering (`Vec2(x=1.0, y=2.0)`) is used everywhere.

## Equality and ordering

Without any code, `==` and `!=` compare two objects field by field. Define `__eq__` when "equal" should
mean something else. Here two accounts are the same account if their ids match, whatever else differs:

```seto
class Account:
    def __init__(self, id: i64, balance: i64):
        self.id = id
        self.balance = balance

    def __eq__(self, other: Account) -> bool:
        return self.id == other.id

a = Account(1, 100)
b = Account(1, 999)
c = Account(2, 100)
print(a == b)
print(a == c)
print(a != c)
```

Output:

```text
true
false
true
```

You wrote only `__eq__`, and `!=` works: it is `not (a == c)`. You may also define `__ne__` yourself.

The comparison operators map to `__lt__` (`<`), `__le__` (`<=`), `__gt__` (`>`) and `__ge__` (`>=`).
You only need to supply the ones you use, because the compiler will *reflect* a missing one: `a > b` can
be evaluated as `b < a`.

```seto
class Version:
    def __init__(self, major: i64, minor: i64):
        self.major = major
        self.minor = minor

    def __lt__(self, other: Version) -> bool:
        if self.major != other.major:
            return self.major < other.major
        return self.minor < other.minor

old = Version(1, 4)
new = Version(2, 0)
print(old < new)
print(new < old)
print(new > old)
```

Output:

```text
true
false
true
```

Every comparison method takes `self` and one operand and returns a `bool`. If the types on both sides of
`==` differ, the expression is rejected before any special method is consulted:

```text
print("a" == 1)
```

The compiler stops with:

```text
prog.seto: error: line 1: '==' needs both sides to have the same type, found str and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     1 | print("a" == 1)
       | ^^^^^^^^^^^^^^^
```

> **Sorting.** A class with `__lt__` can be compared with `<`, but `list.sort()` currently orders only
> integers, floats and strings. Sorting a list of your own objects is not supported yet:
>
> ```text
> a list of P cannot be sorted (only integers, floats and strings)
> ```

## Arithmetic operators

Each arithmetic operator has a special method:

| Operator | Method | Reflected (left operand is not your class) |
|---|---|---|
| `a + b` | `__add__` | `__radd__` |
| `a - b` | `__sub__` | `__rsub__` |
| `a * b` | `__mul__` | `__rmul__` |
| `a / b` | `__truediv__` | `__rtruediv__` |
| `a // b` | `__floordiv__` | `__rfloordiv__` |
| `a % b` | `__mod__` | `__rmod__` |
| `a & b`, `a \| b`, `a ^ b` | `__and__`, `__or__`, `__xor__` | `__rand__`, `__ror__`, `__rxor__` |
| `a << b`, `a >> b` | `__lshift__`, `__rshift__` | none |

A vector class shows the idea:

```seto
class Vec2:
    def __init__(self, x: f64, y: f64):
        self.x = x
        self.y = y

    def __str__(self) -> str:
        return "(" + str(self.x) + ", " + str(self.y) + ")"

    def __add__(self, other: Vec2) -> Vec2:
        return Vec2(self.x + other.x, self.y + other.y)

    def __sub__(self, other: Vec2) -> Vec2:
        return Vec2(self.x - other.x, self.y - other.y)

    def __mul__(self, k: f64) -> Vec2:
        return Vec2(self.x * k, self.y * k)

a = Vec2(1.0, 2.0)
b = Vec2(3.0, 5.0)
print(a + b)
print(b - a)
print(a * 3.0)
print(a + b + a)
```

Output:

```text
(4.0, 7.0)
(2.0, 3.0)
(3.0, 6.0)
(5.0, 9.0)
```

The method decides both the operand type and the result type. `__add__` above takes another `Vec2` and
returns a `Vec2`, while `__mul__` takes an `f64` (a scale factor). Operators chain naturally,
as `a + b + a` shows.

Compound assignment comes for free: `a += b` means `a = a + b`.

### When your object is on the right

`a * 3.0` calls `a.__mul__(3.0)`. But `3.0 * a` has a float on the left, and a float does not know how
to multiply by a `Vec2`. The compiler then looks for the *reflected* method on the right operand,
`a.__rmul__(3.0)`. Supply it to make the operator work both ways:

```seto
class Vec2:
    def __init__(self, x: f64, y: f64):
        self.x = x
        self.y = y

    def __str__(self) -> str:
        return "(" + str(self.x) + ", " + str(self.y) + ")"

    def __mul__(self, k: f64) -> Vec2:
        return Vec2(self.x * k, self.y * k)

    def __rmul__(self, k: f64) -> Vec2:
        return Vec2(self.x * k, self.y * k)

v = Vec2(1.0, 2.0)
print(v * 2.0)
print(2.0 * v)
```

Output:

```text
(2.0, 4.0)
(2.0, 4.0)
```

### What the compiler checks

An operator on a class that does not define it is an error, and so is mixing a class with a type its
method does not accept:

```text
class C:
    n: i64

print(C(1) + C(2))
```

The compiler stops with:

```text
prog.seto: error: line 4: '+' does not work on C values
     4 | print(C(1) + C(2))
       | ^^^^^^^^^^^^^^^^^^
```

```text
class C:
    n: i64

    def __add__(self, other: C) -> C:
        return C(self.n + other.n)

print(C(1) + 2)
```

The compiler stops with:

```text
prog.seto: error: line 7: '+' needs both sides to have the same type, found C and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     7 | print(C(1) + 2)
       | ^^^^^^^^^^^^^^^
```

The message for the second reminds you that Seto never converts types implicitly. If you want `C(1) + 2`
to work, write an `__add__` whose parameter is an `i64`.

## Unary operators

Negation (`-x`) uses `__neg__`, and bitwise not (`~x`) uses `__invert__`. Both take only `self`:

```seto
class Vec2:
    def __init__(self, x: f64, y: f64):
        self.x = x
        self.y = y

    def __str__(self) -> str:
        return "(" + str(self.x) + ", " + str(self.y) + ")"

    def __neg__(self) -> Vec2:
        return Vec2(-self.x, -self.y)

print(-Vec2(1.0, -2.0))
```

Output:

```text
(-1.0, 2.0)
```

Without `__neg__`, `-C(1)` is rejected with `unary '-' needs a signed number, found C`.

## Containers: len, indexing and `in`

Four special methods let an object behave like a collection:

| Syntax | Method | Takes | Returns |
|---|---|---|---|
| `len(x)` | `__len__` | `self` | an integer |
| `x[i]` | `__getitem__` | `self`, an index | any type |
| `x[i] = v` | `__setitem__` | `self`, an index, a value | nothing |
| `v in x`, `v not in x` | `__contains__` | `self`, the value | `bool` |

A small collection of strings shows all four working together:

```seto
class Bag:
    def __init__(self):
        self.items: list[str] = []

    def add(self: mut[Bag], s: str):
        self.items.append(s)

    def __len__(self) -> i64:
        return len(self.items)

    def __getitem__(self, i: i64) -> str:
        return self.items[i].clone()

    def __setitem__(self, i: i64, s: str):
        self.items[i] = s

    def __contains__(self, s: str) -> bool:
        for it in self.items:
            if it == s:
                return True
        return False

b = Bag()
b.add("a")
b.add("b")
print(len(b))
print(b[1])
b[0] = "z"
print(b[0])
print("b" in b)
print("q" in b)
print("q" not in b)
for i in range(len(b)):
    print(i, b[i])
```

Output:

```text
2
b
z
true
false
true
0 z
1 b
```

Two details are worth noticing. `__getitem__` returns `self.items[i].clone()`: an element is owned by
the list, so handing out the string means handing out a copy (see
[Methods and self](ch04-02-methods.md)). And the loop at the end uses `range(len(b))` and indexing,
because there is no `__iter__` yet: `for x in b` on a class is rejected with `cannot loop over a Bag`.

With the right methods missing, the matching syntax is rejected with a message that names what to
define:

```text
class C:
    n: i64

print(len(C(1)))
```

The compiler stops with:

```text
prog.seto: error: line 4: a C has no len(): define __len__
     4 | print(len(C(1)))
       | ^^^^^^^^^^^^^^^^
```

```text
class C:
    n: i64

print(C(1)[0])
```

The compiler stops with:

```text
prog.seto: error: line 4: a C cannot be indexed: define __getitem__
     4 | print(C(1)[0])
       | ^^^^^^^^^^^^^^
```

## Parameters of special methods are borrowed

In `def __add__(self, other: Vec2)`, the parameter `other` is written as a plain `Vec2`, which in an
ordinary function would *take* the argument and move it. In a special method the operands after `self`
are only looked at, so they are treated as borrows. That is why `a + b` leaves both `a` and `b`
usable afterwards, as `a + b + a` did. (The one exception is the value stored by `__setitem__`, which
does move into the container.)

## Copying and cleaning up

Two more special methods change what the language does automatically:

* `__copy__` replaces what `.clone()` does for the class. It takes only `self` and returns the new
  object, so you can control which fields are copied and how.
* `__del__` is the destructor, run when an object is freed. It is covered in
  [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md).

```seto
class Doc:
    def __init__(self, title: str):
        self.title = title
        self.copies = 0

    def __copy__(self) -> Doc:
        d = Doc(self.title + " (copy)")
        d.copies = self.copies + 1
        return d

a = Doc("report")
b = a.clone()
c = b.clone()
print(a.title, a.copies)
print(b.title, b.copies)
print(c.title, c.copies)
```

Output:

```text
report 0
report (copy) 1
report (copy) (copy) 2
```

## Rules the compiler enforces

Each special method has a fixed shape, so a mistake is reported where it is made.

A wrong number of parameters:

```text
class C:
    n: i64

    def __eq__(self) -> bool:
        return True
```

The compiler stops with:

```text
prog.seto: error: line 4: __eq__ takes self and 1 more parameter(s)
     4 |     def __eq__(self) -> bool:
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^
```

A wrong return type:

```text
class C:
    n: i64

    def __str__(self) -> i64:
        return 1
```

The compiler stops with:

```text
prog.seto: error: line 4: __str__ must return a str
     4 |     def __str__(self) -> i64:
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^
```

And a special method the language does not support. A class cannot define `__hash__`, because dictionary keys
must be integers, booleans or strings, so nothing would ever call it:

```text
class C:
    n: i64

    def __hash__(self) -> i64:
        return 1
```

The compiler stops with:

```text
prog.seto: error: line 4: the special method __hash__ is not supported
     4 |     def __hash__(self) -> i64:
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^^
```

## Check your understanding

Pick one operation your class can support, such as equality. Decide what it means for two
instances before implementing the special method, then test both equal and unequal inputs.

## Summary

* Special methods have names like `__add__` and are called by syntax, not by name.
* `__str__` controls `print`, `str(...)` and f-strings; `__repr__` controls the form used inside lists.
* `==` and `!=` compare field by field unless you define `__eq__`; `<`, `<=`, `>`, `>=` use `__lt__`,
  `__le__`, `__gt__`, `__ge__`, and a missing one is reflected from its mirror.
* Arithmetic and bitwise operators map to `__add__`, `__sub__`, `__mul__`, `__truediv__`, `__floordiv__`,
  `__mod__`, `__and__`, `__or__`, `__xor__`, `__lshift__`, `__rshift__`; the right-hand versions
  (`__radd__` and friends) make `2.0 * v` work.
* `__neg__` and `__invert__` are the unary operators; `__len__`, `__getitem__`, `__setitem__` and
  `__contains__` make a class a collection (without iteration).
* The operands after `self` are borrowed, `__copy__` customises `.clone()`, and `__del__` is the
  destructor.
* The compiler checks each method's parameter count and return type, and rejects special methods it
  does not support.
