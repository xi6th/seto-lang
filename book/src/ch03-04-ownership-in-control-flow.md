# Ownership in Branches and Loops

A move inside a branch matters to the code below it. Read the later line from each possible
path into it. If one path has already transferred the value, that path explains why the
compiler questions the later use.

Ownership rules are easy to follow in straight-line code: a value moves on one line and is gone on the next.
Real programs branch and loop, and then one line may or may not run, or may run many times. This page explains
how the compiler follows ownership through `if`, `while`, `for` and `match`, which programs it accepts, and
how to restructure the ones it rejects.

The compiler tracks, at every point in the program, the *state* of each variable: it either **owns** a value,
or it has been **moved from**. At a branch the states from each path are combined, and at the top of a loop
they are combined with the state at the end of the body. A variable may be used only when it owns a value on
*every* path that reaches the use.

## Branches

### A move in one branch

If one branch moves a variable and the other does not, then after the `if` the variable owns a value on only
*some* paths. The compiler cannot know which path ran, so it rejects any later use:

```text
def f(flag: bool):
    s = "p" + "q"
    if flag:
        t = s
    print(s)
```

The compiler stops with:

```text
example.seto: error: line 5: use of moved value 's' (moved at line 4)
     5 |     print(s)
       |     ^^^^^^^^
```

The error names the line where the move happened. The state after the `if` is "maybe moved", and a maybe-moved
variable counts as moved.

```text
   s owns "pq"
        |
        +-- if flag --> t = s          s moved
        |
        +-- (no else)                  s still owns
        |
   after the if:  s  ?  (moved on one path)  -->  error on use
```

### Branches that leave

A branch that ends in `return` does not continue to the code after the `if`. A move inside such a branch does not
affect the code that follows it:

```seto
def check(s: str) -> str:
    if len(s) > 3:
        return s
    return s + "!"

print(check("hi"))
print(check("hello"))
```

Output:

```text
hi!
hello
```

The first `return s` moves `s` out, but that path never reaches the second `return`, so `s` is still owned
there. The same shape works with an `else` branch that moves the variable and returns:

```seto
def pick(flag: bool) -> str:
    a = "a" + "1"
    b = "b" + "2"
    if flag:
        return a
    return b

print(pick(True))
print(pick(False))
```

Output:

```text
a1
b2
```

### Moving in every branch

When both branches move the variable, it is moved after the `if`, and is simply not used again:

```seto
def route(flag: bool):
    s = "p" + "q"
    if flag:
        first = s
        print("first: " + first)
    else:
        second = s
        print("second: " + second)
    print("done")

route(True)
route(False)
```

Output:

```text
first: pq
done
second: pq
done
```

Using `s` after the `if` would be an error, because it has been moved on both paths. If the variable is given a
new value on every path that moved it, it is usable again:

```seto
def f(flag: bool):
    s = "p" + "q"
    if flag:
        t = s
        s = "replaced"
        print(t)
    print(s)

f(True)
f(False)
```

Output:

```text
pq
replaced
pq
```

On the `True` path, `s` moves to `t` and is then reassigned. On the `False` path it was never moved. Either way, `s`
owns a value at the `print`.

### A branch that moves also changes when the drop happens

Because a value is dropped by whichever owner holds it at the end, a conditional move changes *where* the drop
occurs. The compiler arranges the cleanup so that the value is dropped exactly once, on each path:

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def eat(n: Noisy):
    print("eating " + n.name)

def maybe(flag: bool):
    n = Noisy("n")
    if flag:
        eat(n)
    print("end of maybe")

maybe(True)
print("--")
maybe(False)
```

Output:

```text
eating n
drop n
end of maybe
--
end of maybe
drop n
```

When `flag` is true, `eat` owns the object and drops it when `eat` returns, before `end of maybe`. When it is false,
`maybe` still owns it, and drops it when it returns. The object is dropped once, in the right place, either way.

The same applies to early returns: whatever the function still owns when it leaves is released.

```seto
class Noisy:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("drop " + self.name)

def pick(flag: bool) -> Noisy:
    a = Noisy("a")
    b = Noisy("b")
    if flag:
        return a
    return b

x = pick(True)
print("got " + x.name)
```

Output:

```text
drop b
got a
drop a
```

`a` is returned, so only `b` is dropped inside `pick`; `a` is dropped later, by `x`.

## Loops

### Moving a variable from outside the loop

A loop body runs again and again. A value that is moved on one pass is gone on the next, so a move of an outer
variable inside a loop is rejected, even on the first pass:

```text
s = "a" + "b"
for i in range(2):
    t = s
