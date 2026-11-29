# Control Flow

Try following a loop with a pencil the first time through. Write down the condition and the
current variable values, then update them after one pass. A few turns are usually enough to
see why the loop stops or why it keeps going.

Programs become useful when they can decide things and repeat things. This page covers the three tools for
that: `if` for making decisions, `while` for repeating until a condition changes, and `for` for repeating
over a range of numbers or over the items of a collection. `match`, which chooses between many shapes of
data at once, has [a chapter of its own](ch05-00-enums-and-match.md).

## Conditions are booleans

Every decision in Seto is made by a `bool`: a value that is `True` or `False`. A comparison produces one:

```seto
x = 7
print(x > 5)
print(x == 7)
print(x != 7)
print(x <= 6)
```

Output:

```text
true
true
false
false
```

The six comparison operators are `==`, `!=`, `<`, `<=`, `>` and `>=`. They work on numbers, and `==` and `!=`
also work on strings, lists and other values that can be compared.

Conditions are strict: an `if` wants a `bool`, and nothing else is silently treated as true or false. A number
is not a condition, and `0` is not `False`:

```text
x = 3
if x:
    print("truthy")
```

The compiler stops with:

```text
example.seto: error: line 2: 'if' condition must be bool, found i64
     2 | if x:
       | ^^^^^
```

Write the comparison you mean (`if x != 0:`) and the code says what it does.

Comparisons are also not chained. `1 < x < 10` is a syntax error; combine two comparisons with `and`:

```seto
x = 5
print(1 < x and x < 10)
```

Output:

```text
true
```

### and, or and not

Booleans combine with `and`, `or` and `not`. `and` and `or` stop as soon as the answer is known, so the right
side is only evaluated when it is needed:

```seto
age = 30
member = False

print(age >= 18 and member)
print(age >= 18 or member)
print(not member)
print(age < 13 or (age >= 65 and not member))
```

Output:

```text
false
true
true
false
```

`not` binds tighter than `and`, and `and` tighter than `or`. When in doubt, add parentheses: they cost nothing
and show what you meant.

### Testing membership

`in` asks whether a value is inside a string or a list, and `not in` asks the opposite:

```seto
primes = [2, 3, 5, 7, 11]
print(7 in primes)
print(9 in primes)
print("ell" in "hello")
print("z" not in "hello")
```

Output:

```text
true
false
true
true
```

## if, elif and else

`if` runs its block when the condition is true. Add `elif` branches for further conditions and an `else` for
everything that is left. The first branch whose condition holds runs, and the rest are skipped:

```seto
def grade(score: i64) -> str:
    if score >= 90:
        return "A"
    elif score >= 80:
        return "B"
    elif score >= 70:
        return "C"
    else:
        return "F"

print(grade(95))
print(grade(85))
print(grade(72))
print(grade(40))
```

Output:

```text
A
B
C
F
```

The colon after the condition and the indentation of the block are required. Four spaces per level is the
usual choice, and a block ends when the indentation returns to the previous level.

`if` is a *statement*, not an expression: it cannot appear inside another expression, so there is no
`value = a if cond else b`. Give the variable a starting value and change it in the branch instead:

```seto
n = 12
kind = "odd"
if n % 2 == 0:
    kind = "even"
print(kind)
```

Output:

```text
even
```

### Variables belong to their block

A variable *created* inside a block lives only until the block ends. This is true even if every branch creates
it: after the `if`, the name is gone.

```text
if False:
    late = "x"
print(late)
```

The compiler stops with:

```text
example.seto: error: line 3: unknown variable 'late'
     3 | print(late)
       | ^^^^^^^^^^^
```

When a value is needed after the block, create the variable before it:

```seto
message = "no news"
if 3 > 2:
    message = "news"
print(message)
```

Output:

```text
news
```

## while

`while` repeats its block for as long as its condition is true. The condition is checked before each pass,
including the first, so a loop whose condition starts out false never runs:

```seto
countdown = 3
while countdown > 0:
    print(countdown)
    countdown -= 1
print("liftoff")
```

Output:

```text
3
2
1
liftoff
```

Something inside the loop must eventually make the condition false, otherwise the program never ends.
`while` is the right tool when you do not know in advance how many passes you need. Here, the number of steps
that the Collatz sequence takes to reach 1:

```seto
n = 27
steps = 0
while n != 1:
    if n % 2 == 0:
        n //= 2
    else:
        n = 3 * n + 1
    steps += 1
print(steps)
```

Output:

```text
111
```

### Loops that end from the inside

`while True:` loops forever on purpose, and `break` leaves the loop when the work is done:

```seto
total = 0
n = 1
while True:
    total += n
    if total > 100:
        break
    n += 1
print(f"added 1..{n} to get {total}")
```

Output:

```text
added 1..14 to get 105
```

## for and range

`for` runs its block once for each item in a sequence. The most common sequence is a range of numbers, written
`range(...)`:

```seto
for i in range(4):
    print(i)
```

Output:

```text
0
1
2
3
```

`range(n)` counts from 0 up to, but not including, `n`. With two arguments it starts where you say, and a
third gives the step. The step may be negative to count down:

```seto
for i in range(2, 6):
    print(i)
print("--")
for i in range(0, 20, 5):
    print(i)
print("--")
for i in range(5, 0, -2):
    print(i)
```

Output:

