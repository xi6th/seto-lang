# Lists and Dictionaries

If you're storing a queue of songs, position is part of the data. If you're storing a play
count per song, the song name or ID is the natural way in. That difference helps you decide
between a list and a dictionary before writing any code.

Two collections cover most of what programs store: a *list*, an ordered sequence of items, and a *dictionary*,
a table that looks values up by key. This page introduces both and shows how they fit with the rest of the
language. The complete catalogue of their methods is in [List Methods](ch09-02-lists.md) and
[Dictionaries](ch09-03-dicts.md).

Both collections own their contents. That is what makes them safe without a garbage collector, and it has
a few consequences that you will meet below; [chapter 3](ch03-00-ownership.md) explains the ideas in full.

## Lists

### Creating a list

A list is written with square brackets. Its type is `list[T]`, where `T` is the type of the items:

```seto
numbers = [3, 1, 4, 1, 5]
names = ["ada", "grace", "linus"]
flags = [True, False, True]
ratios = [0.5, 1.25, 2.0]

print(numbers)
print(names)
print(flags)
print(ratios)
```

Output:

```text
[3, 1, 4, 1, 5]
['ada', 'grace', 'linus']
[true, false, true]
[0.5, 1.25, 2.0]
```

Printing a list shows its items in brackets, with strings in quotes. All items have to have the *same* type.
The compiler reports the first one that does not fit:

```text
xs = [1, 2, "three"]
```

The compiler stops with:

```text
example.seto: error: line 1: list items must all have one type: found str after i64
     1 | xs = [1, 2, "three"]
       | ^^^^^^^^^^^^^^^^^^^^
```

Nothing is converted behind your back, so a list of floats must be written with floats. `[1.0, 2.5, 3.0]` is a
`list[f64]`, while `[1, 2.5]` is an error.

An empty list has no items to take a type from, so you say what it will hold:

```seto
scores: list[i64] = []
scores.append(10)
scores.append(20)
print(scores)
```

Output:

```text
[10, 20]
```

Without the annotation, the compiler explains what to add:

```text
xs = []
```

The compiler stops with:

```text
example.seto: error: line 1: cannot tell what an empty list holds; write e.g. xs: list[int] = []
     1 | xs = []
       | ^^^^^^^
```

### Reading items

An item is read with its index in square brackets. Indexes start at 0, and negative indexes count from the
end, so `-1` is the last item:

```seto
letters = ["a", "b", "c", "d"]
print(letters[0])
print(letters[3])
print(letters[-1])
print(letters[-2])
print(len(letters))
```

Output:

```text
a
d
d
c
4
```

`len` gives the number of items. An index outside the list is not a compile error, because the compiler cannot
know the length in general. It stops the program with a message that names the line:

```text
xs = [1, 2, 3]
print(xs[3])
```

Running it prints:

```text
seto: line 2: list index out of range
[exit status 1]
```

### Changing a list

Assigning to an index replaces an item; `append` adds one at the end; `pop` removes the last item and gives it
back:

```seto
xs = [10, 20, 30]
xs[0] = 11
xs[-1] += 5
xs.append(40)
print(xs)

last = xs.pop()
print(last)
print(xs)
```

Output:

```text
[11, 20, 35, 40]
40
[11, 20, 35]
```

Popping from an empty list, like reading past the end, stops the program (`pop from empty list`).

The item type is fixed once the list exists. Appending something else is a compile error:

```text
xs: list[i64] = []
xs.append("a")
```

The compiler stops with:

```text
example.seto: error: line 2: this list holds i64, cannot append str
     2 | xs.append("a")
       | ^^^^^^^^^^^^^^
```

Lists also have `insert`, `remove`, `extend`, `reverse`, `sort`, `index`, `count` and `clear`, which are
described in [List Methods](ch09-02-lists.md). `sorted(xs)` returns a sorted copy and leaves `xs` alone, and
`sum`, `min` and `max` work on lists of numbers:

```seto
xs = [3, 1, 2]
print(sorted(xs))
print(xs)
print(sum(xs))
print(min(xs))
print(max(xs))
```

Output:

```text
[1, 2, 3]
[3, 1, 2]
6
1
3
```

### Slices and concatenation

A *slice* `xs[start:end]` is a new list with the items from `start` up to, but not including, `end`. Either
bound may be left out, and negative bounds count from the end. Bounds that run past the list give an empty or
shorter result instead of an error:

