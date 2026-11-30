# List Methods

A `list[T]` is an ordered, growable sequence of values that all have the same type `T`. This page is the
reference for everything a list can do: creating one, reading and changing items, the eleven list methods,
and the built-in functions that take lists (`len`, `sum`, `min`, `max`, `sorted`, `reversed`, `enumerate`
and `zip`). The first look at lists is in [Lists and Dictionaries](ch02-10-lists-and-dicts.md).

## Creating lists

A list literal is a comma-separated sequence in square brackets. All the items must have one type, and the
compiler works that type out from them:

```seto
numbers = [3, 1, 2]
names = ["ada", "grace"]
prices = [9.99, 4.5]
pairs = [(1, "one"), (2, "two")]
grid = [[1, 2], [3, 4]]
print(numbers, names, prices)
print(pairs)
print(grid)
```

Output:

```text
[3, 1, 2] ['ada', 'grace'] [9.99, 4.5]
[(1, 'one'), (2, 'two')]
[[1, 2], [3, 4]]
```

An **empty** list has no items to learn the type from, so you must say what it holds. The usual way is a
type annotation on the variable:

```seto
todo: list[str] = []
print(todo, len(todo))
todo.append("write docs")
print(todo)
```

Output:

```text
[] 0
['write docs']
```

```text
nothing = []
```

The compiler stops with:

```text
main.seto: error: line 1: cannot tell what an empty list holds; write e.g. xs: list[int] = []
     1 | nothing = []
       | ^^^^^^^^^^^^
```

Mixing types in one list is an error, because every item must have the same type:

```text
mixed = [1, "two"]
```

The compiler stops with:

```text
main.seto: error: line 1: list items must all have one type: found str after i64
     1 | mixed = [1, "two"]
       | ^^^^^^^^^^^^^^^^^^
```

`list * n` repeats a list, and `list + list` joins two lists into a new one:

```seto
zeros = [0] * 5
print(zeros)
print([1, 2] + [3, 4])
```

Output:

```text
[0, 0, 0, 0, 0]
[1, 2, 3, 4]
```

## Reading items

`len(xs)` is the number of items. `xs[i]` is the item at position `i`, counting from 0, and a negative index
counts from the end. `xs[a:b]` makes a **new** list holding the items from `a` up to (not including) `b`;
either bound may be left out, and bounds that are too large are clamped. `x in xs` tests membership, and
`x not in xs` is its opposite:

```seto
xs = [10, 20, 30, 40, 50]
print(len(xs))
print(xs[0], xs[-1], xs[-2])
print(xs[1:4])
print(xs[:2], xs[3:])
print(xs[3:1], xs[10:])
print(30 in xs, 35 in xs, 35 not in xs)
```

Output:

```text
5
10 50 40
[20, 30, 40]
[10, 20] [40, 50]
[] []
true false true
```

A single index that is out of range stops the program, with the line number:

```text
xs = [1, 2, 3]
print(xs[5])
```

The program stops with exit status 1 and:

```text
seto: line 2: list index out of range
```

Equality works on lists of any type: `==` is true when the two lists have the same length and equal items,
in order. The ordering operators `<` and `>` are not defined for lists.

```seto
print([1, 2, 3] == [1, 2, 3])
print(["a", "b"] == ["a", "c"])
print([1, 2] != [1, 2, 3])
```

Output:

```text
true
false
true
```

## Changing items

Assigning to `xs[i]` replaces an existing item. The index must already be in range: assigning past the end
does not grow the list (use `append` for that). Compound assignments such as `+=` work on items too:

```seto
xs = [1, 2, 3]
xs[1] = 20
xs[0] += 100
print(xs)
```

Output:

```text
[101, 20, 3]
```

```text
xs = [1, 2, 3]
xs[3] = 4
```

The program stops with exit status 1 and:

```text
seto: line 2: list assignment index out of range
```

## The methods

The methods that change a list need the list to be mutable; they take it as `mut[list[T]]`, which a plain
variable always is. Methods that only read take `ref[list[T]]`. Here is the whole set:

| Method | Returns | What it does |
|---|---|---|
| `xs.append(x)` | nothing | add `x` at the end |
| `xs.insert(i, x)` | nothing | insert `x` before position `i` |
| `xs.extend(other)` | nothing | append every item of `other` |
| `xs.remove(x)` | `bool` | remove the first item equal to `x`; say whether there was one |
| `xs.pop()` | the item | remove and return the last item |
| `xs.pop(i)` | the item | remove and return the item at `i` |
| `xs.index(x)` | `i64` | position of the first `x`, or -1 |
| `xs.count(x)` | `i64` | how many items equal `x` |
| `xs.sort()` | nothing | sort in place, ascending |
| `xs.reverse()` | nothing | reverse in place |
| `xs.clear()` | nothing | remove every item |
| `xs.copy()` | a new list | an independent copy (also called `.clone()`) |

