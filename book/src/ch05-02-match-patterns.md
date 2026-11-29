# Patterns in match

In a match arm, a name bound by the pattern gives you access to the part of the value that was
just checked. Read the pattern aloud and follow the names into the body. That works even when
the case has several pieces.

The `match` statement compares a value against a series of *patterns* and runs the body of the first
pattern that fits. A pattern describes the shape of a value and can give names to parts of it. This page
introduces the statement itself, then every kind of pattern, then explains how matching interacts with
ownership.

## The match statement

```seto
def describe(n: i64) -> str:
    match n:
        case 0:
            return "zero"
        case 1:
            return "one"
        case _:
            return "many"

print(describe(0))
print(describe(1))
print(describe(42))
```

Output:

```text
zero
one
many
```

The shape is always the same:

```text
match <expression>:
    case <pattern>:
        <body>
    case <pattern>:
        <body>
```

The expression is evaluated once. The arms (`case` blocks) are tried from top to bottom, and the first
whose pattern fits runs. Control then continues after the whole `match`, there is no falling through
into the next arm.

Two facts about `match` are worth knowing from the start:

* `match` is a **statement**, not an expression. It does not produce a value, so you cannot write
  `x = match ...`. To get a value out, assign inside the arms or `return` from them.
* A `match` must be **exhaustive**: some arm has to fit every possible value. Here `case _:` provides
  that. The compiler enforces this, as described in [Exhaustiveness and
  Downcasts](ch05-04-exhaustiveness-and-downcasts.md).

An arm whose body is a single statement can sit on the same line, and `pass` does nothing:

```seto
match 5:
    case 5: print("five")
    case _: print("other")
```

Output:

```text
five
```

## Kinds of pattern

There are six kinds of pattern. Together they are enough to take apart every enum, class and primitive
value.

| Pattern | Written | Fits |
|---|---|---|
| literal | `0`, `-1`, `1.5`, `"yes"`, `True` | a value equal to the literal |
| wildcard | `_` | anything; binds nothing |
| capture | `n` (any other name) | anything; binds the value to the name |
| variant | `Shape.Circle(r)`, `Shape.Empty` | an enum value of that variant |
| class | `Pair(a, b)` | an object of that class (or a subclass) |
| or | `1 \| 2 \| 3` | any of several alternatives |

A pattern can also be wrapped in parentheses, and patterns nest inside one another. Or-patterns, nesting,
and the `if` guard get their own page, [Guards, Or-Patterns and Nested
Patterns](ch05-03-guards-and-nested-patterns.md). This page covers the first five.

### Literal patterns

Integers, floats, strings and booleans can be matched against literals:

```seto
def word(s: ref[str]) -> i64:
    match s:
        case "one":
            return 1
        case "two":
            return 2
        case _:
            return 0

def yes(b: bool) -> str:
    match b:
        case True:
            return "yes"
        case False:
            return "no"

def sign(n: i64) -> str:
    match n:
        case -1:
            return "minus one"
        case 0:
            return "zero"
        case 1:
            return "one"
        case _:
            return "something else"

print(word("two"), word("three"))
print(yes(2 > 1), yes(2 < 1))
print(sign(-1), sign(0), sign(9))
```

Output:

```text
2 0
yes no
minus one zero something else
```

A negative number is written with a `-` in front of the literal, as in `case -1:`. A pattern must have the
same type as the value, so matching a string against a number, or an integer against `1.5`, is an
error:

```text
x = "a"
match x:
    case 1:
        print("one")
    case _:
        print("other")
```

The compiler stops with:

```text
prog.seto: error: line 3: cannot match a str against the number 1
     3 |     case 1:
       |     ^^^^^^^
```

```text
x = 3
match x:
    case 1.5:
        print("one and a half")
    case _:
        print("other")
```

The compiler stops with:

```text
prog.seto: error: line 3: cannot match a i64 against the float 1.5
     3 |     case 1.5:
       |     ^^^^^^^^^
```

Floats can be matched against float literals, but since a float has far too many values to list, a
`case _:` (or a capture) is always required to finish the match:

```seto
def kind(x: f64) -> str:
    match x:
        case 0.0:
            return "zero"
        case 1.5:
            return "one and a half"
        case _:
            return "other"

print(kind(0.0), kind(1.5), kind(2.0))
```

Output:

```text
zero one and a half other
```

### The wildcard `_`