```seto
xs = [10, 20, 30, 40, 50]
print(xs[1:3])
print(xs[:2])
print(xs[3:])
print(xs[-2:])
print(xs[1:-1])
print(xs[10:])
```

Output:

```text
[20, 30]
[10, 20]
[40, 50]
[40, 50]
[20, 30, 40]
[]
```

The same syntax slices strings, which is useful for taking a piece of some text:

```seto
text = "hello world"
print(text[0:5])
print(text[6:])
```

Output:

```text
hello
world
```

`+` joins two lists into a new one, and `+=` appends the items of another list to an existing one:

```seto
a = [1, 2]
b = a + [3]
print(a)
print(b)

a += [4, 5]
print(a)
```

Output:

```text
[1, 2]
[1, 2, 3]
[1, 2, 4, 5]
```

### Searching and comparing

`in` asks whether an item is in the list. `==` and `!=` compare whole lists: they are equal when they have the
same length and equal items in the same order:

```seto
primes = [2, 3, 5, 7]
print(5 in primes)
print(6 in primes)
print(6 not in primes)
print([1, 2] == [1, 2])
print([1, 2] == [1, 2, 4])
print(["a", "b"] == ["a", "b"])
```

Output:

```text
true
false
true
true
false
true
```

### Looping over a list

`for` visits each item in turn; the loop borrows the list, so the list is intact afterwards:

```seto
total = 0
for x in [10, 20, 30]:
    total += x
print(total)

words = ["alpha", "beta"]
for w in words:
    print(w.upper())
print(words)
```

Output:

```text
60
ALPHA
BETA
['alpha', 'beta']
```

### Lists of lists

An item may itself be a list, which gives a table or grid. The rows can have different lengths:

```seto
grid = [[1, 2, 3], [4, 5, 6]]
print(grid[1][2])
grid[0][1] = 20
print(grid)

for row in grid:
    total = 0
    for value in row:
        total += value
    print(total)

ragged: list[list[i64]] = []
ragged.append([])
ragged[0].append(7)
ragged.append([1, 2])
print(ragged)
```

Output:

```text
6
[[1, 20, 3], [4, 5, 6]]
24
15
[[7], [1, 2]]
```

### Lists and ownership

A list owns its items, and the list itself has one owner. Assigning a list to a second name *moves* it. The
first name can no longer be used, which is what keeps the compiler able to free the list exactly once:

```text
xs = [1, 2, 3]
ys = xs
print(xs)
```

The compiler stops with:

```text
example.seto: error: line 3: use of moved value 'xs' (moved at line 2)
     3 | print(xs)
       | ^^^^^^^^^
```

When you want two lists, make the copy explicit with `.clone()`:

```seto
a = [1, 2]
b = a.clone()
b.append(3)
print(a)
print(b)
```

Output:

```text
[1, 2]
[1, 2, 3]
```

Items that are numbers or booleans are copied out of a list when you read them. Items that are strings or other
lists have their own single owner, so reading one into a new variable would take it away from the list. The
compiler does not allow that, and tells you what to do instead:

```text
words = ["a", "b"]
first = words[0]
```

The compiler stops with:

```text
example.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 | first = words[0]
       | ^^^^^^^^^^^^^^^^
```

Clone the item (`first = words[0].clone()`), or just use it where it is, as in `len(words[0])` or
`print(words[0])`:

```seto
words = ["alpha", "beta"]
first = words[0].clone()
print(first)
print(len(words[0]))
print(words)
```

Output:

```text
alpha
5
['alpha', 'beta']
```

## Dictionaries

### Creating a dictionary

A dictionary maps *keys* to *values*. Its type is `dict[K, V]`, and it is written with braces and
`key: value` pairs:

```seto
ages = {"ann": 31, "bob": 25, "cy": 40}
print(ages)
print(len(ages))
```

Output:

```text
{'ann': 31, 'bob': 25, 'cy': 40}
3
```

Keys may be integers, booleans or strings, and all keys have the same type; all values also share one type. A
dictionary remembers the order in which keys were first added, and printing or looping follows that order.

An empty dictionary needs its type spelled out, for the same reason as an empty list:

```seto
counts: dict[str, i64] = {}
counts["apples"] = 3
counts["pears"] = 5
print(counts)
```

Output:

```text
{'apples': 3, 'pears': 5}
```

Keys cannot be floats or lists, and the compiler says so:

```text
d = {1.5: "x"}
```

The compiler stops with:

