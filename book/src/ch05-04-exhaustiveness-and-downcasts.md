# Exhaustiveness and Downcasts

Add a variant and the places that consume the enum suddenly have a new decision to make. An
exhaustiveness error points to one of those places. A downcast solves a different problem by
checking whether a value has a more specific concrete type.

This page covers two things that both follow from one idea: a `match` must account for every value it
can be given. First, the rule itself, **exhaustiveness**, which makes enums safe to change. Second, how the
same machinery lets you take a class hierarchy apart safely, a **downcast**.

## Exhaustiveness

A `match` is *exhaustive* when every possible value is fitted by at least one arm. Seto requires it.
There is no way for a value to slip through a `match` and do nothing.

```seto
class Color(Enum):
    Red: None
    Green: None
    Blue: None

def name(c: ref[Color]) -> str:
    match c:
        case Color.Red:
            return "red"
        case Color.Green:
            return "green"
        case Color.Blue:
            return "blue"

print(name(Color.Green))
```

Output:

```text
green
```

Leave an arm out and the program does not compile. The message names exactly what is missing:

```text
class Color(Enum):
    Red: None
    Green: None
    Blue: None

def name(c: ref[Color]) -> str:
    match c:
        case Color.Red:
            return "red"
        case Color.Green:
            return "green"
```

The compiler stops with:

```text
prog.seto: error: line 7: non-exhaustive match: not covered: Color.Blue (add the missing cases or `case _:`)
     7 |     match c:
       |     ^^^^^^^^
```

The rule applies to `match` *statements* that do not return, too. It is about whether every value is
handled, not about whether a result is produced:

```text
class Color(Enum):
    Red: None
    Green: None
    Blue: None

c = Color.Green
match c:
    case Color.Red:
        print("r")
    case Color.Green:
        print("g")
```

The compiler stops with:

```text
prog.seto: error: line 7: non-exhaustive match: not covered: Color.Blue (add the missing cases or `case _:`)
     7 | match c:
       | ^^^^^^^^
```

## Why this matters: changing an enum

Exhaustiveness is what makes it safe to grow an enum. Suppose a program has this `Shape` and a function
`area` that matches it:

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]

def area(s: ref[Shape]) -> f64:
    match s:
        case Shape.Circle(r):
            return 3.14159 * r * r
        case Shape.Rect(w, h):
            return w * h

print(area(Shape.Rect(2.0, 3.0)))
```

Output:

```text
6.0
```

Later you add a `Triangle`. Nobody has to remember that `area` exists. The next compile reports it:

```text
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Triangle: tuple[f64, f64]

def area(s: ref[Shape]) -> f64:
    match s:
        case Shape.Circle(r):
            return 3.14159 * r * r
        case Shape.Rect(w, h):
            return w * h
```

The compiler stops with:

```text
prog.seto: error: line 7: non-exhaustive match: not covered: Shape.Triangle (add the missing cases or `case _:`)
     7 |     match s:
       |     ^^^^^^^^
```

Every `match` on `Shape` in a large program is flagged this way, each at the line of its `match`, until all
of them handle the new variant. A bug that would have been a wrong answer in production becomes a list of
places to edit.

When several variants are missing, all are listed (here two of the three):

```text
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

def area(s: ref[Shape]) -> f64:
    match s:
        case Shape.Circle(r):
            return 3.14159 * r * r
```

The compiler stops with:

```text
prog.seto: error: line 7: non-exhaustive match: not covered: Shape.Rect, Shape.Empty (add the missing cases or `case _:`)
     7 |     match s:
       |     ^^^^^^^^
```

## Other kinds of value

The rule is the same for every type, but "every value" means different things:

| Matching on | What is needed |
|---|---|
| an enum | an arm for each variant (or a default) |
| `bool` | arms for `True` and `False` (or a default) |
| `Option` / `Result` | arms for both variants (`Some`/`None`, `Ok`/`Err`) |
| an integer, a string, a float | a default arm: `case _:` or a capture; literals cannot list every value |
| a class | an arm that accepts every object of the class |

A boolean has two values, so listing both is enough, but forgetting one is an error:

```text
def f(b: bool) -> str:
    match b:
        case True:
            return "t"
```

The compiler stops with:

```text
prog.seto: error: line 2: non-exhaustive match: not covered: False (add the missing cases or `case _:`)
     2 |     match b:
       |     ^^^^^^^^
