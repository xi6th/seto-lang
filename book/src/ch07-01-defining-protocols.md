# Defining and Satisfying Protocols

When a type fails to satisfy a protocol, compare the signatures line by line. The name might
match while a parameter type, the return type or the receiver still disagrees.

## Defining a protocol

A protocol is a class whose base is `Protocol`. Its body lists methods. A method that every implementing
class must provide has no body; the body is written as `...`:

```seto
class Shape(Protocol):
    def area(self) -> f64: ...
    def name(self) -> str: ...
```

`Shape` now describes anything with two methods: `area`, which takes nothing and returns an `f64`, and
`name`, which returns a `str`. The first parameter, `self`, stands for the object, and everything else in the
signature has to match exactly: a class whose `area` returned an `i64`, or took an extra
argument, would not satisfy `Shape`.

A protocol is a list of *behaviour*. It cannot list fields, it cannot be created, and it cannot be generic:

```text
class Greeter(Protocol):
    name: str
```

The compiler says:

```text
main.seto: error: line 2: a Protocol lists methods, not fields
     2 |     name: str
       |     ^^^^^^^^^
```

```text
class Greeter(Protocol):
    def greet(self) -> str: ...

g = Greeter()
```

The compiler says:

```text
main.seto: error: line 4: 'Greeter' is a protocol and cannot be created; make a class that implements it
     4 | g = Greeter()
       | ^^^^^^^^^^^^^
```

## Satisfying a protocol, implicitly

The simplest way for a class to satisfy a protocol is to have the methods. Nothing else is required, so
classes written before the protocol existed, or in another module, can be used with it:

```seto
class Shape(Protocol):
    def area(self) -> f64: ...
    def name(self) -> str: ...

class Square:
    def __init__(self, side: f64):
        self.side = side

    def area(self) -> f64:
        return self.side * self.side

    def name(self) -> str:
        return "square"

class Circle:
    def __init__(self, r: f64):
        self.r = r

    def area(self) -> f64:
        return 3.14159 * self.r * self.r

    def name(self) -> str:
        return "circle"

def describe(s: ref[Shape]) -> str:
    return s.name() + " with area " + str(s.area())

print(describe(Square(2.0)))
print(describe(Circle(1.0)))
```

Output:

```text
square with area 4.0
circle with area 3.14159
```

Neither `Square` nor `Circle` says anything about `Shape`. The compiler checks, at the place where a
`Square` is used as a `Shape`, that it has `area` and `name` with matching signatures.

## Satisfying a protocol, explicitly

A class can also *declare* that it implements a protocol by listing it as a base:

```seto
class Greeter(Protocol):
    def greet(self) -> str: ...

class English(Greeter):
    def greet(self) -> str:
        return "hello"

class French(Greeter):
    def greet(self) -> str:
        return "bonjour"

def welcome(g: ref[Greeter]):
    print(g.greet())

welcome(English())
welcome(French())
g: Greeter = French()
print(g.greet())
```

Output:

```text
hello
bonjour
bonjour
```

Declaring has two effects. The compiler checks the class **right at its definition**, so a missing method
is reported where the class is written rather than where it is first used. And the class receives the
protocol's [default methods](ch07-02-default-methods.md), which classes that satisfy it only implicitly do
not.

### Declaring checks the class

If a declared class lacks a method, the error is on the class:

```text
class Greeter(Protocol):
    def greet(self) -> str: ...

class Bad(Greeter):
    n: i64
```

The compiler says:

```text
main.seto: error: line 4: Bad does not implement Greeter: missing greet
     4 | class Bad(Greeter):
       | ^^^^^^^^^^^^^^^^^^^
```

A method with the right name but a different signature does not count, and the message says so:

```text
class Greeter(Protocol):
    def greet(self) -> str: ...

class Wrong(Greeter):
    def greet(self) -> i64:
        return 1
```

The compiler says:

```text
main.seto: error: line 4: Wrong does not implement Greeter: missing greet (it has a different signature)
     4 | class Wrong(Greeter):
       | ^^^^^^^^^^^^^^^^^^^^^
```

### Using an unsatisfied class

A class that merely lacks the methods is rejected where it is used as the protocol:

```text
class Greeter(Protocol):
    def greet(self) -> str: ...

class Mute:
    n: i64

g: Greeter = Mute(1)
```