Methods that return nothing cannot be used as a value, so `ys = xs.sort()` is a compile error. This is on
purpose: it stops the common mistake of thinking `sort` returns the sorted list. To get a sorted *copy*, use
the function `sorted(xs)`.

### Adding items

`append` adds one item at the end. `extend` adds all the items of another list and leaves that list
unchanged. `insert(i, x)` puts `x` before position `i`, shifting later items up; a position beyond the end
appends, and a negative position counts from the end (clamped at the start):

```seto
xs = [1, 2, 3]
xs.append(4)
print(xs)
xs.extend([5, 6])
print(xs)
xs.insert(0, 99)
print(xs)
xs.insert(2, 77)
print(xs)
xs.insert(100, 5)
print(xs)
xs.insert(-1, 6)
print(xs)
```

Output:

```text
[1, 2, 3, 4]
[1, 2, 3, 4, 5, 6]
[99, 1, 2, 3, 4, 5, 6]
[99, 1, 77, 2, 3, 4, 5, 6]
[99, 1, 77, 2, 3, 4, 5, 6, 5]
[99, 1, 77, 2, 3, 4, 5, 6, 6, 5]
```

### Removing items

`pop()` removes and returns the last item, `pop(i)` the item at position `i`. Popping from an empty list or
from an index that does not exist stops the program. `remove(x)` finds the first item equal to `x` and
removes it. Because Seto has no exceptions, it *returns* `true` if it removed something and `false` if `x`
was not in the list. `clear()` empties the list:

```seto
xs = [5, 7, 9, 7]
print(xs.pop())
print(xs.pop(0))
print(xs)
print(xs.remove(7))
print(xs.remove(42))
print(xs)
xs.clear()
print(xs, len(xs))
```

Output:

```text
7
5
[7, 9]
true
false
[9]
[] 0
```

```text
xs: list[i64] = []
print(xs.pop())
```

The program stops with exit status 1 and:

```text
seto: line 2: pop from empty list
```

### Searching

`index(x)` returns the position of the first item equal to `x`, or **-1** if there is none. `count(x)` tells
how many items equal `x`. For a plain yes/no question, `x in xs` is simpler:

```seto
xs = [4, 8, 8, 15]
print(xs.index(8), xs.index(99))
print(xs.count(8), xs.count(99))

pos = xs.index(15)
if pos >= 0:
    print("15 is at " + str(pos))
```

Output:

```text
1 -1
2 0
15 is at 3
```

### Sorting and reversing

`sort()` rearranges the list in place into ascending order. It works for lists of integers, floats and
strings (strings compare byte by byte). A list of anything else, such as bools or nested lists, cannot be
sorted and is a compile error. `reverse()` reverses in place:

```seto
nums = [3, 1, 2]
nums.sort()
print(nums)
nums.reverse()
print(nums)

names = ["pear", "apple", "fig", "banana"]
names.sort()
print(names)

temps = [21.5, -3.25, 0.0]
temps.sort()
print(temps)
```

Output:

```text
[1, 2, 3]
[3, 2, 1]
['apple', 'banana', 'fig', 'pear']
[-3.25, 0.0, 21.5]
```

```text
flags = [True, False]
flags.sort()
```

The compiler stops with:

```text
main.seto: error: line 2: a list of bool cannot be sorted (only integers, floats and strings)
     2 | flags.sort()
       | ^^^^^^^^^^^^
```

The methods always sort ascending; for descending order, sort and then reverse.

`sort()` and `sorted()` use all CPUs by themselves for lists of 20,000 items or more, with the same result as
the sequential sort (it is stable), and `xs.par_sort()` asks for the parallel sort for any list above a few
thousand items. `sum()` does the same for integer lists of 65,536 items or more, and `par_sum(xs)` is the
explicit form (it also adds floats, in a fixed order that does not depend on the number of threads). See
[Data Parallelism](ch08-05-data-parallelism.md).

### Copying

Assigning a list to another variable does not copy it. It *moves* it, as every owned value moves, and the
original variable cannot be used any more. To get two independent lists, call `copy()` (or `clone()`), or
take a full slice with `xs[:]`:

```seto
original = [1, 2, 3]
duplicate = original.copy()
duplicate.append(4)
print(original)
print(duplicate)

third = original[:]
third[0] = 100
print(original, third)
```

Output:

```text
[1, 2, 3]
[1, 2, 3, 4]
[1, 2, 3] [100, 2, 3]
```

```text
a = [1, 2, 3]
b = a
print(a)
```

The compiler stops with:

```text
main.seto: error: line 3: use of moved value 'a' (moved at line 2)
     3 | print(a)
       | ^^^^^^^^
```