```

The compiler stops with:

```text
example.seto: error: line 3: use of moved value 's' (moved at line 3)
     3 |     t = s
       |     ^^^^^
```

The compiler reasons about the *second* pass: at the top of the loop, `s` owns a value on the first pass, but on
later passes it has been moved. Combined, it is "maybe moved", and the use is rejected. The same holds for `while`.
The compiler does not know how often a loop runs, so even a `while` loop that clearly runs once is refused:

```text
s = "x" + "y"
done = False
while not done:
    t = s
    done = True
```

The compiler stops with:

```text
example.seto: error: line 4: use of moved value 's' (moved at line 4)
     4 |     t = s
       |     ^^^^^
```

There are several honest ways to make a loop legal, depending on what you mean.

**Make a value per pass.** If each pass needs its own value, create it inside the loop. A variable created in the body
is a fresh variable on every pass, owned by that pass and dropped at its end:

```seto
log: list[str] = []
for i in range(3):
    line = "line " + str(i)
    log.append(line)
print(log)
```

Output:

```text
['line 0', 'line 1', 'line 2']
```

**Give the variable a new value before the next pass.** A loop is fine if every pass that moves the variable also
re-initialises it before the loop comes round again:

```seto
log: list[str] = []
line = "start"
for i in range(3):
    log.append(line)
    line = "line " + str(i)
print(log)
print(line)
```

Output:

```text
['start', 'line 0', 'line 1']
line 2
```

The move in `log.append(line)` is repaired by the assignment on the next line, so at the top of the loop `line`
always owns a value. The same idea builds up a string through several passes:

```seto
s = "seed"
for i in range(3):
    t = s
    s = t + str(i)
print(s)
```

Output:

```text
seed012
```

**Clone.** If each pass needs a copy of something from outside, say so:

```seto
log: list[str] = []
line = "start"
for i in range(3):
    log.append(line.clone())
print(log)
print(line)
```

Output:

```text
['start', 'start', 'start']
start
```

**Leave the loop right after the move.** A move that is followed straight away by `break` (or `return`) cannot be
followed by another pass, so the compiler accepts it:

```seto
s = "x" + "y"
out = "none"
while True:
    out = s
    break
print(out)
```

Output:

```text
xy
```

**Borrow instead.** Often the value should not be moved at all. A `ref[...]` parameter or a read of the value
(`len`, `print`, `+`) uses the value without taking it, and works in any number of passes:

```seto
prefix = "item-"
names = ["a", "b", "c"]
out: list[str] = []
for n in names:
    out.append(prefix + n)
print(out)
print(prefix)
```

Output:

```text
['item-a', 'item-b', 'item-c']
item-
```

### The collection is borrowed while you loop over it

A `for` loop borrows the collection for the whole loop. Inside the body you may read the collection, but not
change it, replace it, or move it. Each restriction has the same reason: the loop is walking over the collection's
memory, and any change could invalidate what it is looking at.

```text
xs = [1, 2, 3]
for x in xs:
    xs.append(x)
```

The compiler stops with:

```text
example.seto: error: line 3: cannot change 'xs' while a loop or match is borrowing it
     3 |     xs.append(x)
       |     ^^^^^^^^^^^^
```

```text
xs = [1, 2, 3]
for x in xs:
    xs = [0]
```

The compiler stops with:

```text
example.seto: error: line 3: cannot assign to 'xs' while a loop or match is borrowing it
     3 |     xs = [0]
       |     ^^^^^^^^
```

```text
names = ["a", "b"]
for n in names:
    other = names
```

The compiler stops with:

```text
example.seto: error: line 3: cannot move 'names' while a loop or match is borrowing it
     3 |     other = names
       |     ^^^^^^^^^^^^^
```

The loop variable is also a borrow, of one item. It cannot be assigned to, and an owned item (a string or a list)
cannot be moved out of it:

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

The ways out are the usual ones. Build the result in a *new* collection and combine afterwards:

```seto
xs = [1, 2, 3]
extra: list[i64] = []
for x in xs:
    extra.append(x * 10)
xs += extra
print(xs)
```

Output:

```text
[1, 2, 3, 10, 20, 30]
```

Clone the item, or build something new from it, when you need an owned value:

```seto
names = ["a", "b"]
copies: list[str] = []
shouted: list[str] = []
for n in names:
    copies.append(n.clone())
    shouted.append(n.upper())
print(copies)
print(shouted)
```

Output:

```text
['a', 'b']
['A', 'B']
```

Or loop over a *copy* of the collection, which leaves the original free to change:

```seto
xs = [1, 2, 3]
for x in xs.clone():
    xs.append(x * 10)
