# Generic Bounds

A bound says what a generic function can assume about its type parameter. Use the requirement
to explain why the function body can call a particular method even though the concrete type is
chosen at the call site.

[Generic functions](ch06-01-generic-functions-and-classes.md) accept any type for a type parameter, which is
too permissive when the body needs the type to *do* something. A **bound** requires a type parameter to
satisfy a protocol:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

    def shout(self) -> str:
        return self.speak() + "!"

class Dog(Speaker):
    def speak(self) -> str:
        return "woof"

class Cat(Speaker):
    def speak(self) -> str:
        return "meow"

def loud_one[T: Speaker](x: ref[T]) -> str:
    return x.shout()

def loud_all[T: Speaker](xs: ref[list[T]]) -> list[str]:
    out: list[str] = []
    for x in xs:
        out.append(x.shout())
    return out

print(loud_one(Dog()))
print(loud_one(Cat()))
print(loud_all([Dog(), Dog()]))
print(loud_all([Cat()]))
```

Output:

```text
woof!
meow!
['woof!', 'woof!']
['meow!']
```

`T: Speaker` reads "`T` is any type that satisfies `Speaker`". Inside the function the compiler knows that
`x` has `speak` and `shout`, because the bound promises them.

A bound is checked at each call. A class that does not satisfy the protocol is rejected, and the message
says what is missing:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

class Mute:
    n: i64

def loud[T: Speaker](x: ref[T]) -> str:
    return x.speak()

print(loud(Mute(1)))
```

The compiler says:

```text
main.seto: error: line 10: loud: T = Mute does not implement Speaker: missing speak
    10 | print(loud(Mute(1)))
       | ^^^^^^^^^^^^^^^^^^^^
```

Only classes can satisfy a protocol, so a number is rejected too:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

def loud[T: Speaker](x: T) -> str:
    return "x"

print(loud(5))
```

The compiler says:

```text
main.seto: error: line 7: loud: T = i64 does not implement Speaker (only classes can implement a protocol)
     7 | print(loud(5))
       | ^^^^^^^^^^^^^^
```

The bound must be a protocol, not an ordinary class:

```text
class Mute:
    n: i64

def f[T: Mute](x: T) -> i64:
    return 1

print(f(Mute(1)))
```

The compiler says:

```text
main.seto: error: line 7: the bound 'Mute' on T is not a protocol
     7 | print(f(Mute(1)))
       | ^^^^^^^^^^^^^^^^^
```

## What a bound is for

Without a bound, a generic body is checked separately for every type it is used with (see
[Generics are checked where they are used](ch06-01-generic-functions-and-classes.md#generics-are-checked-where-they-are-used)).
That even lets an unbounded function call methods, as long as each type that is actually used has them:

```seto
class Dog:
    def speak(self) -> str:
        return "woof"

def say[T](x: ref[T]) -> str:
    return x.speak()

print(say(Dog()))
```

Output:

```text
woof
```

It works, but the error for a type without `speak` appears *inside* `say`, as a statement about that type:

```text
def say[T](x: ref[T]) -> str:
    return x.speak()

print(say(5))
```

The compiler says:

```text
main.seto: error: line 2: i64 has no method 'speak'
     2 |     return x.speak()
       |     ^^^^^^^^^^^^^^^^
```

With the bound `T: Speaker` the same mistake is reported *at the call*, as "`T = i64` does not implement
`Speaker`". A bound is therefore a contract: it documents what the function needs, and it moves the error
to where the mistake was made.

## Several type parameters

Each type parameter has its own bound. They are independent, so `A` and `B` may be different classes:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def duet[A: Speaker, B: Speaker](a: ref[A], b: ref[B]) -> str:
    return a.speak() + " and " + b.speak()

print(duet(Dog(), Cat()))
print(duet(Dog(), Dog()))
```

Output:

```text
woof and meow
woof and woof
```

Whereas a single parameter used twice must be one type, as always:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def duet[T: Speaker](a: ref[T], b: ref[T]) -> str:
    return a.speak() + b.speak()

print(duet(Dog(), Cat()))
```

The compiler says:

```text
main.seto: error: line 15: conflicting types for T: Dog and Cat
    15 | print(duet(Dog(), Cat()))
       | ^^^^^^^^^^^^^^^^^^^^^^^^^
```

A type parameter has one bound. To require several capabilities, put all the methods in one protocol.

## Taking values, borrowing values

The parameter can take the value or borrow it, depending on what the function needs. A `ref[T]` parameter
borrows (the caller keeps the object); a plain `T` takes it:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

def consume[T: Speaker](x: T) -> str:
    return x.speak()

print(consume(Dog()))
```

Output:

```text
woof
```

## Bound or protocol value?

Both let one function work with many classes. They differ in how:

| | Generic bound `f[T: P](x: ref[T])` | Protocol value `f(x: ref[P])` |
|---|---|---|
| Which class? | known at compile time, one copy of `f` per class | decided at run time, one copy of `f` |
| Method calls | direct calls, no lookup | looked up through the object |
| Mixed classes in one list | no: all elements have the same `T` | yes: `list[P]` |
| Code size | grows with the number of classes used | one copy |
| Errors | at the call | at the conversion to `P` |

A list of mixed classes only works with the protocol value. Written as a bound, it has no single `T`:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def all_speak[T: Speaker](xs: ref[list[T]]) -> list[str]:
    out: list[str] = []
    for x in xs:
        out.append(x.speak())
    return out

print(all_speak([Dog(), Cat()]))
```

The compiler says:

```text
main.seto: error: line 18: cannot infer the type parameter T of all_speak; write all_speak[...](...)
    18 | print(all_speak([Dog(), Cat()]))
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

The same function over `list[Speaker]` accepts the mixture:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def all_speak(xs: ref[list[Speaker]]) -> list[str]:
    out: list[str] = []
    for x in xs:
        out.append(x.speak())
    return out

mixed: list[Speaker] = [Dog(), Cat(), Dog()]
print(all_speak(mixed))
```

Output:

```text
['woof', 'meow', 'woof']
```

A good rule: use a **bound** when the function works on objects of one class at a time, such as a helper
that is called in a hot loop, and a **protocol value** when the program has to handle several classes side
by side, as in a collection or a field.

## Check your understanding

Write the same requirement as a generic bound and as a protocol-typed parameter. Identify
where the concrete type is known in each design.

## Summary

* `def f[T: Protocol](...)` requires `T` to satisfy the protocol; the check is at the call, and the body
  may use the protocol's methods on `T`.
* Only classes can satisfy a protocol, and the bound has to be a protocol.
* Each type parameter has its own single bound.
* Bounds are resolved at compile time (a copy of the function per class); protocol values are resolved at
  run time. Mixed collections need protocol values.
