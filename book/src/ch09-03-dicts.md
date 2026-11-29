# Dictionaries

A `dict[K, V]` maps **keys** of type `K` to **values** of type `V`. It remembers the order in which keys
were first inserted, looks keys up quickly, and owns both its keys and its values. This page is the full
reference. An introduction is in [Lists and Dictionaries](ch02-10-lists-and-dicts.md).

## Creating a dictionary

A dictionary literal lists `key: value` pairs in braces. Keys must be integers, bools or strings; values
can be anything, including lists and other dictionaries. As with lists, an **empty** dictionary needs a type
annotation so the compiler knows what it will hold:

```seto
ages = {"ann": 31, "bob": 25, "cy": 40}
print(ages)
print(len(ages))

squares = {1: 1, 2: 4, 3: 9}
print(squares)

flags = {True: "yes", False: "no"}
print(flags[True])

scores: dict[str, i64] = {}
print(scores)
print(len(scores))
```

Output:

```text
{'ann': 31, 'bob': 25, 'cy': 40}
3
{1: 1, 2: 4, 3: 9}
yes
{}
0
```

```text
cache = {}
```

The compiler stops with:

```text
main.seto: error: line 1: cannot tell the types of an empty dict; write e.g. d: dict[str, i64] = {}
     1 | cache = {}
       | ^^^^^^^^^^
```

A float or a tuple cannot be a key:

```text
bad = {1.5: "x"}
```

The compiler stops with:

```text
main.seto: error: line 1: dict keys must be integers, bools or strings, not f64
     1 | bad = {1.5: "x"}
       | ^^^^^^^^^^^^^^^^
```

If a key appears twice in a literal, the last value wins and the key keeps its first position.

## Reading values

`d[key]` gives the value stored under `key`. If the key is missing, the program stops with a message that
names the key, because there is no value to return:

```seto
ages = {"ann": 31, "bob": 25}
print(ages["bob"])
print("ann" in ages, "zed" in ages, "zed" not in ages)
```

Output:

```text
25
true false true
```

```text
ages = {"ann": 31}
print(ages["zed"])
```

The program stops with exit status 1 and:

```text
seto: line 2: key not found: 'zed'
```

When a key might be absent, ask first with `in`, or use `get`, which never stops the program:

* `d.get(key)` returns an `Option`: `Some(value)` when the key exists, `Nothing` when it does not.
* `d.get(key, default)` returns the value, or `default` when the key is missing.

```seto
ages = {"ann": 31, "bob": 25}

print(ages.get("ann"))
print(ages.get("zed"))
print(ages.get("zed", 0))
print(ages.get("ann", 0))

match ages.get("bob"):
    case Some(age):
        print("bob is " + str(age))
    case None:
        print("no bob")

print(ages.get("zed").unwrap_or(-1))
```

Output:

```text
Option[i64].Some(31)
Option[i64].Nothing
0
31
bob is 25
-1
```

## Adding, changing and removing

Assigning to `d[key]` inserts the key if it is new and replaces the value if it exists. Compound
assignments such as `+=` change a value that is already there (and stop the program if the key is missing,
like a read):

```seto
ages = {"ann": 31}
ages["bob"] = 25
ages["ann"] = 32
ages["ann"] += 1
print(ages)
```

Output:

```text
{'ann': 33, 'bob': 25}
```

```text
counts = {"a": 1}
counts["b"] += 1
```

The program stops with exit status 1 and:

```text
seto: line 2: key not found: 'b'
```

`pop(key)` removes a key and returns its value as an `Option` (`Nothing` if the key was not there).
`update(other)` copies every pair of another dictionary of the same type into this one, replacing values
of keys that already exist. `clear()` removes everything. `copy()` (or `clone()`) makes an independent
dictionary:

```seto
d = {"a": 1, "b": 2, "c": 3}
print(d.pop("b"))
print(d.pop("zzz"))
print(d)

d.update({"c": 30, "e": 5})
print(d)

backup = d.copy()
d.clear()
print(len(d), len(backup))
```

Output:

```text
Option[i64].Some(2)
Option[i64].Nothing
{'a': 1, 'c': 3}
{'a': 1, 'c': 30, 'e': 5}
0 3
```

## Order

A dictionary iterates in **insertion order**: keys come out in the order they were first added. Replacing
a value keeps the key's place. Removing a key and adding it again puts it at the end:

```seto
d = {"a": 1, "b": 2, "c": 3}
d["a"] = 100
print(d)
d.pop("a")
d["a"] = 9
print(d)
```

Output:

```text
{'a': 100, 'b': 2, 'c': 3}
{'b': 2, 'c': 3, 'a': 9}
```