print(xs)
```

Output:

```text
[1, 2, 3, 10, 20, 30]
```

Or loop over the indexes, which borrows nothing: each `xs[i]` is a separate short-lived access.

```seto
xs = [1, 2, 3]
for i in range(len(xs)):
    xs[i] = xs[i] * 2
print(xs)
```

Output:

```text
[2, 4, 6]
```

Moving the collection *after* the loop is of course fine, since the borrow ended with the loop:

```seto
names = ["a", "b"]
for n in names:
    print(n)
moved = names
print(moved)
```

Output:

```text
a
b
['a', 'b']
```

## match borrows what it looks at

A `match` on a variable borrows it while the arms run, and the names bound by a pattern are borrows of its parts,
just like a loop variable. Moving the whole value inside an arm is rejected:

```text
class P:
    def __init__(self, n: str):
        self.n = n

p = P("x")
match p:
    case P(n):
        q = p
```

The compiler stops with:

```text
example.seto: error: line 8: cannot move 'p' while a loop or match is borrowing it
     8 |         q = p
       |         ^^^^^
```

Using the matched variable *after* the `match` is fine, because the borrow has ended:

```seto
class P:
    def __init__(self, name: str, n: i64):
        self.name = name
        self.n = n

p = P("x", 1)
match p:
    case P(name, n):
        print(name, n)
print(p.name)
```

Output:

```text
x 1
x
```

To take the value apart and consume it, hand it to the match by value with `move(...)`. The arms then own what they
bind, and the variable is spent:

```seto
class P:
    def __init__(self, name: str, n: i64):
        self.name = name
        self.n = n

p = P("x", 1)
match move(p):
    case P(name, n):
        print(name, n)
```

Output:

```text
x 1
```

[Patterns in match](ch05-02-match-patterns.md) and [Exhaustiveness and Downcasts](ch05-04-exhaustiveness-and-downcasts.md)
cover `match` itself.

## Closures in loops

A closure takes what it uses, so a closure created in a loop that uses an outer string tries to move that string
on every pass. The error is the loop error again:

```text
def add_prefix(prefix: str, words: ref[list[str]]) -> list[str]:
    out: list[str] = []
    for w in words:
        out.append(Some(w.clone()).map(lambda s: s + prefix).unwrap())
    return out

print(add_prefix("x", ["a"]))
```

The compiler stops with:

```text
example.seto: error: line 4: use of moved value 'prefix' (moved at line 4)
     4 |         out.append(Some(w.clone()).map(lambda s: s + prefix).unwrap())
       |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

Clone the value into a variable that belongs to the pass, so that each closure takes its own copy:

```seto
def add_prefix(prefix: str, words: ref[list[str]]) -> list[str]:
    out: list[str] = []
    for w in words:
        p = prefix.clone()
        out.append(Some(w.clone()).map(lambda s: s + p).unwrap())
    return out

print(add_prefix("!", ["a", "b"]))
```

Output:

```text
['a!', 'b!']
```

Or avoid the closure for such a short job; the plain version needs no captures at all:

```seto
def add_prefix(prefix: str, words: ref[list[str]]) -> list[str]:
    out: list[str] = []
    for w in words:
        out.append(w + prefix)
    return out

print(add_prefix("!", ["a", "b"]))
```

Output:

```text
['a!', 'b!']
```

## A checklist for move errors

When the compiler reports a moved value inside control flow, read the message: it names the variable and the line of
the move. Then ask in turn:

1. Did the use *need* ownership? If not, take `ref[T]` or just read the value, and nothing moves.
2. Does each pass or branch need its *own* value? Create it inside the loop or branch, or clone.
3. Is the variable meant to carry a value from pass to pass? Reassign it before the next pass.
4. Is the move at the very end of the path? Add `break` or `return` after it so that nothing can follow.
5. Are you changing a collection while looping over it? Build the result separately, or loop over a clone or the
   indexes.

## Check your understanding

Draw the two paths through an example branch that can move a value. At the join, check whether
the value is available along each path before trying to use it again.

## Summary

* The compiler tracks whether each variable owns a value at every point, and combines the states where paths meet.
  A variable that is moved on *any* path to a use counts as moved.
* A branch that ends in `return` does not affect the code after it. Reassigning a moved variable on every path makes
  it usable again.
* A conditional move changes where the drop happens, and the value is still dropped exactly once.
* A move of an outer variable inside a loop is an error, since the next pass would use it again. Create the value
  inside the loop, reassign it, clone it, borrow it, or leave the loop right after the move.
* A `for` loop borrows its collection: it cannot be changed, replaced or moved inside the loop, and the loop
  variable cannot be assigned or moved from. A `match` borrows its subject in the same way, unless you
  hand it over with `move(...)`.
