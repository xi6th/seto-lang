# Defining Enums

A variant name tells you the shape of its payload. Read it together with the values you pass
when constructing it, the same way you read a function name with its arguments.

An enum is declared like a class whose base is `Enum`. The body lists the *variants*, one per line, each
written `Name: payload`. This page covers the three kinds of payload, how to create enum values, how to add
methods, and how enums fit together with the rest of the language.

## Variants and their payloads

The payload after the colon says what the variant carries. There are three forms:

| Written | Carries | Example |
|---|---|---|
| `Name: None` | nothing | `Quit: None` |
| `Name: type` | one value | `Say: str` |
| `Name: tuple[a, b, ...]` | several values | `Move: tuple[i64, i64]` |

```seto
class Msg(Enum):
    Quit: None
    Say: str
    Move: tuple[i64, i64]
    Many: list[str]

a = Msg.Quit
b = Msg.Say("hello")
c = Msg.Move(3, 4)
d = Msg.Many(["x", "y"])
print(a)
print(b)
print(c)
print(d)
```

Output:

```text
Msg.Quit
Msg.Say('hello')
Msg.Move(3, 4)
Msg.Many(['x', 'y'])
```

A variant is named through the enum, `Msg.Say`. Notice how each is created:

* a variant with no data is a plain value, `Msg.Quit`, with no parentheses;
* a variant with data is called like a function, `Msg.Say("hello")`, with one argument per piece of data.

`a`, `b`, `c` and `d` all have the type `Msg`. Despite carrying different data, they can be stored in
the same variable, list or field.

Payloads can be any type: numbers, strings, lists, objects of your own classes, other enums, even the
same enum again. Here are classes and enums used as payloads:

```seto
class Pair:
    a: i64
    b: i64

class Msg(Enum):
    Quit: None
    Wrap: Pair
    Note: str

m = Msg.Wrap(Pair(1, 2))
print(m)
```

Output:

```text
Msg.Wrap(Pair(a=1, b=2))
```

### Printing

Enum values print as the enum name, the variant name, and the payload in parentheses. As with classes,
you do not write any code for this.

### Variants and the enum are not classes

An enum has variants and methods, but no fields of its own and no `__init__`. (A line `radius: f64` in an
enum body does not declare a field; it declares a variant named `radius`.) Reading a field of an enum value
is an error, because which data exists depends on the variant. The way in is `match`:

```text
class Shape(Enum):
    Circle: f64
    Empty: None

s = Shape.Circle(1.0)
print(s.radius)
```

The compiler stops with:

```text
prog.seto: error: line 6: 'Shape' is an enum and has no fields; look inside it with match
     6 | print(s.radius)
       | ^^^^^^^^^^^^^^^
```

Giving an enum an `__init__` is an error as well, since values are built with `Enum.Variant(...)`:

```text
class E(Enum):
    A: None

    def __init__(self):
        pass
```

The compiler stops with:

```text
prog.seto: error: line 4: an enum cannot have __init__; build values with Enum.Variant(...)
     4 |     def __init__(self):
       |     ^^^^^^^^^^^^^^^^^^^
```

An enum needs at least one variant, and the names must be distinct:

```text
class Shape(Enum):
    pass
```

The compiler stops with:

```text
prog.seto: error: line 1: enum 'Shape' needs at least one variant
     1 | class Shape(Enum):
       | ^^^^^^^^^^^^^^^^^^
```

```text
class Shape(Enum):
    Circle: f64
    Circle: i64
```

The compiler stops with:

```text
prog.seto: error: line 3: duplicate variant 'Circle'
     3 |     Circle: i64
       |     ^^^^^^^^^^^
```

## Creating values correctly

The compiler checks every variant you build against its declaration. A variant with data must be given the
right number of values, of the right types:

```text
class Shape(Enum):
    Circle: f64
    Empty: None

x = Shape.Circle
```

The compiler stops with:

```text
prog.seto: error: line 5: Shape.Circle carries 1 value(s); write Shape.Circle(...)
     5 | x = Shape.Circle
       | ^^^^^^^^^^^^^^^^
```

```text
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]

x = Shape.Rect(1.0)
```

The compiler stops with:

```text
prog.seto: error: line 5: Shape.Rect takes 2 value(s), got 1
     5 | x = Shape.Rect(1.0)
       | ^^^^^^^^^^^^^^^^^^^
```

```text
class Shape(Enum):
    Circle: f64

x = Shape.Circle("big")
```

The compiler stops with:

```text
prog.seto: error: line 4: Shape.Circle expects f64, got str
     4 | x = Shape.Circle("big")
       | ^^^^^^^^^^^^^^^^^^^^^^^
```

Referring to a variant that does not exist is also an error:

```text
class Shape(Enum):
    Circle: f64

x = Shape.Tri(1.0)
```

The compiler stops with:

```text
prog.seto: error: line 4: Shape.Tri: no such variant
     4 | x = Shape.Tri(1.0)
       | ^^^^^^^^^^^^^^^^^^
```

## Methods on enums

