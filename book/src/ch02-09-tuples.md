# Tuples and Unpacking

A function that computes a width and a height can return both in one tuple. The order gives
each value its meaning. Unpacking into `width, height` at the call site makes that meaning
visible in the rest of the program.

A *tuple* groups a fixed number of values into one. Unlike a list, whose items all have the same type and whose
length can change, a tuple has a fixed length and each position has its own type. A pair of a name and an age, a
point with three coordinates, a result together with a status: these are the natural uses.

## Creating tuples

A tuple is written as values separated by commas, in parentheses:

```seto
point = (3, 4)
person = ("Ada", 36)
mixed = (3, "three", 3.5)

print(point)
print(person)
print(mixed)
```

Output:

```text
(3, 4)
('Ada', 36)
(3, 'three', 3.5)
```

The type of a tuple lists the type of every position: `point` is a `tuple[i64, i64]`, `person` a
`tuple[str, i64]` and `mixed` a `tuple[i64, str, f64]`. You write that type wherever the compiler needs to be
told, for example in a function signature or an empty list:

```seto
origin: tuple[i64, i64] = (0, 0)
print(origin)

pairs: list[tuple[i64, str]] = [(1, "a"), (2, "b"), (3, "c")]
print(pairs)
```

Output:

```text
(0, 0)
[(1, 'a'), (2, 'b'), (3, 'c')]
```

A tuple holds at most 15 values, and the empty tuple `()` is not supported. If you find yourself wanting more
than a handful of positions, a [class](ch04-00-classes.md) with named fields is clearer.

## Reading a tuple

Individual positions are read with an index in square brackets, starting from 0. A negative index counts from
the end:

```seto
t = (10, 20, 30)
print(t[0])
print(t[2])
print(t[-1])
print(t[-2])
```

Output:

```text
10
30
30
20
```

Because every position may have a different type, the compiler has to know the type of `t[i]` when it compiles
the program. That is why the index must be a constant: a literal number, not a variable. Out-of-range
indexes are also caught at compile time:

```text
t = (1, 2)
i = 0
print(t[i])
```

The compiler stops with:

```text
example.seto: error: line 3: a tuple index must be a constant number (its type depends on it)
     3 | print(t[i])
       | ^^^^^^^^^^^
```

```text
t = (1, "a")
print(t[5])
```

The compiler stops with:

```text
example.seto: error: line 2: the tuple index 5 is out of range for a tuple[i64, str]
     2 | print(t[5])
       | ^^^^^^^^^^^
```

The type of the result is the type of that position, so `t[1] + "!"` is a string operation and `t[0] + 1` a
number one:

```seto
record = (7, "seven", 7.5)
print(record[0] + 1)
print(record[1] + "!")
print(record[2] * 2.0)
```

Output:

```text
8
seven!
15.0
```

### Tuples are read-only

You can read a position, but not assign to it. To change a tuple, build a new one:

```text
t = (1, "a")
t[0] = 2
```

The compiler stops with:

```text
example.seto: error: line 2: only list items can be assigned to; tuple[i64, str] values are read-only
     2 | t[0] = 2
       | ^^^^^^^^
```

Assigning a whole new tuple to the variable is fine, as long as the type is the same:

```seto
position = (1, 2)
position = (3, 4)
print(position)
```

Output:

```text
(3, 4)
```

### Comparing and printing

Two tuples are equal when they have the same type and all their positions are equal. `print` shows them in
parentheses, with strings quoted:

```seto
p = (1, "one")
q = (1, "one")
print(p == q)
print(p != (2, "two"))
print((1.5, True))
```

Output:

```text
true
true
(1.5, true)
```

## Unpacking

Indexing is awkward when you want all the pieces. *Unpacking* assigns each position of a tuple to its own
variable in one statement:

```seto
person = ("Ada", 36)
name, age = person
print(name)
print(age)
```

Output:

```text
Ada
36
```

The names on the left are matched to the positions from first to last. The count has to match the tuple, or
the compiler reports the mismatch:

```text
def pair() -> tuple[i64, i64]:
    return 1, 2

a, b, c = pair()
```

The compiler stops with:

```text
example.seto: error: line 4: cannot unpack a tuple[i64, i64] into 3 name(s)
     4 | a, b, c = pair()
       | ^^^^^^^^^^^^^^^^
```

```text
a, b = (1, 2, 3)
```

The compiler stops with:

```text
example.seto: error: line 1: cannot unpack 3 value(s) into 2 name(s)
     1 | a, b = (1, 2, 3)
       | ^^^^^^^^^^^^^^^^
```

Only tuples can be unpacked; trying to unpack anything else, such as `a, b = 5`, is an error.

### Ignoring a position

Use `_` for a position you do not need:

```seto
first, _ = (10, "ignored")
print(first)

_, middle, _ = (1, "m", 3)
print(middle)
```

Output:

```text
10
m
```

### Swapping

Unpacking happens after the right-hand side is fully evaluated, so a swap needs no temporary variable:

```seto
a, b = 1, 2
a, b = b, a
print(a)
print(b)

left, right = "left", "right"
left, right = right, left
print(left)
print(right)
```

Output:

```text
2
1
right
left
```

The right side of `a, b = b, a` builds the tuple `(b, a)` first and only then assigns it, which is why the
values are not overwritten along the way.

## Returning several values

