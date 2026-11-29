# References and Borrowing

If you see a move error right after a function call, open the function signature. The calling
line may look the same whether the parameter takes the value or borrows it. The parameter type
tells you what happened to the original name.

If passing a value to a function always moved it, even the simplest helper would be painful to use. Imagine a
function that only wants to count the items of a list:

```seto
def count(xs: list[i64]) -> i64:
    return len(xs)

data = [1, 2, 3]
print(count(data))
```

Output:

```text
3
```

That compiles, but `data` has moved into `count` and is gone. Using it afterwards fails:

```text
def count(xs: list[i64]) -> i64:
    return len(xs)

data = [1, 2, 3]
print(count(data))
print(data)
```

The compiler stops with:

```text
example.seto: error: line 6: use of moved value 'data' (moved at line 5)
     6 | print(data)
       | ^^^^^^^^^^^
```

One way out is to return the list so that the caller gets it back, as in `data = consume_and_return(data)`. That
works, but it is clumsy, and it is not what you mean. You do not want to *give* the list away, you want to
*lend* it. In Seto that is called a **borrow**, and a parameter declares that it borrows with `ref[...]` or
`mut[...]`.

## Shared borrows: ref[T]

A parameter of type `ref[T]` borrows a value for reading. The caller keeps ownership; the function can look at
the value but cannot take it, change it or keep it:

```seto
def count(xs: ref[list[i64]]) -> i64:
    return len(xs)

data = [1, 2, 3]
print(count(data))
print(count(data))
print(data)
```

Output:

```text
3
3
[1, 2, 3]
```

At the call there is nothing special to write: you pass `data` as before, and the parameter type decides whether
that is a move or a borrow. After the call, `data` is intact.

```text
   caller                                  callee
   data ---------------> [1, 2, 3] <------- xs   (ref: a loan, valid for the call)
   (still the owner)                             (cannot free it, change it or keep it)
```

Any number of shared borrows of the same value can exist at once. Two parameters can borrow the very same list:

```seto
def combined(a: ref[list[i64]], b: ref[list[i64]]) -> i64:
    return len(a) + len(b)

xs = [1, 2]
print(combined(xs, xs))
```

Output:

```text
4
```

You can also borrow a temporary, such as a literal or the result of another call. It lives until the end of the
statement:

```seto
def total(xs: ref[list[i64]]) -> i64:
    t = 0
    for x in xs:
        t += x
    return t

def squares(n: i64) -> list[i64]:
    out: list[i64] = []
    for i in range(n):
        out.append(i * i)
    return out

print(total([1, 2, 3]))
print(total(squares(5)))
```

Output:

```text
6
30
```

Strings, dictionaries, objects and tuples are borrowed the same way. Even a *part* of a value can be lent: a field
of an object or an item of a list.

```seto
def show(s: ref[str]) -> i64:
    return len(s)

class Person:
    def __init__(self, name: str, tags: list[str]):
        self.name = name
        self.tags = tags

p = Person("ada", ["x", "yy"])
print(show(p.name))
print(show(p.tags[1]))
print(p.name)
print(p.tags)
```

Output:

```text
3
2
ada
['x', 'yy']
```

### What a shared borrow cannot do

A `ref` parameter is read-only, and the compiler enforces three things.

**It cannot be changed.** Changing the list would affect the owner's data, which the caller did not allow:

```text
def add_one(xs: ref[list[i64]]):
    xs.append(1)

add_one([1])
```

The compiler stops with:

```text
example.seto: error: line 2: cannot change 'xs': it is a shared borrow (declare the parameter as mut[...])
     2 |     xs.append(1)
       |     ^^^^^^^^^^^^
```

**It cannot be reassigned.** The name stands for the borrowed value for the whole call:

```text
def reset(s: ref[str]):
    s = "other"

reset("a")
```

The compiler stops with:

```text
example.seto: error: line 2: cannot assign to 's': it is a borrowed parameter or loop variable
     2 |     s = "other"
       |     ^^^^^^^^^^^
```

**It cannot be moved out.** Moving would leave the owner with nothing. Since you are not the owner, you may not
hand the value on to anyone else, store it, or return it:

```text
def keep(xs: ref[list[i64]]) -> list[i64]:
    return xs
```

The compiler stops with:

```text
example.seto: error: line 2: cannot move a borrowed list[i64] value out of its owner; use .clone() to copy it
     2 |     return xs
       |     ^^^^^^^^^
```

All three errors point at the same remedy when you really need your own copy: call `.clone()` and use the
clone, which you do own.

