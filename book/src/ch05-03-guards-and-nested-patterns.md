# Guards, Or-Patterns and Nested Patterns

Sometimes two values have the same shape and you only want to handle one of them specially. A
guard lets the pattern pick the shape and the condition check the extra rule. Keep the broader
case in mind when you place the guarded arm.

The basic patterns from the previous page cover a lot, but real programs need three more tools:

* a **guard**, an extra condition on an arm (`case n if n > 100:`);
* an **or-pattern**, several alternatives that share one body (`case 1 | 2 | 3:`);
* **nested patterns**, which look inside the payload of a variant or the fields of an object.

They combine freely. This page shows each on its own, how they combine, and the rule the compiler uses to
decide whether such a `match` covers every case.

## Guards

A guard is an `if` condition after the pattern. The arm fits only when the pattern fits *and* the guard is
true. The guard can use the names the pattern bound:

```seto
def grade(score: i64) -> str:
    match score:
        case 100:
            return "perfect"
        case n if n >= 90:
            return "A"
        case n if n >= 80:
            return "B"
        case n if n >= 70:
            return "C"
        case _:
            return "keep trying"

print(grade(100), grade(95), grade(85), grade(72), grade(10))
```

Output:

```text
perfect A B C keep trying
```

Tracing `grade(95)`: the literal `100` does not fit. The capture `n` fits anything, so `n` is 95, and the
guard `n >= 90` is true, so the arm runs. For `grade(85)`, the first guard is false, so matching
continues with the next arm.

Guards are especially useful on variants, where they test the payload:

```seto
class Msg(Enum):
    Quit: None
    Say: str
    Move: tuple[i64, i64]

def show(m: ref[Msg]) -> str:
    match m:
        case Msg.Quit:
            return "quit"
        case Msg.Say(text) if len(text) == 0:
            return "silence"
        case Msg.Say(text):
            return "say " + text
        case Msg.Move(x, y) if x == y:
            return "diagonal " + str(x)
        case Msg.Move(x, y):
            return "move " + str(x) + "," + str(y)

for m in [Msg.Quit, Msg.Say(""), Msg.Say("hi"), Msg.Move(3, 3), Msg.Move(1, 2)]:
    print(show(m))
```

Output:

```text
quit
silence
say hi
diagonal 3
move 1,2
```

Order matters. The arms are tried from top to bottom, so the arm with the guard must come *before* the
general arm for the same variant. If `case Msg.Say(text):` came first, the `silence` arm could never run.

Guards also work on class patterns:

```seto
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

def f(a: ref[Animal]) -> str:
    match a:
        case Dog(n, t) if t > 3:
            return "star " + n
        case Dog(n, _):
            return "dog " + n
        case Animal(n):
            return "animal " + n

print(f(Dog("rex", 5)), f(Dog("fido", 1)), f(Animal("x")))
```

Output:

```text
star rex dog fido animal x
```

### A guard does not count towards coverage

The compiler cannot know whether a guard will be true, so it never assumes an arm with a guard handles
anything. Both arms below have guards, and together they handle every integer, yet the compiler stops:

```text
def sign(n: i64) -> str:
    match n:
        case x if x > 0:
            return "positive"
        case x if x <= 0:
            return "not positive"
```

The compiler stops with:

```text
prog.seto: error: line 2: non-exhaustive match: not covered: other values (add the missing cases or `case _:`)
     2 |     match n:
       |     ^^^^^^^^
```

End with an arm that has no guard. Turn the last one into `case _:` and the match is accepted. See
[Exhaustiveness and Downcasts](ch05-04-exhaustiveness-and-downcasts.md) for the full rule.

## Or-patterns

Separate patterns with `|` to let one body serve several alternatives. The arm fits if *any* alternative
fits:

```seto
def kind(n: i64) -> str:
    match n:
        case 0:
            return "zero"
        case 1 | 2 | 3:
            return "small"
        case -1:
            return "minus one"
        case _:
            return "other"

def word(s: ref[str]) -> i64:
    match s:
        case "one":
            return 1
        case "two" | "deux":
            return 2
        case _:
            return 0

print(kind(0), kind(2), kind(-1), kind(50))
print(word("two"), word("deux"), word("three"))
```

Output:

```text
zero small minus one other
2 2 0
```

Or-patterns are not limited to literals; alternatives can be variants. This is the tidy way to handle
several variants the same way:

```seto
class Light(Enum):
    Red: None
    Yellow: None
    Green: None

def can_go(l: ref[Light]) -> bool:
    match l:
        case Light.Green:
            return True
        case Light.Red | Light.Yellow:
            return False

print(can_go(Light.Green), can_go(Light.Red), can_go(Light.Yellow))
```

Output:

```text
true false false
```

### Alternatives that bind names

An alternative may bind names, but then **every alternative has to bind the same names, with the same
types**, so the body can rely on them. Here `Num` and `Neg` both carry an `i64`, and both bind it as `n`:

```seto
class Token(Enum):
    Num: i64
    Neg: i64
    Plus: None
    Word: str

def magnitude(t: ref[Token]) -> i64:
    match t:
        case Token.Num(n) | Token.Neg(n):
            return n
        case Token.Plus:
            return 0
        case Token.Word(w):
            return len(w)

print(magnitude(Token.Num(5)), magnitude(Token.Neg(7)), magnitude(Token.Plus), magnitude(Token.Word("abc")))
```

Output:

```text
5 7 0 3
```

If the alternatives disagree about what they bind, there is no sensible body to write, and the compiler
says so:

```text
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]

def f(s: ref[Shape]) -> f64:
    match s:
        case Shape.Circle(r) | Shape.Rect(w, h):
            return 1.0
```

The compiler stops with:

```text
prog.seto: error: line 7: every alternative of an or-pattern must bind the same variables with the same types
     7 |         case Shape.Circle(r) | Shape.Rect(w, h):
       |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

The same message appears when the names match but the types do not (one binds an `i64`, the other a
`str`).

## Nested patterns

A sub-pattern inside a variant or class pattern does not have to be a name. It can be any pattern,
including a literal, a wildcard, or another variant or class pattern. The outer pattern fits only if
all of its parts do.

### Literals inside a payload

```seto
class Msg(Enum):
    Move: tuple[i64, i64]
    Quit: None

def show(m: ref[Msg]) -> str:
    match m:
        case Msg.Move(0, 0):
            return "stay"
        case Msg.Move(x, 0):
            return "horizontal " + str(x)
        case Msg.Move(x, y):
            return "move " + str(x) + "," + str(y)
        case Msg.Quit:
            return "quit"

print(show(Msg.Move(0, 0)))
print(show(Msg.Move(4, 0)))
print(show(Msg.Move(1, 2)))
```

Output:

```text
stay
horizontal 4
move 1,2
```

`Msg.Move(0, 0)` fits only a move whose both numbers are zero; `Msg.Move(x, 0)` fits any move whose second
number is zero and binds the first as `x`. Going from the most specific pattern to the most general
gives the best result.

### A class inside a variant

```seto
class Pair:
    a: i64
    b: i64

class Msg(Enum):
    Wrap: Pair
    Quit: None

def total(m: ref[Msg]) -> i64:
    match m:
        case Msg.Wrap(Pair(a, b)):
            return a + b
        case Msg.Quit:
            return 0

print(total(Msg.Wrap(Pair(4, 5))))
```

Output:

```text
9
```

The pattern `Msg.Wrap(Pair(a, b))` takes the message apart in one step: first the variant, then the pair
inside it, then the two numbers inside the pair.

### An enum inside an enum

Patterns nest to any depth. Here a shape wrapped in an `Item` is inspected through both layers, with a
guard on the innermost value:

```seto
class Shape(Enum):
    Circle: f64
    Square: f64

class Item(Enum):
    Thing: Shape
    Nothing: None

def describe(x: ref[Item]) -> str:
    match x:
        case Item.Thing(Shape.Circle(r)) if r > 10.0:
            return "huge circle"
        case Item.Thing(Shape.Circle(r)):
            return "circle " + str(r)
        case Item.Thing(s):
            return "some other shape"
        case Item.Nothing:
            return "nothing"

print(describe(Item.Thing(Shape.Circle(50.0))))
print(describe(Item.Thing(Shape.Circle(2.0))))
print(describe(Item.Thing(Shape.Square(1.0))))
print(describe(Item.Nothing))
```

Output:

```text
huge circle
circle 2.0
some other shape
nothing
```

### Nested patterns and coverage

Here is the one thing to watch with nested patterns. For each variant, the compiler counts it as *covered*
only when some arm **without a guard** accepts that variant with sub-patterns that accept anything: names
and `_`. A sub-pattern that tests something, such as a literal or a nested variant, does not count, even if
the arms together test every possibility.

That is why `describe` above has the arm `case Item.Thing(s)` after the two `Circle` arms. Without that
catch-all for `Thing`, the compiler stops:

```text
class E(Enum):
    A: i64
    B: None

e = E.B
match e:
    case E.A(1):
        print(1)
    case E.B:
        print(2)
```

The compiler stops with:

```text
prog.seto: error: line 6: non-exhaustive match: not covered: E.A (add the missing cases or `case _:`)
     6 | match e:
       | ^^^^^^^^
```

`E.A(1)` handles only one value of the payload, so `E.A` is not covered. Add `case E.A(_):` (or `case _:`)
and the match is complete. The rule is conservative on purpose: it never lets a case through that could
actually be missed.

## Putting the pieces together

Read a combined pattern from the outside in. First identify the variant. Then find what the
inner patterns test or bind. Read the guard last, since it can use the names that have just
been bound.

All three tools combine. The arm below uses a nested pattern, an or-pattern and a guard at once:

```seto
class Cmd(Enum):
    Go: tuple[i64, i64]
    Wait: i64
    Skip: i64
    Stop: None

def run(c: ref[Cmd]) -> str:
    match c:
        case Cmd.Go(0, 0):
            return "already there"
        case Cmd.Go(x, y) if x == y:
            return "diagonal"
        case Cmd.Go(_, _):
            return "walk"
        case Cmd.Wait(n) | Cmd.Skip(n):
            return "pause " + str(n)
        case Cmd.Stop:
            return "stop"

print(run(Cmd.Go(0, 0)))
print(run(Cmd.Go(2, 2)))
print(run(Cmd.Go(1, 5)))
print(run(Cmd.Skip(3)))
print(run(Cmd.Stop))
```

Output:

```text
already there
diagonal
walk
pause 3
stop
```

## Check your understanding

Use one arm for a pattern with a guard and another for the same shape without the guard. Test
a value on either side of the guard condition to see which arm runs.

## Summary

* A **guard** (`case pattern if condition:`) adds a condition that may use the bound names. Arms are tried
  in order, so put guarded arms before the general arm of the same shape.
* An arm with a guard never counts towards exhaustiveness; end with an arm that has none.
* An **or-pattern** (`a | b | c`) shares one body between alternatives. Alternatives that bind names must
  bind the same names with the same types.
* **Nested patterns** look inside payloads and fields: literals, `_`, names, and further variant or
  class patterns, to any depth.
* A variant counts as covered only if some unguarded arm accepts it with sub-patterns that are all names
  or `_`, so finish a group of refined arms with a catch-all for that variant.
