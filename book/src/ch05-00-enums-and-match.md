# Enums and match

Suppose a parser can return a number or an error message. Each outcome has its own useful
data. Giving each outcome a variant lets the next part of the program check what happened
before it tries to use the payload.

A class says "a value has *all* of these fields". An *enum* says the opposite: "a value is *exactly one*
of these alternatives". A traffic light is red, yellow or green, never two at once. A message is a quit
request, or some text, or a move to a position. A result is either a success carrying a value or a
failure carrying an error.

Each alternative of an enum is called a *variant*, and a variant can carry its own data. That makes
enums the right tool whenever a value can take one of several shapes. The partner of the enum is the
`match` statement, which looks at a value, works out which variant it is, and pulls the data out of
it. The compiler checks that your `match` handles every variant, so a case you forgot is a compile-time
error and not a surprise at run time.

## A first look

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

shapes = [Shape.Circle(1.0), Shape.Rect(2.0, 5.0), Shape.Empty]
total = 0.0
for s in shapes:
    total += s.area()
print(total)
```

Output:

```text
13.14159
```

Three things happen here:

* `class Shape(Enum):` declares an enum. Each indented line `Name: type` declares a variant: a
  `Circle` carries one `f64` (its radius), a `Rect` carries two (width and height), and `Empty` carries
  nothing (`None`).
* `Shape.Circle(1.0)`, `Shape.Rect(2.0, 5.0)` and `Shape.Empty` create values. All three have the type
  `Shape`, so they fit in one list.
* `match self:` inspects the value. Each `case` names a variant and gives names to the data inside it:
  in `case Shape.Circle(r)`, `r` is the radius. The first case that fits is the one that runs.

## Why not just use a class?

You could model the shapes with a class that has a `kind` field and every possible field:

```text
class Shape:
    kind: i64          # 0 = circle, 1 = rect, 2 = empty
    radius: f64
    width: f64
    height: f64
```

That works until it does not. Which fields are meaningful depends on `kind`, and nothing stops you from
reading `radius` of a rectangle. Adding a new kind means remembering to update every function that
looks at `kind`, and the compiler will not remind you. An enum makes the invalid states impossible to
build and the missing cases impossible to ignore:

* A `Rect` simply has no `radius`. The only way to read the width of a rectangle is to match it as a
  `Rect`.
* If you add a `Triangle` variant, every `match` over a `Shape` that does not cover it stops
  compiling, and the error names the variant you forgot. [Exhaustiveness and
  Downcasts](ch05-04-exhaustiveness-and-downcasts.md) shows this in action.

## Enums you already use

Two enums are built into every program, and now you know how they are made:

* `Option[T]` is either `Some(value)` or `Nothing`. It is how a value that might be absent is
  represented. See [Option](ch06-02-option.md).
* `Result[T, E]` is either `Ok(value)` or `Err(error)`. It is how a function reports that it might fail.
  See [Result and the try_ Method](ch06-03-result-and-try.md).

Both are ordinary enums written in Seto and matched with the same `match` statement you are about to
learn, which is also why error handling in Seto needs no special syntax.

## What this chapter covers

* [Defining Enums](ch05-01-defining-enums.md): variants with and without data, creating values, methods on
  enums, and enums inside other types.
* [Patterns in match](ch05-02-match-patterns.md): the `match` statement, the kinds of pattern, and how
  matching interacts with ownership.
* [Guards, Or-Patterns and Nested Patterns](ch05-03-guards-and-nested-patterns.md): extra conditions,
  alternatives that share a body, and looking inside payloads.
* [Exhaustiveness and Downcasts](ch05-04-exhaustiveness-and-downcasts.md): how the compiler proves that
  every case is handled, and how `match` takes apart a class hierarchy.

## Terms used in this chapter

| Term | Meaning |
|---|---|
| enum | a type whose values are exactly one of a fixed set of variants |
| variant | one alternative of an enum, such as `Shape.Circle` |
| payload | the data a variant carries, such as the radius of a circle |
| `match` | a statement that selects code by the shape of a value |
| pattern | the part after `case`, describing the shapes it accepts |
| arm | one `case` with its body |
| exhaustive | covering every possible value, which the compiler requires |

## Check your understanding

Model two possible outcomes of one operation as variants. Identify the data specific to each
outcome before deciding which payloads to attach.

## Summary

An enum is a value that is one of several variants, each of which may carry data. A `match` statement
takes such a value apart, with one arm per shape. Because the compiler insists that the arms cover every
variant, enums plus `match` turn "I forgot a case" into a compile error.
