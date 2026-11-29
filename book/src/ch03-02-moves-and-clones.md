# Moves and Clones

Imagine you sort a set of scores for display and still need their arrival order later. An
independent copy gives you both orders. If the receiver is the only part of the program that
will need the scores afterward, handing over the original avoids a copy.

The previous page showed how to *lend* a value. This page is about the other two things you can do with one:
*hand it over* (a move) and *duplicate it* (a clone). Between them they cover every way a value gets from one
owner to another.

## What a move does

Assigning an owned value to a new variable moves it. Nothing is copied: the new variable takes over the handle,
and the old variable is marked as empty:

```seto
a = [1, 2, 3]
b = a
print(b)
```

Output:

```text
[1, 2, 3]
```

```text
   before  b = a                           after  b = a

   a -------> [1, 2, 3]                    a - x (moved: unusable)
                                           b -------> [1, 2, 3]
```

The block `[1, 2, 3]` is not touched. A move costs the same whether the list has three items or three million. The
old name is not just unused, it is *forbidden*: the compiler tracks where each variable was moved, and any later
use is an error that names the line where the move happened:

```text
a = [1, 2, 3]
b = a
print(a)
```

The compiler stops with:

```text
example.seto: error: line 3: use of moved value 'a' (moved at line 2)
     3 | print(a)
       | ^^^^^^^^
```

If it were allowed, `a` and `b` would both own the block, and both would free it at the end of their scope. The
single-owner rule is what rules that out.

### The places where a move happens

To read the error above, start at the line the compiler points to, then go back to the earlier
line it names. The earlier assignment handed the list to `b`. If this line only needs to print
the list, `b` is the name that can do it now.

A move happens whenever an owned value is *used by value*. Assignment is the most visible case, but the list is
longer:

| Code | What moves |
|---|---|
| `b = a` | `a` into `b` |
| `f(a)` with a plain `T` parameter | `a` into the function |
| `return a` | `a` out to the caller |
| `items.append(a)` | `a` into the list |
| `Account(owner, 0)` | `owner` into the new object's field |
| `lambda: len(a)` | `a` into the closure |
| `channel.send(a)` | `a` to the receiving thread |
| `spawn(work, a)` | `a` into the new thread |

The rule is the same in each row: after the line, the variable is spent. Look at a few of them in action. Passing
a value to a function:

```seto
def consume(xs: list[i64]) -> i64:
    return len(xs)

a = [1, 2, 3]
print(consume(a))
```

Output:

```text
3
```

```text
def consume(xs: list[i64]) -> i64:
    return len(xs)

a = [1, 2, 3]
print(consume(a))
print(len(a))
```

The compiler stops with:

```text
example.seto: error: line 6: use of moved value 'a' (moved at line 5)
     6 | print(len(a))
       | ^^^^^^^^^^^^^
```

Putting a value into a list:

```seto
names: list[str] = []
name = "ada"
names.append(name)
print(names)
```

Output:

```text
['ada']
```

```text
names: list[str] = []
name = "ada"
names.append(name)
print(name)
```

The compiler stops with:

```text
example.seto: error: line 4: use of moved value 'name' (moved at line 3)
     4 | print(name)
       | ^^^^^^^^^^^
```

Each of these is the same error with a different cause, and each tells you the line where ownership left.

### Numbers are never moved

Only owned values move. Integers, floats and booleans are copied, so using one never uses it up:

```seto
x = 5
y = x
y += 1
print(x)
print(y)

def double(n: i64) -> i64:
    return n * 2

print(double(x))
print(double(x))
```

Output:

```text
5
6
10
10
```

### Moving and reassigning

A moved variable can be given a new value. The assignment makes it usable again, and the value it held before is
simply gone (it moved earlier, so there is nothing to drop):

```seto
x = "a" + "b"
y = x
x = "c" + "d"
print(x)
print(y)
```

Output:

```text
cd
ab
```

`y` took the first string and `x` was empty; assigning `"cd"` gave `x` a new value. Now both names are valid, with
different values.

## Ownership travels with the value

When a value is moved into a container or an object, the container becomes its owner. The value is then dropped
when the container is. Taking a value *out* of a container hands ownership back:

```seto
items = ["a", "b", "c"]
holder: list[list[str]] = []
holder.append(items)
print(holder)

last = holder.pop()
print(last)
print(len(holder))
```

Output:

```text
[['a', 'b', 'c']]
['a', 'b', 'c']
0
```

`items` moved into `holder`, and `pop` moved it out again into `last`. At no point did two names own the same
list.

Functions pass ownership along the same way. A function can take a value, change it and give it back; the caller
assigns the result to the same name:

```seto
def add_four(xs: list[i64]) -> list[i64]:
    xs.append(4)
    return xs

a = [1, 2, 3]
a = add_four(a)
print(a)
```

Output:

```text
[1, 2, 3, 4]
```

This is exactly what a `mut[...]` parameter does without the extra assignment. Prefer the borrow in most code;
the by-value form is useful when the function really transforms the value into something else.

## You cannot move out of a borrow

You can only move something you own. A borrowed parameter, the item of a list, a field of an object and the
loop variable of a `for` all *look* at a value that belongs to someone else, so none of them can be moved
from:

```text
def first(xs: ref[list[str]]) -> str:
    return xs[0]
```

The compiler stops with:

```text
example.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 |     return xs[0]
       |     ^^^^^^^^^^^^
```

```text
class Person:
    def __init__(self, name: str):
        self.name = name

p = Person("ada")
s = p.name
```