An enum can have methods, defined just as in a class. Inside a method, `self` is the enum value, and the usual
way to use it is a `match`:

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

    def area(self) -> f64:
        match self:
            case Shape.Circle(r):
                return 3.14159 * r * r
            case Shape.Rect(w, h):
                return w * h
            case Shape.Empty:
                return 0.0

    def name(self) -> str:
        match self:
            case Shape.Circle(_):
                return "circle"
            case Shape.Rect(_, _):
                return "rectangle"
            case Shape.Empty:
                return "nothing"

c = Shape.Circle(2.0)
r = Shape.Rect(3.0, 4.0)
print(c.name(), c.area())
print(r.name(), r.area())
print(Shape.Empty.name(), Shape.Empty.area())
```

Output:

```text
circle 12.56636
rectangle 12.0
nothing 0.0
```

The `_` pattern means "there is a value here, but I do not need it". Methods follow the same `self` rules
as class methods: `self` alone is a read-only borrow, `self: mut[...]` borrows mutably, and `self: Enum`
consumes the value. (Matching a borrowed value is covered in
[Patterns in match](ch05-02-match-patterns.md).)

Methods can also create new values of the same enum:

```seto
class Light(Enum):
    Red: None
    Yellow: None
    Green: None

    def next(self) -> Light:
        match self:
            case Light.Red:
                return Light.Green
            case Light.Green:
                return Light.Yellow
            case Light.Yellow:
                return Light.Red

    def label(self) -> str:
        match self:
            case Light.Red:
                return "stop"
            case Light.Yellow:
                return "slow"
            case Light.Green:
                return "go"

light = Light.Red
for i in range(5):
    print(light.label())
    light = light.next()
```

Output:

```text
stop
go
slow
stop
go
```

An enum whose variants all carry `None`, like `Light`, is the simplest and most common kind: a fixed set of
named choices.

## Copying and comparing

Like classes, enums support `==`, `!=` and `.clone()` without any code. Two values are equal when they are
the same variant with equal payloads:

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

c = Shape.Circle(2.0)
print(c == Shape.Circle(2.0))
print(c == Shape.Circle(3.0))
print(c == Shape.Empty)
print(c != Shape.Empty)

d = c.clone()
print(d == c)
```

Output:

```text
true
false
false
true
true
```

An enum with heap payloads (strings, lists, objects) follows the ownership rules: assigning it to another
variable *moves* it, and `.clone()` copies the payload as well.

## Enums inside other types

Enums combine freely with classes. A ticket with a status is a class with an enum field:

```seto
class Status(Enum):
    Todo: None
    Doing: str
    Done: i64

class Ticket:
    title: str
    status: Status

    def label(self) -> str:
        match self.status:
            case Status.Todo:
                return self.title + ": todo"
            case Status.Doing(who):
                return self.title + ": " + who + " is on it"
            case Status.Done(day):
                return self.title + ": finished on day " + str(day)

tickets = [Ticket("write", Status.Done(3)), Ticket("test", Status.Doing("ada")), Ticket("ship", Status.Todo)]
for t in tickets:
    print(t.label())

t2 = tickets[1].clone()
t2.status = Status.Done(9)
print(t2.label())
print(tickets[1].label())
```

Output:

```text
write: finished on day 3
test: ada is on it
ship: todo
test: finished on day 9
test: ada is on it
```

Assigning a new variant to `t2.status` replaces the whole value, payload included. The clone made it a
separate ticket, so the original is untouched.

## Recursive enums

A variant may carry the enum it belongs to, which is how trees are built. Here is a tiny arithmetic
expression type, with a function that evaluates it by matching on each node:

```seto
class Expr(Enum):
    Num: i64
    Add: tuple[Expr, Expr]
    Mul: tuple[Expr, Expr]

def evaluate(e: ref[Expr]) -> i64:
    match e:
        case Expr.Num(n):
            return n
        case Expr.Add(a, b):
            return evaluate(a) + evaluate(b)
        case Expr.Mul(a, b):
            return evaluate(a) * evaluate(b)

tree = Expr.Add(Expr.Num(2), Expr.Mul(Expr.Num(3), Expr.Num(4)))
print(evaluate(tree))
print(tree)
```

Output:

```text
14
Expr.Add(Expr.Num(2), Expr.Mul(Expr.Num(3), Expr.Num(4)))
```

The tree is built from the inside out, and it owns all of its parts. When `tree` goes out of scope, every node
is freed.

## Generic enums

An enum may take type parameters, written in brackets after its name: `class Option[T](Enum)` is how
`Option` itself is defined, with `Some: T` and `Nothing: None`. Generics have their own chapter; see
[Generics, Option and Result](ch06-00-generics-option-result.md).

## Check your understanding

Construct two variants with different payloads and pass them to the same helper. Describe what
the helper can assume about the enum before it checks the variant.

## Summary

* An enum is declared `class Name(Enum):` with one variant per line, written `Variant: None`,
  `Variant: type` or `Variant: tuple[a, b, ...]`.
* Variants are created through the enum, `Shape.Empty` for no data and `Shape.Circle(1.0)` for data, and
  all of them have the enum's type.
* An enum has methods but no fields and no `__init__`, needs at least one variant, and the variant names
  must be distinct.
* The compiler checks the count and types of a variant's payload at every construction.
* Enums print, compare with `==`, and `.clone()` automatically, and they nest freely with classes,
  lists and with themselves.