```

An `Option` is an enum with two variants and is checked the same way:

```text
x: Option[i64] = Some(1)
match x:
    case Some(v):
        print(v)
```

The compiler stops with:

```text
prog.seto: error: line 2: non-exhaustive match: not covered: Option[i64].Nothing (add the missing cases or `case _:`)
     2 | match x:
       | ^^^^^^^^
```

For numbers and strings the compiler reports `other values`, which means "no arm handles the values you did
not list":

```text
def f(s: ref[str]) -> i64:
    match s:
        case "a":
            return 1
```

The compiler stops with:

```text
prog.seto: error: line 2: non-exhaustive match: not covered: other values (add the missing cases or `case _:`)
     2 |     match s:
       |     ^^^^^^^^
```

### The default arm

`case _:` fits whatever is left, and it satisfies the rule for any type:

```seto
class Color(Enum):
    Red: None
    Green: None
    Blue: None

def is_red(c: ref[Color]) -> bool:
    match c:
        case Color.Red:
            return True
        case _:
            return False

print(is_red(Color.Red), is_red(Color.Blue))
```

Output:

```text
true false
```

It is convenient, but it gives up the safety net just described: if you later add `Color.Yellow`,
`is_red` still compiles and silently treats yellow as "not red". Use `_` when "everything else" is
truly what you mean, and spell the variants out when you want the compiler to be your reviewer.

Arms *after* a default can never run, and the compiler does not warn about them, so keep `case _:`
last.

## What counts as covering a variant

Because the compiler must be certain, it uses a conservative rule. A variant is covered when an arm
satisfies **both**:

1. the arm has no `if` guard, and
2. every sub-pattern in it accepts anything: a name or `_`.

So these do **not** cover `Msg.Move`, however the arms are arranged:

```text
class Msg(Enum):
    Move: tuple[i64, i64]
    Quit: None

def f(m: ref[Msg], flag: bool) -> i64:
    match m:
        case Msg.Move(x, y) if flag:
            return x
        case Msg.Quit:
            return 0
```

The compiler stops with:

```text
prog.seto: error: line 6: non-exhaustive match: not covered: Msg.Move (add the missing cases or `case _:`)
     6 |     match m:
       |     ^^^^^^^^
```

```text
class Msg(Enum):
    Move: tuple[i64, i64]
    Quit: None

def f(m: ref[Msg]) -> i64:
    match m:
        case Msg.Move(0, 0):
            return 1
        case Msg.Quit:
            return 0
```

The compiler stops with:

```text
prog.seto: error: line 6: non-exhaustive match: not covered: Msg.Move (add the missing cases or `case _:`)
     6 |     match m:
       |     ^^^^^^^^
```

In the first, a guard might be false; in the second, only one value of the payload is handled. The fix is
the same as before: finish with an arm for the variant that has plain names, `case Msg.Move(x, y):`.
([Guards, Or-Patterns and Nested Patterns](ch05-03-guards-and-nested-patterns.md) has more examples.)

## Downcasts

Now the second topic. In a class hierarchy, a variable of the base type may hold an object of a subclass,
but the *type* only lets you use what the base class has. To get at the subclass part you must first find
out what the object really is, and then treat it as that class. That step is a *downcast*.

A downcast in Seto cannot fail, because it is spelled as a `match`, and a class pattern only runs its arm
when the object really belongs to the class:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

class Dog(Animal):
    def __init__(self, name: str, tricks: i64):
        super().__init__(name)
        self.tricks = tricks

class Cat(Animal):
    pass

def act(a: ref[Animal]) -> str:
    match a:
        case Dog(name, tricks):
            return name + " knows " + str(tricks) + " tricks"
        case Cat(name):
            return name + " ignores you"
        case Animal(name):
            return name + " is an animal"

zoo: list[Animal] = [Animal("generic"), Dog("rex", 3), Cat("tom")]
for a in zoo:
    print(act(a))
```

Output:

```text
generic is an animal
rex knows 3 tricks
tom ignores you
```

How to read a class pattern in a hierarchy:

* `Dog(name, tricks)` fits only if the object's real class is `Dog` (or a subclass of `Dog`). When it
  does, the sub-patterns bind the object's fields **in order, base class fields first**: `name` comes from
  `Animal`, `tricks` from `Dog`. That is the same order as the constructor arguments.