The compiler says:

```text
main.seto: error: line 7: 'g' is declared Greeter, cannot assign Mute
     7 | g: Greeter = Mute(1)
       | ^^^^^^^^^^^^^^^^^^^^
```

And a protocol value offers only the methods the protocol lists, whatever class is behind it:

```text
class Greeter(Protocol):
    def greet(self) -> str: ...

class English(Greeter):
    def greet(self) -> str:
        return "hello"

g: Greeter = English()
print(g.shout())
```

The compiler says:

```text
main.seto: error: line 9: Greeter has no method 'shout'
     9 | print(g.shout())
       | ^^^^^^^^^^^^^^^^
```

## Methods that change the object

A protocol method can require a mutable receiver, with the same `mut[...]` spelling used for classes:

```seto
class Counter(Protocol):
    def bump(self: mut[Counter]) -> i64: ...

class Tally:
    def __init__(self):
        self.n = 0

    def bump(self: mut[Tally]) -> i64:
        self.n += 1
        return self.n

def twice(c: mut[Counter]) -> i64:
    c.bump()
    return c.bump()

t = Tally()
print(twice(t))
print(twice(t))
print(t.n)
```

Output:

```text
2
4
4
```

`twice` takes a `mut[Counter]`, a mutable borrow of any counter. Calling it with `t` lends `t` out for the
duration of the call, and afterwards `t` still has the changes. Methods that only look at the object keep
the plain `self`.

## Several protocols, and a base class

A class has at most one base class, and it may also declare any number of protocols after it:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Mover(Protocol):
    def move(self) -> i64: ...

class Animal:
    def __init__(self, name: str):
        self.name = name

    def move(self) -> i64:
        return 1

class Dog(Animal, Speaker, Mover):
    def speak(self) -> str:
        return self.name + " woofs"

class Robot(Speaker, Mover):
    def __init__(self):
        self.charge = 5

    def speak(self) -> str:
        return "beep"

    def move(self) -> i64:
        return self.charge

def talk(s: ref[Speaker]) -> str:
    return s.speak()

def travel(m: ref[Mover]) -> i64:
    return m.move()

d = Dog("rex")
r = Robot()
print(talk(d))
print(talk(r))
print(travel(d))
print(travel(r))
```

Output:

```text
rex woofs
beep
1
5
```

`Dog` takes its `move` from the base class `Animal` and provides `speak` itself; together they satisfy both
protocols. See [Inheritance and Virtual Methods](ch04-05-inheritance.md) for base classes.

A protocol itself cannot have other bases, so protocols are not combined by inheritance:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

class Named(Protocol):
    def name(self) -> str: ...

class Both(Speaker, Named, Protocol):
    def intro(self) -> str:
        return self.name() + ": " + self.speak()
```

The compiler says:

```text
main.seto: error: line 7: an Enum or Protocol cannot have other base classes
     7 | class Both(Speaker, Named, Protocol):
       | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

When a function needs several capabilities, give it one protocol that lists all the methods it uses, or
take the objects as separate parameters.

## Methods with parameters

Protocol methods may take parameters like any other method, and the signature must match including them:

```seto
class Scaler(Protocol):
    def scale(self, by: i64) -> i64: ...

class Doubler:
    def scale(self, by: i64) -> i64:
        return by * 2

class Adder:
    def __init__(self, n: i64):
        self.n = n

    def scale(self, by: i64) -> i64:
        return by + self.n

def apply(s: ref[Scaler], v: i64) -> i64:
    return s.scale(v)

print(apply(Doubler(), 5))
print(apply(Adder(3), 5))
```

Output:

```text
10
8
```

## Check your understanding

Add a second class with the same required method and use it with the same caller. Compare the
signatures, including the receiver, before comparing the method bodies.

## Summary

* A protocol is `class Name(Protocol):` with method signatures whose bodies are `...`. It has no fields,
  cannot be created, and cannot be generic or inherit from other classes.
* A class satisfies a protocol by having matching methods (implicitly), or by listing the protocol as a
  base class (explicitly), which also checks it at the definition and gives it the default methods.
* Signatures must match exactly; the compiler's messages name the missing or mismatched method.
* A protocol value can only be used through the methods the protocol lists.