## Looping

A plain `for` loop over a dictionary visits the **keys**. `d.items()` gives each key and value together;
it can only be used as the sequence of a `for` loop. `d.keys()` and `d.values()` each return a new list:

```seto
ages = {"ann": 31, "bob": 25, "cy": 40}

for name in ages:
    print(name, ages[name])

for name, age in ages.items():
    print(name + " is " + str(age))

print(ages.keys())
print(ages.values())
print(sum(ages.values()))
print(sorted(ages.keys()))
```

Output:

```text
ann 31
bob 25
cy 40
ann is 31
bob is 25
cy is 40
['ann', 'bob', 'cy']
[31, 25, 40]
96
['ann', 'bob', 'cy']
```

`items()` anywhere else is a compile error:

```text
d = {"a": 1}
print(d.items())
```

The compiler stops with:

```text
main.seto: error: line 2: items() is only for loops: for k, v in d.items():
     2 | print(d.items())
       | ^^^^^^^^^^^^^^^^
```

Because `keys()` and `values()` return ordinary lists, you can sort them. This is the way to visit a
dictionary in key order:

```seto
stock = {"pear": 4, "apple": 10, "fig": 7}
names = stock.keys()
names.sort()
for name in names:
    print(name, stock[name])
```

Output:

```text
apple 10
fig 7
pear 4
```

## Comparing and printing

`==` and `!=` compare two dictionaries of the same type: they are equal when they hold the same pairs, in
any order. `print(d)` shows a dictionary in braces, and `str(d)` gives the same text. Note that `print`
accepts a dictionary only as its single argument. To combine one with other values, convert it with
`str(d)`:

```seto
a = {"x": 1, "y": 2}
b = {"y": 2, "x": 1}
print(a == b, a != {"x": 1})
print("dictionary: " + str(a))
```

Output:

```text
true true
dictionary: {'x': 1, 'y': 2}
```

## Values you own

A dictionary owns its values, so reading a string, list or dictionary value gives a *borrowed* value that
cannot be moved out. Clone it, or `pop` it, when you need your own. Numbers are copied freely:

```seto
words = {"greeting": "hello"}
mine = words["greeting"].clone()
print(mine)

total = {"a": 1}
x = total["a"]
x += 1
print(x, total["a"])
```

Output:

```text
hello
2 1
```

```text
words = {"greeting": "hello"}
mine = words["greeting"]
print(mine)
```

The compiler stops with:

```text
main.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 | mine = words["greeting"]
       | ^^^^^^^^^^^^^^^^^^^^^^^^
```

A value that is a list can be changed in place through the dictionary:

```seto
groups: dict[str, list[i64]] = {}
groups["even"] = []
groups["odd"] = []
for n in range(6):
    if n % 2 == 0:
        groups["even"].append(n)
    else:
        groups["odd"].append(n)
print(groups)
```

Output:

```text
{'even': [0, 2, 4], 'odd': [1, 3, 5]}
```

## Example: counting words

The pattern `d[key] = d.get(key, 0) + 1` counts things without ever checking whether the key exists:

```seto
text = "the cat and the hat and the bat"
counts: dict[str, i64] = {}
for word in text.split():
    counts[word] = counts.get(word, 0) + 1
print(counts)

best = ""
most = 0
for word in counts:
    if counts[word] > most:
        most = counts[word]
        best = word.clone()
print(best + " appears " + str(most) + " times")
```

Output:

```text
{'the': 3, 'cat': 1, 'and': 2, 'hat': 1, 'bat': 1}
the appears 3 times
```

A function that changes a dictionary takes it as `mut[dict[K, V]]`; one that only reads takes `ref[...]`:

```seto
def bump(d: mut[dict[str, i64]], key: ref[str]):
    d[key] = d.get(key, 0) + 1

def show(d: ref[dict[str, i64]]):
    for k, v in d.items():
        print(k + ": " + str(v))

hits: dict[str, i64] = {}
bump(hits, "home")
bump(hits, "home")
bump(hits, "about")
show(hits)
```

Output:

```text
home: 2
about: 1
```

## Summary

* `dict[K, V]` has integer, bool or string keys and any values; an empty one needs an annotation.
* `d[k]` reads (and stops the program if the key is missing), `d[k] = v` inserts or replaces, and
  `k in d` tests.
* `get(k)` returns an `Option`, `get(k, default)` a value; `pop(k)` returns an `Option`; `update`, `clear`
  and `copy` do what they say.
* Iteration is in insertion order: `for k in d`, `for k, v in d.items()`, and the lists `d.keys()` and
  `d.values()`.
* A dictionary owns its values: clone a string or list value to keep it.
