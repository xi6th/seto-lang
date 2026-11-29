# Default Methods

A default method gives implementers a starting behavior they can share. An override is useful
when an individual type needs to do the same job differently. Run both types through the same
caller to see the choice take effect.

Sometimes a protocol can implement part of its own behaviour in terms of the rest. A `Speaker` that knows how
to `speak` also knows how to shout, because shouting is speaking plus an exclamation mark. Writing `shout`
once, in the protocol, saves every speaker from repeating it.

A method with a body in a protocol is a **default method**. A method without one (the body is `...`) is
**required**:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...                   # required

    def shout(self) -> str:                       # a default method
        return self.speak() + "!"

    def twice(self) -> str:                       # another default method
        return self.speak() + " " + self.speak()

class Dog(Speaker):
    def speak(self) -> str:
        return "woof"

d = Dog()
print(d.speak())
print(d.shout())
print(d.twice())
```

Output:

```text
woof
woof!
woof woof
```

`Dog` implements only the required `speak`. It gets `shout` and `twice` for free, and can call them on a
`Dog` directly. Inside the default methods, `self.speak()` calls whichever `speak` belongs to the actual
class of the object.

## Replacing a default

A class that wants different behaviour provides its own method with the same name and signature, and its
version wins:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

    def shout(self) -> str:
        return self.speak() + "!"

    def twice(self) -> str:
        return self.speak() + " " + self.speak()

class Dog(Speaker):
    def speak(self) -> str:
        return "woof"

class Robot(Speaker):
    def speak(self) -> str:
        return "beep"

    def shout(self) -> str:                       # overrides the default
        return "BEEP BEEP"

d = Dog()
r = Robot()
print(d.shout())
print(d.twice())
print(r.shout())
print(r.twice())
```

Output:

```text
woof!
woof woof
BEEP BEEP
beep beep
```

`Robot` replaces `shout` but keeps the default `twice`. And if `twice` called `self.shout()`, a `Robot`
would get its own `shout`: default methods always call the most specific version.

## Defaults need a declaration

A class that satisfies a protocol only implicitly, without naming it, is not changed by the protocol, so it
does not gain the default methods as methods of its own:

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

    def shout(self) -> str:
        return self.speak() + "!"

class Dog:
    def speak(self) -> str:
        return "woof"

d = Dog()
print(d.shout())
```

The compiler says:

```text
main.seto: error: line 12: Dog has no method 'shout'
    12 | print(d.shout())
       | ^^^^^^^^^^^^^^^^
```

The defaults are available as soon as the object is viewed *as the protocol*, because a protocol value
offers everything the protocol lists, defaults included:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

    def shout(self) -> str:
        return self.speak() + "!"

class Dog:
    def speak(self) -> str:
        return "woof"

s: Speaker = Dog()
print(s.shout())

def loud(x: ref[Speaker]) -> str:
    return x.shout()

print(loud(Dog()))
```

Output:

```text
woof!
woof!
```

The practical rule: **declare the protocol** (`class Dog(Speaker)`) when you want the defaults on the class
itself, and leave it implicit when you only need the class to be usable as the protocol.

## Defaults in the middle of a design

Default methods are a good way to keep a protocol small. A protocol with a dozen methods is a burden for
every class that wants to satisfy it; a protocol with two required methods and ten defaults built from
them is easy to satisfy and rich to use:

```seto
class Shape(Protocol):
    def width(self) -> f64: ...
    def height(self) -> f64: ...

    def area(self) -> f64:
        return self.width() * self.height()

    def is_square(self) -> bool:
        return self.width() == self.height()

    def describe(self) -> str:
        if self.is_square():
            return "square of area " + str(self.area())
        return "rectangle of area " + str(self.area())

class Rect(Shape):
    def __init__(self, w: f64, h: f64):
        self.w = w
        self.h = h

    def width(self) -> f64:
        return self.w

    def height(self) -> f64:
        return self.h

print(Rect(2.0, 3.0).describe())
print(Rect(2.0, 2.0).describe())
print(Rect(2.0, 3.0).area())
```

Output:

```text
rectangle of area 6.0
square of area 4.0
6.0
```

`Rect` writes two small methods and receives three more.

## Check your understanding

Run the default-method example with the default in place, then override it for one class.
Verify that instances of the other class still use the default.

## Summary

* A protocol method with a body is a default; one with `...` is required.
* Declaring a protocol (`class Cat(Speaker)`) gives the class the defaults as its own methods; a class that
  only has the required methods can still be used as the protocol, and defaults work through the
  protocol value.
* A class overrides a default by defining the method itself, and default methods call the most specific
  version of the other methods.