The most common use of tuples is to let a function return more than one result. The caller unpacks them at the
call:

```seto
def min_max(xs: ref[list[i64]]) -> tuple[i64, i64]:
    lo = xs[0]
    hi = xs[0]
    for x in xs:
        if x < lo:
            lo = x
        if x > hi:
            hi = x
    return lo, hi

lo, hi = min_max([4, 9, 2, 7])
print(lo)
print(hi)
```

Output:

```text
2
9
```

`return lo, hi` is `return (lo, hi)` without the parentheses. A function can return parts of different types:

```seto
def describe(n: i64) -> tuple[i64, str, list[i64]]:
    return n, "n" + str(n), [n, n * 2]

number, label, multiples = describe(3)
print(number)
print(label)
print(multiples)
```

Output:

```text
3
n3
[3, 6]
```

If you do not unpack the result, the whole tuple is one value, and you index into it:

```seto
def div_mod(a: i64, b: i64) -> tuple[i64, i64]:
    return a // b, a % b

result = div_mod(17, 5)
print(result[0])
print(result[1])
```

Output:

```text
3
2
```

## Unpacking in a for loop

A `for` loop can unpack each item of a list of tuples, which is a convenient way to walk over pairs:

```seto
pairs: list[tuple[i64, str]] = [(1, "a"), (2, "b"), (3, "c")]
for number, letter in pairs:
    print(letter + str(number))
```

Output:

```text
a1
b2
c3
```

The loop borrows the list, so the strings are not copied and the list is intact afterwards. `enumerate` uses the
same mechanism to give you an index with each item:

```seto
names = ["ada", "grace", "linus"]
for i, name in enumerate(names):
    print(f"{i + 1}. {name}")
```

Output:

```text
1. ada
2. grace
3. linus
```

The names in the loop header must be new. Reusing a variable that already exists is an error
(`is already a variable; a loop cannot rebind it`).

## Tuples and ownership

A tuple owns what is inside it, and the tuple is itself an owned value. Assigning it to another name or passing
it to a function by value *moves* it, even when every position is a plain number. The parts are freed together
when the tuple is.

```seto
def label_length(p: tuple[str, i64]) -> i64:
    return len(p[0]) + p[1]

pt = ("abc", 6)
print(label_length(pt))
```

Output:

```text
9
```

After the call, `pt` has moved into the function and can no longer be used. To keep it, borrow instead with
`ref[...]`; the function can still read every position:

```seto
def label_length(p: ref[tuple[str, i64]]) -> i64:
    return len(p[0]) + p[1]

pt = ("abc", 6)
print(label_length(pt))
print(label_length(pt))
print(pt)
```

Output:

```text
9
9
('abc', 6)
```

### Unpacking a variable

Unpacking a *temporary* (a literal, or the result of a call) takes its parts apart: the heap parts move into the
new names. Unpacking a *variable* leaves the variable whole, so it clones the heap parts into the new names
instead:

```seto
t = ("a", "b")
x, y = t
print(x, y)
print(t)
```

Output:

```text
a b
('a', 'b')
```

When you do want to consume the variable and avoid the copies, say so with `move`:

```seto
t = ("a", "b")
x, y = move(t)
print(x, y)
```

Output:

```text
a b
```

After `move(t)` the name `t` is spent, and using it is the familiar error:

```text
p = ("a", "b")
a, b = move(p)
print(p)
```

The compiler stops with:

```text
example.seto: error: line 3: use of moved value 'p' (moved at line 2)
     3 | print(p)
       | ^^^^^^^^
```

[Moves and Clones](ch03-02-moves-and-clones.md) explains the underlying rules.

## Tuples in other types

Tuples fit anywhere a type does: as list items, dictionary values, class fields, and as the payload of an
`Option` or a `Result`:

```seto
class Row:
    def __init__(self, label: str, cell: tuple[i64, i64]):
        self.label = label
        self.cell = cell

    def width(self) -> i64:
        return self.cell[1] - self.cell[0]

row = Row("a", (3, 10))
print(row.width())

scores: dict[str, tuple[i64, i64]] = {}
scores["ada"] = (3, 4)
print(scores["ada"])
```

Output:

```text
7
(3, 4)
```

```seto
def lookup(i: i64) -> Option[tuple[str, i64]]:
    if i < 0:
        return None
    return Some(("v" + str(i), i * 10))

print(lookup(2))
print(lookup(-1))
```

Output:

```text
Option[tuple[str, i64]].Some(('v2', 20))
Option[tuple[str, i64]].Nothing
```

The last example uses `Option`, which gets a [page of its own](ch06-02-option.md).

## Check your understanding

Return two numbers from a helper and unpack them at the call site. Name each result for the
role it plays so you can tell their positions apart when they have the same type.

## Summary

* A tuple holds a fixed number of values of possibly different types: `(1, "a", 2.5)`, with the type
  `tuple[i64, str, f64]`. It holds at most 15 values.
* Read positions with a constant index, `t[0]`, or `t[-1]` from the end. Positions are read-only.
* Unpack with `a, b = t`, ignore positions with `_`, and swap with `a, b = b, a`.
* Return several values by returning a tuple; unpack them at the call, or in a `for` loop over a list of tuples.
* A tuple owns its contents: moving it moves them. Unpacking a variable clones the heap parts, and `move(t)`
  consumes the variable instead.