```text
example.seto: error: line 1: dict keys must be integers, bools or strings, not f64
     1 | d = {1.5: "x"}
       | ^^^^^^^^^^^^^^
```

### Looking things up

Square brackets look a value up by key, and assignment through the same brackets adds a new entry or replaces an
existing one. `+=` and the other operators work on an entry too:

```seto
stock = {"nuts": 10, "bolts": 25}
print(stock["nuts"])

stock["nuts"] = 12
stock["screws"] = 40
stock["bolts"] += 5
print(stock)
```

Output:

```text
10
{'nuts': 12, 'bolts': 30, 'screws': 40}
```

`in` tests whether a key exists, and `len` counts the entries:

```seto
stock = {"nuts": 10}
print("nuts" in stock)
print("washers" in stock)
print("washers" not in stock)
print(len(stock))
```

Output:

```text
true
false
true
1
```

Asking for a key that is not there stops the program, naming the key:

```text
d = {"a": 1}
print(d["zzz"])
```

Running it prints:

```text
seto: line 2: key not found: 'zzz'
[exit status 1]
```

When a missing key is a normal possibility, use `get`. It returns an `Option`, which is either `Some(value)` or
`Nothing`, and `unwrap_or` supplies a fallback. `Option` is covered in [its own page](ch06-02-option.md):

```seto
d = {"a": 1}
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

### Removing entries

`pop` removes an entry and returns its value as an `Option`; `clear` empties the dictionary:

```seto
d = {"a": 1, "b": 2, "c": 3}
print(d.pop("a"))
print(d)
d.clear()
print(d)
```

Output:

```text
Option[i64].Some(1)
{'b': 2, 'c': 3}
{}
```

### Looping

A `for` loop over a dictionary visits the keys. `keys()` and `values()` give lists, and `items()` gives each key
with its value, which is the usual way to walk over everything:

```seto
ages = {"ann": 31, "bob": 25, "cy": 40}

for name in ages:
    print(name)
for name, age in ages.items():
    print(name + " is " + str(age))
print(ages.keys())
print(ages.values())
```

Output:

```text
ann
bob
cy
ann is 31
bob is 25
cy is 40
['ann', 'bob', 'cy']
[31, 25, 40]
```

A classic use is counting. Here, the number of times each word occurs:

```seto
counts: dict[str, i64] = {}
for word in "the cat and the hat and the bat".split():
    if word in counts:
        counts[word] += 1
    else:
        counts[word] = 1
print(counts)
```

Output:

```text
{'the': 3, 'cat': 1, 'and': 2, 'hat': 1, 'bat': 1}
```

### Dictionaries of lists

Values may be any type, including lists and other collections, and they can be changed in place through the
dictionary:

```seto
scores = {"ada": [90, 85], "bob": [70]}
scores["ada"].append(100)
print(scores)
print(len(scores["ada"]))
```

Output:

```text
{'ada': [90, 85, 100], 'bob': [70]}
3
```

### Copies and ownership

A dictionary has a single owner, like a list. Assigning it elsewhere moves it, and `.copy()` makes an
independent duplicate:

```seto
d = {"a": 1}
e = d.copy()
e["b"] = 2
print(len(d))
print(len(e))
print(d == e)
print(d == d.copy())
```

Output:

```text
1
2
false
true
```

Dictionaries with heap values, such as strings or lists, can only be read in place: `d["k"]` can be printed,
measured or compared, but a string or list value cannot be moved out of a dictionary into a variable. Use
`.clone()` on the value to get one.

## Check your understanding

Represent the same data once as a list and once as a dictionary. Try to retrieve an item by
position and then by a stable name. Choose the representation that matches the lookup the
program needs.

## Summary

* A list is `list[T]`: ordered, items all of one type. Read with `xs[i]` (negative from the end), change
  with `xs[i] = v`, `append` and `pop`, slice with `xs[a:b]`, join with `+`, and test with `in` and `==`.
* An empty list or dictionary needs a type annotation: `xs: list[i64] = []`.
* Reading outside a list, or a missing dictionary key, stops the program with a message that names the line or
  key. `d.get(k)` returns an `Option` instead.
* A dictionary is `dict[K, V]` with integer, boolean or string keys. It keeps insertion order, and `for` over it
  visits the keys; `items()` gives keys with values.
* Collections own their items. Assigning a collection moves it, `.clone()` or `.copy()` duplicates it, and heap
  items cannot be moved out of a list or dictionary by plain assignment.