```seto
def keep(xs: ref[list[i64]]) -> list[i64]:
    return xs.clone()

def longest(a: ref[str], b: ref[str]) -> str:
    if len(a) >= len(b):
        return a.clone()
    return b.clone()

original = [1, 2, 3]
copy = keep(original)
copy.append(4)
print(original)
print(copy)

x = "apple"
y = "fig"
print(longest(x, y))
print(x)
print(y)
```

Output:

```text
[1, 2, 3]
[1, 2, 3, 4]
apple
apple
fig
```

## Mutable borrows: mut[T]

When a function has to *change* the caller's value, it borrows it with `mut[T]`. The function may then modify the
value in place, but still does not own it:

```seto
def add_item(xs: mut[list[i64]], item: i64):
    xs.append(item)
    xs[0] = 0

data = [1, 2, 3]
add_item(data, 99)
print(data)
add_item(data, 100)
print(data)
```

Output:

```text
[0, 2, 3, 99]
[0, 2, 3, 99, 100]
```

A `mut` borrow can change *what is inside* the value (append, assign to an index or a field, sort, clear...),
but it cannot replace the whole value. Replacing would free the caller's block and put a different one there,
which the borrowing rules do not allow:

```text
def replace(p: mut[list[i64]]):
    p = [1]

xs = [2]
replace(xs)
```

The compiler stops with:

```text
example.seto: error: line 2: cannot assign to 'p': it is a borrowed parameter or loop variable
     2 |     p = [1]
       |     ^^^^^^^
```

If a function should produce a new list, return it, and let the caller assign it:

```seto
def doubled(xs: ref[list[i64]]) -> list[i64]:
    out: list[i64] = []
    for x in xs:
        out.append(x * 2)
    return out

nums = [1, 2, 3]
nums = doubled(nums)
print(nums)
```

Output:

```text
[2, 4, 6]
```

### Borrowing numbers mutably

Numbers and booleans are copied into ordinary parameters, so a function cannot change the caller's number. To
let it do so, borrow the number with `mut`:

```seto
def bump(n: mut[i64]):
    n += 1

def swap(a: mut[i64], b: mut[i64]):
    t = a
    a = b
    b = t

x = 10
bump(x)
bump(x)
print(x)

p = 1
q = 2
swap(p, q)
print(p)
print(q)
```

Output:

```text
12
2
1
```

Here, unlike with lists, assigning to the parameter is allowed: for a number, `n += 1` *is* the change to the
caller's variable. The argument can be a variable, an item of a list or a field of an object:

```seto
def bump(n: mut[i64]):
    n += 1

class Counter:
    def __init__(self):
        self.hits = 0

xs = [1, 2]
c = Counter()
bump(xs[1])
bump(c.hits)
bump(c.hits)
print(xs)
print(c.hits)
```

Output:

```text
[1, 3]
2
```

A literal cannot be changed in place, so `bump(5)` is rejected, as is any call whose argument is not a variable or
an item of one. Reading a number through a `ref[i64]` is allowed but pointless; pass it by value.

## One writer or many readers

A shared borrow can be handed out many times at once. A mutable borrow is *exclusive*: while a function has a
`mut` borrow, nobody else may use the same value, for reading or for writing. If two parameters could reach the
same list and one of them changed it, the other would see the list change underneath it. That is the kind of
bug ownership exists to prevent.

The compiler enforces it at each call: if one variable is passed twice and either use is a move or a `mut`
borrow, the call is rejected.

```text
def f(a: mut[list[i64]], b: ref[list[i64]]):
    pass

xs = [1]
f(xs, xs)
```

The compiler stops with:

```text
example.seto: error: line 5: 'xs' is used twice in this call, and one use moves it or borrows it mutably
     5 | f(xs, xs)
       | ^^^^^^^^^
```

```text
def swap(a: mut[i64], b: mut[i64]):
    t = a
    a = b
    b = t

xs = [1, 2, 3]
swap(xs[0], xs[2])
```

The compiler stops with:

```text
example.seto: error: line 7: 'xs' is used twice in this call, and one use moves it or borrows it mutably
     7 | swap(xs[0], xs[2])
       | ^^^^^^^^^^^^^^^^^^
```

The second example shows that the check applies to parts of a value: two items of one list count as the same
variable. Reading the list while a `mut` borrow of it is active is no better:

```text
def push(a: mut[list[i64]], b: i64):
    a.append(b)

xs = [1]
push(xs, xs[0])
```

The compiler stops with:

```text
example.seto: error: line 5: 'xs' is used twice in this call, and one use moves it or borrows it mutably
     5 | push(xs, xs[0])
       | ^^^^^^^^^^^^^^^
```

The fix is to read what you need *before* the call: `first = xs[0]` and then `push(xs, first)`. Numbers are copied,
so `first` is independent of the list. Computing the argument from `len(xs)` has the same trouble in principle,
but because `len(xs)` only produces a number before the borrow starts, `push(xs, len(xs))` is accepted:

```seto
def push(a: mut[list[i64]], b: i64):
    a.append(b)

xs = [1]
push(xs, len(xs))
push(xs, len(xs))
print(xs)
```

Output:

```text
[1, 1, 2]
```

## Borrowing in methods

Methods follow the same rules. A plain `self` is a shared borrow of the object: the method can read the fields
but not change them. A method that changes the object declares `self: mut[ClassName]`:

```seto
class Counter:
    def __init__(self):
        self.n = 0

    def bump(self: mut[Counter]):
        self.n += 1

    def get(self) -> i64:
        return self.n

c = Counter()
c.bump()
c.bump()
print(c.get())
```

Output:

```text
2
```

Calling the methods needs no special syntax. Forgetting the `mut[...]` on a method that changes a field is
caught where the field is changed:

```text
class Counter:
    def __init__(self):
        self.n = 0

    def bump(self):
        self.n += 1

c = Counter()
c.bump()
```

The compiler stops with:

```text
example.seto: error: line 6: cannot change 'self': it is a shared borrow (declare the parameter as mut[...])
     6 |         self.n += 1
       |         ^^^^^^^^^^^
```

[Methods and self](ch04-02-methods.md) covers methods in full.

## Why a borrow cannot be stored

Borrows are valid for the duration of a call, and that is the only place they can exist. `ref[...]` and `mut[...]`
may only be the types of *parameters*. They cannot be the type of a return value, a variable, a list item or a
field:

```text
def first(s: str) -> ref[str]:
    return s
```

The compiler stops with:

```text
example.seto: error: line 1: ref[...] and mut[...] are only for parameters (a borrow cannot be stored or returned)
     1 | def first(s: str) -> ref[str]:
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

```text
xs: list[ref[str]] = []
```

The compiler stops with:

```text
example.seto: error: line 1: ref[...] and mut[...] are only for parameters (a borrow cannot be stored or returned)
     1 | xs: list[ref[str]] = []
       | ^^^^^^^^^^^^^^^^^^^^^^^
```

This restriction is what makes borrowing safe. A borrow that could be returned or stored might outlive the value it
points to, and then it would point at freed memory. By limiting borrows to the call, the compiler never has to
track how long one lives: it ends when the call returns, and by then the owner is still where it was.

The practical consequence is a rule of thumb. If you want to keep something that was lent to you, copy it with
`.clone()`. If a function wants to give back part of its input, return a clone of that part.

```seto
def first_long(names: ref[list[str]]) -> str:
    for n in names:
        if len(n) > 3:
            return n.clone()
    return "none"

people = ["bo", "ada", "grace", "linus"]
print(first_long(people))
print(people)
```

Output:

```text
grace
['bo', 'ada', 'grace', 'linus']
```

## Loops borrow too

A `for` loop borrows the collection it iterates over for the whole loop. That is why the loop variable is
read-only, and why the loop cannot change or move the collection while it runs. The details, and what to do
instead, are on the page [Ownership in Branches and Loops](ch03-04-ownership-in-control-flow.md).

## Choosing between value, ref and mut

Draft the signature with a real call site next to it. After the call, list what the caller
still needs to do with the argument. That usually makes the choice clearer than starting with
the function body alone.

| The function should... | Parameter type | The caller afterwards... |
|---|---|---|
| use up the value, keep it, or hand it on | `T` | has lost the value (moved) |
| only read the value | `ref[T]` | still owns it, unchanged |
| change the value in place | `mut[T]` | still owns it, with the changes |

Prefer `ref[T]` for parameters that are only read: it costs nothing, and the caller keeps its value. Use `mut[T]`
when the change to the caller's value is the whole point of the function. Take a plain `T` only when the
function really needs to own the value, because it stores it in a structure or returns it.

## Check your understanding

Change the counting function's parameter from an owned list to a shared borrow. Add a second
call with the same list and explain why it works after the signature changes.

## Summary

* A parameter of type `ref[T]` borrows a value for reading; `mut[T]` borrows it for changing in place. The
  caller keeps ownership, and the call looks exactly like an ordinary one.
* A `ref` parameter cannot be changed, reassigned or moved out; use `.clone()` for your own copy. A `mut`
  parameter can be changed but not replaced, except for numbers and booleans, which are assigned directly.
* Many `ref` borrows may coexist; a `mut` borrow is exclusive. Passing the same variable twice, with one
  use moving it or borrowing it mutably, is an error.
* Methods borrow `self` as `ref` by default, and as `mut` when declared `self: mut[ClassName]`.
* `ref[...]` and `mut[...]` are only for parameters. A borrow cannot be returned or stored, so it can never
  outlive the value it points to.