## Functions that take lists

These are ordinary functions, not methods, and they never change the list they are given.

| Function | Result | What it does |
|---|---|---|
| `sorted(xs)` | a new list | the items in ascending order (integers, floats, strings) |
| `reversed(xs)` | a new list | the items in reverse order |
| `sum(xs)` | the item type | the total of a list of integers or floats |
| `min(xs)`, `max(xs)` | the item type | the smallest or largest item (integers, floats, strings) |
| `enumerate(xs)` | pairs | in a `for` loop: position and item |
| `zip(xs, ys)` | pairs | in a `for` loop: items from two lists together |

```seto
xs = [5, 2, 9, 1]
print(sorted(xs))
print(reversed(xs))
print(xs)
print(sum(xs), min(xs), max(xs))
print(sum([0.5, 0.25]))
print(min(["b", "a", "c"]), max(["b", "a", "c"]))
```

Output:

```text
[1, 2, 5, 9]
[1, 9, 2, 5]
[5, 2, 9, 1]
17 1 9
0.75
a c
```

`sum`, `min` and `max` of an **empty** list is not meaningful, so an empty list literal there is a compile
error; with a typed empty list, `min` and `max` stop the program. To compute an average you need to convert
explicitly, because `/` is only for floats:

```seto
scores = [90, 85, 77]
average = f64(sum(scores)) / f64(len(scores))
print(average)
```

Output:

```text
84.0
```

`enumerate` and `zip` appear in `for` loops over named lists. `enumerate` gives the position and the item,
`zip` walks two lists in step and stops at the shorter one:

```seto
names = ["ada", "grace", "edsger"]
for i, name in enumerate(names):
    print(i, name)

xs = [1, 2, 3]
ys = [10, 20]
for a, b in zip(xs, ys):
    print(a + b)
```

Output:

```text
0 ada
1 grace
2 edsger
11
22
```

(The next page, [Dictionaries](ch09-03-dicts.md), covers the same idea for key-value pairs with
`d.items()`.)

## Looping

A `for` loop visits each item in order, giving a *borrowed* view of it. Inside the loop you may read the
list, but you cannot change its length, because the loop is using it:

```seto
xs = [1, 2, 3]
total = 0
for x in xs:
    total += x
print(total)

for i in range(len(xs)):
    xs[i] *= 2
print(xs)
```

Output:

```text
6
[2, 4, 6]
```

```text
xs = [1, 2, 3]
for x in xs:
    xs.append(x)
```

The compiler stops with:

```text
main.seto: error: line 3: cannot change 'xs' while a loop or match is borrowing it
     3 |     xs.append(x)
       |     ^^^^^^^^^^^^
```

To build a new list from an old one, loop and `append` to a second list:

```seto
numbers = [1, 2, 3, 4, 5, 6]
evens: list[i64] = []
for n in numbers:
    if n % 2 == 0:
        evens.append(n)
print(evens)
```

Output:

```text
[2, 4, 6]
```

## Lists and ownership

A list owns its items. Putting a string or another list into a list moves it in; taking one out with `pop`
or `remove` hands ownership back. Reading an item with `xs[i]` gives a *borrowed* value, so to keep it in a
separate variable you must clone it:

```seto
names = ["ada", "grace"]
first = names[0].clone()
names[0] = "edsger"
print(first, names)

taken = names.pop(0)
print(taken + "!")
```

Output:

```text
ada ['edsger', 'grace']
edsger!
```

```text
names = ["ada", "grace"]
first = names[0]
print(first)
```

The compiler stops with:

```text
main.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 | first = names[0]
       | ^^^^^^^^^^^^^^^^
```

A function that only reads a list takes it as `ref[list[T]]`; one that changes it takes `mut[list[T]]`; one
that takes it by value consumes it:

```seto
def total(xs: ref[list[i64]]) -> i64:
    t = 0
    for x in xs:
        t += x
    return t

def add_one(xs: mut[list[i64]]):
    xs.append(1)

v: list[i64] = []
add_one(v)
add_one(v)
print(v, total(v))
```

Output:

```text
[1, 1] 2
```

## Summary

* A list holds items of one type; an empty list needs an annotation such as `xs: list[i64] = []`.
* Index with `xs[i]` (negative from the end), slice with `xs[a:b]`, test with `in`; out-of-range single
  indexes stop the program.
* The methods are `append`, `insert`, `extend`, `remove`, `pop`, `index`, `count`, `sort`, `reverse`, `clear`
  and `copy`. `remove` returns a bool and `index` returns -1, so nothing needs exceptions.
* `sorted`, `reversed`, `sum`, `min`, `max`, `enumerate` and `zip` work on lists without changing them.
* Lists are owned: assigning moves, `copy()` duplicates, and `xs[i]` borrows.
