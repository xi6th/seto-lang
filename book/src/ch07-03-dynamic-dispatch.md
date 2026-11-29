# Protocol Values and Dynamic Dispatch

Picture a list of objects that all know how to describe themselves. As the loop visits each
item, the concrete object determines which implementation runs. The caller only needs the
common protocol.

A **protocol value** is a value whose type is a protocol: `Speaker`, `ref[Speaker]`, `mut[Counter]`,
`list[Speaker]`. It holds an object of *some* class that satisfies the protocol, and which class it is
can differ from one run of the program to the next, even from one moment to the next.

When you call a method on a protocol value, the program looks at the real class of the object at that
moment and runs that class's method. This is called **dynamic dispatch**.

## A variable that can hold any speaker

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

s: Speaker = Dog()
print(s.speak())
s = Cat()
print(s.speak())
```

Output:

```text
woof
meow
```

The variable `s` has the type `Speaker` throughout. The first call finds `Dog.speak`, the second
`Cat.speak`. The compiler cannot know which, so the choice is made at run time.

## Mixed collections

The list still has one element type, `Shape`, so each item promises the same area method. The
rectangle and circle supply their own implementations. Read the loop with that distinction in
mind and notice how it can sum the areas without checking each class.

The main use of protocol values is a collection of different classes. A plain list holds one type, but a
`list[Speaker]` can hold anything that speaks:

```seto
class Shape(Protocol):
    def area(self) -> f64: ...

class Rect:
    def __init__(self, w: f64, h: f64):
        self.w = w
        self.h = h

    def area(self) -> f64:
        return self.w * self.h

class Circle:
    def __init__(self, r: f64):
        self.r = r

    def area(self) -> f64:
        return 3.0 * self.r * self.r

def largest(shapes: ref[list[Shape]]) -> f64:
    best = 0.0
    for s in shapes:
        if s.area() > best:
            best = s.area()
    return best

shapes: list[Shape] = [Rect(2.0, 3.0), Circle(2.0), Rect(1.0, 1.0)]
print(largest(shapes))

total = 0.0
for s in shapes:
    total += s.area()
print(total)
```

Output:

```text
12.0
19.0
```

The annotation `list[Shape]` is what makes the list literal legal: without it there is no single type for
the elements.

## As parameters, fields and results

Protocol values can appear wherever a type can.

*As a parameter.* `ref[Speaker]` borrows any speaker; the caller keeps ownership, and a temporary can be
passed directly. A plain `Speaker` parameter would take ownership of the object.

*As a field.* A class can hold an object of any class that satisfies the protocol:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

class Kennel:
    def __init__(self):
        self.animals: list[Speaker] = []

    def add(self: mut[Kennel], a: Speaker):
        self.animals.append(a)

    def chorus(self) -> str:
        out = ""
        for a in self.animals:
            out += a.speak() + " "
        return out

k = Kennel()
k.add(Dog())
k.add(Cat())
k.add(Dog())
print(k.chorus())
```

Output:

```text
woof meow woof 
```

*As a result.* A function can decide at run time which class to hand back, and its callers only see the
protocol:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def pick(n: i64) -> Speaker:
    if n == 0:
        return Dog()
    return Cat()

print(pick(0).speak())
print(pick(1).speak())
```

Output:

```text
woof
meow
```

## Ownership of protocol values

A `Speaker` owns its object, just as a `list` owns its elements. When it goes out of scope the object is
destroyed, and the object's destructor `__del__` (see
[Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md)) runs:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return self.name + " woofs"

    def __del__(self):
        print("dropping " + self.name)

def visit():
    s: Speaker = Dog("rex")
    print(s.speak())
    print("leaving visit")

visit()
print("done")
```

Output:

```text
rex woofs
leaving visit
dropping rex
done
```

The destructor that runs is the one of the real class, `Dog.__del__`, even though `visit` only knows
`Speaker`. The same moves apply as everywhere: assigning an object to a protocol variable moves it, so the
original name cannot be used afterwards.

```text
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

d = Dog()
s: Speaker = d
print(s.speak())
print(d.speak())
```

The compiler says:

```text
main.seto: error: line 11: use of moved value 'd' (moved at line 9)
    11 | print(d.speak())
       | ^^^^^^^^^^^^^^^^
```

## Finding out which class it is

Most code should not need to ask which class a protocol value holds; that is what dynamic dispatch is for.
When you do need to, there are two tools.

`isinstance(value, Class)` tells whether the object is of that class (or a subclass), and
`isinstance(value, Protocol)` tells whether it satisfies a protocol:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return self.name + " woofs"

class Cat(Speaker):
    def speak(self) -> str:
        return "meow"

x: Speaker = Cat()
print(isinstance(x, Cat))
print(isinstance(x, Dog))
print(isinstance(x, Speaker))
print(isinstance(Dog("a"), Speaker))
```

Output:

```text
true
false
true
true
```

A `match` with class patterns checks the class and, in the same step, gives you the object's fields, as in
[Exhaustiveness and Downcasts](ch05-04-exhaustiveness-and-downcasts.md). A class pattern lists one name per
field, and a class with no fields is written with empty parentheses:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return self.name + " woofs"

class Cat(Speaker):
    def speak(self) -> str:
        return "meow"

class Robot:
    def speak(self) -> str:
        return "beep"

def kind(s: ref[Speaker]) -> str:
    match s:
        case Dog(n):
            return "dog named " + n
        case Cat():
            return "cat"
        case _:
            return "something else"

print(kind(Dog("fido")))
print(kind(Cat()))
print(kind(Robot()))
```

Output:

```text
dog named fido
cat
something else
```

## Static versus dynamic

Dynamic dispatch is a method call whose target is found while the program runs, so it costs a little more
than a direct call. In exchange, one function, one list or one field
serves many classes without being compiled again for each. When all you need is "this function works for any
class that satisfies the protocol", and the objects in a call are all of one class, a
[generic bound](ch07-04-generic-bounds.md) avoids the run-time lookup. The two are compared at the end of
that page.

## Check your understanding

Put two implementations in a collection of protocol values. Predict the order of the calls and
which implementation each element selects.

## Summary

* A protocol value (`Speaker`, `ref[Speaker]`, `list[Speaker]`) holds an object of any class that satisfies
  the protocol; its methods are chosen at run time (dynamic dispatch).
* It can be a variable, a parameter, a field, a list element or a return type.
* A protocol value owns its object; the object's own destructor runs when it goes away.
* `isinstance` and `match` with class patterns find out the real class when you need it.