```text
2
3
4
5
--
0
5
10
15
--
5
3
1
```

The start and end are ordinary expressions, so they can be variables. The step has to be a constant, because
the compiler needs to know the direction of the loop. A step of zero, or one that is not a literal, is
rejected, as are bounds that are not integers of the same type:

```text
for i in range(0, 10, 0):
    print(i)
```

The compiler stops with:

```text
example.seto: error: line 1: the range step must be a non-zero integer literal
     1 | for i in range(0, 10, 0):
       | ^^^^^^^^^^^^^^^^^^^^^^^^^
```

```text
for i in range(3.0):
    print(i)
```

The compiler stops with:

```text
example.seto: error: line 1: range bounds must be integers of the same type
     1 | for i in range(3.0):
       | ^^^^^^^^^^^^^^^^^^^^
```

`range` only exists in a `for` header: it is not a value you can store or print. It is fast for exactly that
reason, because the compiler turns it into a plain counting loop without building a list.

### Looping over a string

A string yields its characters one at a time, each as a one-character string:

```seto
for letter in "seto":
    print(letter.upper())
```

Output:

```text
S
E
T
O
```

### Looping over a list

A list yields its items. The loop *borrows* each item, so the list is not consumed: it is still there, whole,
after the loop:

```seto
languages = ["seto", "assembly", "machine code"]
for name in languages:
    print(len(name))
print(languages)
```

Output:

```text
4
8
12
['seto', 'assembly', 'machine code']
```

When you also need the position of each item, use `enumerate`, which yields the index and the item together:

```seto
fruit = ["apple", "banana", "cherry"]
for i, name in enumerate(fruit):
    print(f"{i}: {name}")
```

Output:

```text
0: apple
1: banana
2: cherry
```

Dictionaries are covered in [Lists and Dictionaries](ch02-10-lists-and-dicts.md); `for key, value in d.items()`
loops over their entries.

Looping over a number, such as `for i in 5:`, is an error (`cannot loop over a i64`). Write `range(5)`.

### The loop variable is read-only

The name after `for` is bound to a fresh item on every pass. It is a borrow of the item, so you may read it
but not assign to it:

```text
names = ["a"]
for x in names:
    x = "b"
```

The compiler stops with:

```text
example.seto: error: line 3: cannot assign to 'x': it is a borrowed parameter or loop variable
     3 |     x = "b"
       |     ^^^^^^^
```

To change the items of a list, loop over the indexes and assign through the list: `names[i] = "b"`.

### The collection is locked while you loop over it

A loop that borrows a list also prevents changes to the list itself. Appending to the list while iterating
over it would let the loop see items that did not exist when it started, so the compiler does not allow it:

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

Build the changes in a second list and combine them afterwards, or loop over a copy (`for x in xs.clone():`).

## break and continue

`break` leaves the innermost loop at once. `continue` skips the rest of the current pass and goes straight to
the next one:

```seto
for i in range(1, 11):
    if i % 2 == 0:
        continue
    if i > 7:
        break
    print(i)
```

Output:

```text
1
3
5
7
```

Only the innermost loop is affected. In nested loops, `break` leaves the inner loop and the outer one carries on:

```seto
for row in range(3):
    for col in range(3):
        if col > row:
            break
        print(f"({row}, {col})")
```

Output:

```text
(0, 0)
(1, 0)
(1, 1)
(2, 0)
(2, 1)
(2, 2)
```

Using `break` or `continue` outside a loop is a compile error: `'break' or 'continue' outside a loop`.

## An example that uses everything

A classic exercise combines all of these: count from 1 to 15 and replace multiples of 3 with `Fizz`, of 5
with `Buzz`, and of both with `FizzBuzz`:

```seto
def fizzbuzz(n: i64) -> str:
    if n % 15 == 0:
        return "FizzBuzz"
    elif n % 3 == 0:
        return "Fizz"
    elif n % 5 == 0:
        return "Buzz"
    return str(n)

for i in range(1, 16):
    print(fizzbuzz(i))
```

Output:

```text
1
2
Fizz
4
Buzz
Fizz
7
8
Fizz
Buzz
11
Fizz
13
14
FizzBuzz
```

A second example finds every prime below 30 by trial division, using a nested loop, a flag and `break`:

```seto
for candidate in range(2, 30):
    is_prime = True
    for divisor in range(2, candidate):
        if divisor * divisor > candidate:
            break
        if candidate % divisor == 0:
            is_prime = False
            break
    if is_prime:
        print(candidate)
```

Output:

```text
2
3
5
7
11
13
17
19
23
29
```

## Check your understanding

Take the example with a loop and choose inputs that exercise the normal path, a skipped
iteration and an early break. Trace the condition before each iteration.

## Summary

* Conditions are `bool` values. Comparisons produce them, and `and`, `or` and `not` combine them; numbers are
  not conditions, and comparisons cannot be chained.
* `if`/`elif`/`else` is a statement. Variables created inside a block are gone when it ends.
* `while` repeats while its condition holds; `while True:` with `break` loops until told to stop.
* `for` loops over `range(...)`, strings, lists (with `enumerate` for indexes) and dictionaries. A range's
  step must be a non-zero literal.
* The loop variable is read-only, and the collection being looped over cannot be changed in the loop body.
* `break` leaves the innermost loop and `continue` skips to its next pass.