The compiler stops with:

```text
example.seto: error: line 6: cannot move a borrowed str value out of its owner; use .clone() to copy it
     6 | s = p.name
       | ^^^^^^^^^^
```

```text
names = ["a", "b"]
for n in names:
    keep = n
```

The compiler stops with:

```text
example.seto: error: line 3: cannot move a borrowed str value out of its owner; use .clone() to copy it
     3 |     keep = n
       |     ^^^^^^^^
```

The message is the same each time, and so is the fix: `.clone()` makes an independent copy that you own. This is
the one place where Seto asks you to write something extra, so that the cost of a copy is always visible:

```seto
class Person:
    def __init__(self, name: str):
        self.name = name

def first(xs: ref[list[str]]) -> str:
    return xs[0].clone()

p = Person("ada")
s = p.name.clone()
print(s)

names = ["a", "b"]
copies: list[str] = []
for n in names:
    copies.append(n.clone())
print(copies)
print(first(names))
```

Output:

```text
ada
['a', 'b']
a
```

The reason moving out is refused is the same as before: the list still thinks it owns `xs[0]`. If you took it
away, the list would be left with a handle to a value somebody else owns, and the list would free it a second
time when it was dropped.

## Clones

`.clone()` makes a *deep* copy: a new block with the same contents, owned by whoever receives it. The two values
are completely independent afterwards:

```seto
original = ["x", "y"]
copy = original.clone()
copy.append("z")
copy[0] = "changed"
print(original)
print(copy)
```

Output:

```text
['x', 'y']
['changed', 'y', 'z']
```

```text
   original -------> ['x', 'y']
   copy     -------> ['changed', 'y', 'z']      (a separate block, and separate strings inside)
```

*Deep* means that everything inside is copied too. A list of lists is cloned all the way down, and so is an
object with a list field:

```seto
nested = [["a"], ["b"]]
copy = nested.clone()
copy[0].append("z")
print(nested)
print(copy)

class Profile:
    def __init__(self, name: str, tags: list[str]):
        self.name = name
        self.tags = tags

p = Profile("ada", ["x"])
q = p.clone()
q.tags.append("y")
print(p.tags)
print(q.tags)
```

Output:

```text
[['a'], ['b']]
[['a', 'z'], ['b']]
['x']
['x', 'y']
```

Clones are the way to keep the original and also give something away:

```seto
def consume(xs: list[i64]) -> i64:
    return len(xs)

data = [1, 2, 3]
print(consume(data.clone()))
print(data)
```

Output:

```text
3
[1, 2, 3]
```

A clone costs time proportional to the size of the value, so a clone inside a hot loop is something to notice. That
is the point of making it explicit: every copy of a heap value in a Seto program is spelled `.clone()` (or
`.copy()` for a dictionary), and you can search for them.

Strings, lists, tuples, objects and `Option` values can all be cloned, and a dictionary is duplicated with
`.copy()`.

## Moving explicitly

A variable can be moved without naming a function: `move(x)` evaluates to the value of `x` and spends the
variable. It is rarely needed, because the other forms already move, but it is the way to say "use this variable
up" where a plain name would only borrow or copy it. Unpacking a tuple stored in a variable is the usual case:
a plain name clones the heap parts so the variable stays whole, while `move` takes the parts without copying:

```seto
t = ("a", "b")
x, y = move(t)
print(x, y)
```

Output:

```text
a b
```

After `move(t)` the name `t` is spent like any other moved variable:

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

## Swapping and replacing

A tuple assignment moves both values in one step, so swapping owned values needs no temporary:

```seto
left = "left" + "!"
right = "right" + "!"
left, right = right, left
print(left)
print(right)
```

Output:

```text
right!
left!
```

Assigning to a variable that already owns something drops the old value at that moment. This is not a move, it is
the end of the old value's life:

```seto
class Note:
    def __init__(self, text: str):
        self.text = text

    def __del__(self):
        print("dropped " + self.text)

n = Note("first")
print("made first")
n = Note("second")
print("made second")
```

Output:

```text
made first
dropped first
made second
dropped second
```

The first note is dropped as soon as the variable is given a new value. Dropping is the subject of the
[next page](ch03-03-scopes-and-drops.md).

## Clone, move or borrow?

| You want to... | Use |
|---|---|
| let a function look at a value and keep using it afterwards | a `ref[T]` parameter |
| let a function change a value in place | a `mut[T]` parameter |
| hand the value to a structure, thread or closure for good | pass it by value (a move) |
| keep the value *and* give something away | `.clone()` the thing you give |
| get a value out of a list, field or borrowed parameter | `.clone()` it |

When the compiler says a value was moved, ask whether the *use* that moved it needed ownership. Often a
function should take `ref[T]` instead, and then the original is never lost.

## Check your understanding

For each use of an owned value, ask whether the caller needs the value again and whether the
receiver needs to keep it. Use those answers to choose a borrow, a move or an explicit clone.

## Summary

* A move transfers ownership without copying; the old variable is spent, and using it is a compile error that
  names the line of the move.
* Assignment, by-value arguments, `return`, `append`, constructors, closures, `send` and `spawn` all move.
  Numbers and booleans are copied instead.
* A moved variable may be assigned a new value and used again.
* A value cannot be moved out of a borrow, a list item, a field or a loop variable. `.clone()` gives you a copy
  you own.
* `.clone()` is a deep, independent copy and always explicit; `move(x)` is the explicit form of a move.