`_` fits any value and gives it no name. It marks a "don't care" position, either as the last arm of the
match (the *default* arm) or inside a larger pattern:

```seto
class Msg(Enum):
    Quit: None
    Move: tuple[i64, i64]

def moved(m: ref[Msg]) -> bool:
    match m:
        case Msg.Move(_, _):
            return True
        case _:
            return False

print(moved(Msg.Move(1, 2)), moved(Msg.Quit))
```

Output:

```text
true false
```

### Capture patterns

A bare name fits any value and *binds* it. The name is available inside that arm and nowhere else:

```seto
def describe(n: i64) -> str:
    match n:
        case 0:
            return "zero"
        case other:
            return "got " + str(other)

print(describe(0), describe(7))
```

Output:

```text
zero got 7
```

Because a capture fits everything, an arm after it can never run. Put the specific patterns first and the
general one last.

### Variant patterns

A variant pattern names an enum variant, `Enum.Variant`. If the variant carries data, the pattern lists one
sub-pattern per piece of data, usually names that bind them:

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

def describe(s: ref[Shape]) -> str:
    match s:
        case Shape.Circle(r):
            return "circle of radius " + str(r)
        case Shape.Rect(w, h):
            return "rectangle " + str(w) + " by " + str(h)
        case Shape.Empty:
            return "nothing"

print(describe(Shape.Circle(1.5)))
print(describe(Shape.Rect(2.0, 3.0)))
print(describe(Shape.Empty))
```

Output:

```text
circle of radius 1.5
rectangle 2.0 by 3.0
nothing
```

The number of sub-patterns must match the variant, and the variant must exist:

```text
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]

def f(s: ref[Shape]) -> i64:
    match s:
        case Shape.Circle(r, extra):
            return 1
        case Shape.Rect(w, h):
            return 2
```

The compiler stops with:

```text
prog.seto: error: line 7: this pattern has 2 part(s) but Shape has 1
     7 |         case Shape.Circle(r, extra):
       |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

```text
class Shape(Enum):
    Circle: f64

def f(s: ref[Shape]) -> i64:
    match s:
        case Shape.Tri(a):
            return 1
        case Shape.Circle(r):
            return 2
```

The compiler stops with:

```text
prog.seto: error: line 6: Shape has no variant 'Tri'
     6 |         case Shape.Tri(a):
       |         ^^^^^^^^^^^^^^^^^^
```

`Option` and `Result` have shorthand patterns so that they read naturally: `Some(v)` and `None`, and
`Ok(v)` and `Err(e)`:

```seto
def show(x: ref[Option[i64]]) -> str:
    match x:
        case Some(v):
            return "some " + str(v)
        case None:
            return "none"

def outcome(r: ref[Result[i64, str]]) -> str:
    match r:
        case Ok(v):
            return "ok " + str(v)
        case Err(e):
            return "error " + e

a: Option[i64] = Some(3)
b: Option[i64] = None
print(show(a), show(b))
ok: Result[i64, str] = Ok(1)
bad: Result[i64, str] = Err("boom")
print(outcome(ok), outcome(bad))
```

Output:

```text
some 3 none
ok 1 error boom
```

### Class patterns

A class pattern looks like a constructor call and takes the object apart by its fields, in declaration
order:

```seto
class Pair:
    a: i64
    b: i64

def total(p: ref[Pair]) -> i64:
    match p:
        case Pair(x, y):
            return x + y

print(total(Pair(20, 22)))
```

Output:

```text
42
```

Class patterns do more when the classes form a hierarchy; see [Exhaustiveness and
Downcasts](ch05-04-exhaustiveness-and-downcasts.md).

### What patterns cannot do

Patterns in Seto are deliberately simple. There are no tuple patterns for a value that is itself a tuple
(`case (0, 0):`), no range patterns, and no list patterns. A tuple is taken apart by unpacking it with an
assignment (`a, b = pair`, see [Tuples and Unpacking](ch02-09-tuples.md)), or by making the tuple the
payload of an enum variant, as `Msg.Move` does above, where each element of the payload is a
sub-pattern. To test a range, use a capture and a guard:

```seto
def bucket(n: i64) -> str:
    match n:
        case x if x < 0:
            return "negative"
        case 0:
            return "zero"
        case x if x < 10:
            return "small"
        case _:
            return "large"

print(bucket(-5), bucket(0), bucket(7), bucket(99))
```