* `Cat(name)` fits cats. `Cat` adds no fields of its own, so it has one sub-pattern.
* `Animal(name)` fits any animal at all, so it is the natural last arm.

The number of sub-patterns must equal the number of fields the class has, counting inherited ones. A `Dog`
has two, so one name is an error:

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

def f(a: ref[Animal]) -> str:
    match a:
        case Dog(n):
            return "dog"
        case Animal(n):
            return "animal"
```

The compiler stops with:

```text
prog.seto: error: line 9: this pattern has 1 part(s) but Dog has 2
     9 |         case Dog(n):
       |         ^^^^^^^^^^^^
```

(Use `_` for fields you do not need: `Dog(n, _)`.)

### Order: most specific first

The arms are tried in order, so subclasses must come before their base class. A `Dog` is also an `Animal`; if
the `Animal` arm came first, it would catch every dog and the `Dog` arm would never run:

```seto
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

def f(a: ref[Animal]) -> str:
    match a:
        case Animal(n):
            return "animal " + n
        case Dog(n, t):
            return "dog " + n

print(f(Dog("rex", 5)))
```

Output:

```text
animal rex
```

The compiler accepts this, since nothing is wrong with the program in the abstract, so put the specific
classes first and the general class last.

### Guards on downcasts

Guards refine a class arm the same way they refine an enum arm:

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

### Exhaustiveness for classes

A `match` on a class is exhaustive when some arm accepts *every* object of the type being matched. Matching a
`ref[Animal]` with only `Dog(...)` leaves the plain animals and the cats uncovered:

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

def f(a: ref[Animal]) -> str:
    match a:
        case Dog(n, t):
            return "dog"
```

The compiler stops with:

```text
prog.seto: error: line 8: non-exhaustive match: not covered: Animal(...) (add the missing cases or `case _:`)
     8 |     match a:
       |     ^^^^^^^^
```

The `Animal(...)` in the message stands for "an `Animal` that no arm handled". Add the base-class arm, or a
`case _:`, to finish it. Since there may be subclasses added later, a base-class arm is also the one that
keeps old matches compiling when you add a new subclass, and a `case _:` achieves the same.

### Why not `isinstance`?

`isinstance(a, Dog)` answers yes or no, but it does not change what the compiler knows about `a`. Using the
dog's methods afterwards is still an error:

```text
class Animal:
    def __init__(self, name: str):
        self.name = name

class Dog(Animal):
    def __init__(self, name: str, tricks: i64):
        super().__init__(name)
        self.tricks = tricks

    def fetch(self) -> str:
        return self.name + " fetches"

def act(a: ref[Animal]) -> str:
    if isinstance(a, Dog):
        return a.fetch()
    return "nothing"
```

The compiler stops with:

```text
prog.seto: error: line 15: Animal has no method 'fetch'
    15 |         return a.fetch()
       |         ^^^^^^^^^^^^^^^^
```

`isinstance` is fine for a yes/no answer (counting dogs, say). To *use* the subclass part, `match` with a
class pattern is the tool, because the arm's bindings are the subclass's fields, and they exist only inside
the arm that proved the class.

### Borrowing in downcasts

As with enums, matching a borrowed object borrows the fields: they can be read but heap values cannot be
moved out, and the object itself cannot be moved inside an arm. [Matching and
ownership](ch05-02-match-patterns.md) has the details.

## Check your understanding

Add a variant to the enum used by the exhaustiveness example. Compile before changing the
match, then decide how the new variant should be handled and add its arm.

## Summary

* Every `match` must be exhaustive, including statements that return nothing. A missing case is a compile
  error that names the uncovered variants (`not covered: Shape.Triangle`).
* This turns adding a variant into a to-do list from the compiler. `case _:` opts out for the cases you
  mean it, and also opts out of the reminder.
* Booleans need both values, `Option` and `Result` both variants, and numbers, strings and floats need a
  default arm.
* The compiler counts a variant as covered only by an unguarded arm whose sub-patterns are names or `_`.
* A class pattern in a hierarchy is a safe downcast: it fits only objects of that class, and binds the
  fields (inherited ones first). Put subclasses before their base class, and end with the base class or
  `_`.
* `isinstance` answers yes or no but does not give access to the subclass; `match` does.