Output:

```text
negative zero small large
```

## Matching and ownership

A `match` interacts with ownership in two ways, depending on what you are matching.

### Matching a place borrows

When the value being matched has a name or is part of something that has a name (a variable, a parameter,
a field such as `self.status`), the match only *borrows* it. The names bound in an arm are read-only views
of the data inside. The value is still there, whole, afterwards:

```seto
class Msg(Enum):
    Quit: None
    Say: str

m = Msg.Say("hello")
match m:
    case Msg.Say(t):
        print("saying " + t)
    case Msg.Quit:
        print("quit")
print(m)
```

Output:

```text
saying hello
Msg.Say('hello')
```

Inside the arm, `t` can be read, measured, compared and passed to a function that borrows. Numbers and
booleans are copied out freely. A heap value such as a string or list *cannot be taken* out of the
borrowed value, because it still belongs to it. Returning `t` would have to move it, so the compiler
refuses and suggests a copy:

```text
class Msg(Enum):
    Quit: None
    Say: str

def borrowed(m: ref[Msg]) -> str:
    match m:
        case Msg.Say(t):
            return t
        case Msg.Quit:
            return "q"
```

The compiler stops with:

```text
prog.seto: error: line 8: cannot move a borrowed str value out of its owner; use .clone() to copy it
     8 |             return t
       |             ^^^^^^^^
```

The fix is to return `t.clone()`.

You also cannot move the thing being matched from inside one of its own arms, because the arm is looking
into it:

```text
class P:
    x: i64
    name: str

p = P(1, "n")
match p:
    case P(x, n):
        q = p
```

The compiler stops with:

```text
prog.seto: error: line 8: cannot move 'p' while a loop or match is borrowing it
     8 |         q = p
       |         ^^^^^
```

### Matching a temporary consumes

When the matched value is a *temporary* with no owner, such as the result of a function call, nobody
else could use it afterwards. The match therefore *consumes* it, and the payload is moved into the
names you bind:

```seto
class Msg(Enum):
    Quit: None
    Say: str

def make() -> Msg:
    return Msg.Say("fresh")

match make():
    case Msg.Say(t):
        print("got " + t)
    case Msg.Quit:
        print("quit")
```

Output:

```text
got fresh
```

Moved bindings may be returned or stored, since they are yours now.

### Consuming a variable with `move`

To consume a *named* value, say so with `move(...)`. This hands the whole value over to the match, and
the variable is gone afterwards:

```seto
class Msg(Enum):
    Quit: None
    Say: str

def into_text(m: Msg) -> str:
    match move(m):
        case Msg.Say(t):
            return t
        case Msg.Quit:
            return "q"

print(into_text(Msg.Say("hello")))
```

Output:

```text
hello
```

Using the variable after that is the usual use-after-move error:

```text
class Msg(Enum):
    Quit: None
    Say: str

def into_text(m: Msg) -> str:
    match move(m):
        case Msg.Say(t):
            return t
        case Msg.Quit:
            return "q"

m = Msg.Say("hello")
print(into_text(m))
print(m)
```

The compiler stops with:

```text
prog.seto: error: line 14: use of moved value 'm' (moved at line 13)
    14 | print(m)
       | ^^^^^^^^
```

This is the same technique that `Option.unwrap` and friends use inside the standard library.

## match in loops

An arm can use `continue` and `break`, which apply to the loop around the `match`:

```seto
total = 0
for i in range(10):
    match i:
        case 3:
            continue
        case 6:
            break
        case _:
            total += i
print(total)
```

Output:

```text
12
```

## Check your understanding

Add a second match arm that binds a payload. Trace which bindings exist in each arm and
whether the original enum is still available after the match.

## Summary

* `match value:` tries `case` arms top to bottom and runs the first that fits; there is no fall-through,
  and the statement must be exhaustive.
* The patterns are literals, `_`, captures, enum variants (`Shape.Circle(r)`, plus `Some`/`None`/`Ok`/`Err`),
  classes (`Pair(a, b)`) and or-patterns. There are no tuple, range or list patterns.
* A pattern must agree with the value's type, and a variant pattern with the variant's arity.
* Matching a variable or field *borrows*: bindings are read-only views, heap values cannot be moved out,
  and the matched value cannot be moved inside its own arm.
* Matching a temporary, or `move(x)`, *consumes* the value and moves its payload into the bindings.
