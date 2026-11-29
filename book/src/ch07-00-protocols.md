# Protocols

A protocol starts with the work a caller needs done. If two unrelated classes can both
describe themselves, write down the description method first. Their fields and how they
compute the result can stay specific to each class.

Different classes often do the same kind of thing. A `Dog` speaks, a `Cat` speaks and a `Robot` speaks; a
`Circle` and a `Rect` both have an area; a file and a network connection can both be closed. A function that
only needs "something that speaks" should not care which class it receives.

A **protocol** names such a group of capabilities. It lists methods, with their signatures, and any class
that has those methods *satisfies* the protocol. Functions can then be written against the protocol:

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat:
    def speak(self) -> str:
        return "meow"

def talk(s: ref[Speaker]) -> str:
    return "it says " + s.speak()

print(talk(Dog()))
print(talk(Cat()))
```

Output:

```text
it says woof
it says meow
```

`Speaker` lists one method, `speak`. `Dog` and `Cat` never mention `Speaker`; they simply have a `speak`
method with the right signature, and that is enough. `talk` accepts anything that satisfies `Speaker`.

Protocols give you two ways to write code that works for many classes:

* **Protocol values** (`ref[Speaker]`, `Speaker`, `list[Speaker]`) hold an object of *any* class that
  satisfies the protocol, decided while the program runs. This is *dynamic dispatch*, and it lets one list
  hold dogs, cats and robots together.
* **Generic bounds** (`def f[T: Speaker](...)`) require the type parameter to satisfy the protocol. The
  compiler produces a specialised copy for each class, so there is no run-time lookup.

## Protocol or base class?

Classes can also share behaviour through a [base class](ch04-05-inheritance.md): a `Dog` and a `Cat` could
both extend `Animal`, and a function could accept any `Animal`. Both tools let one function serve several
classes, and they are meant for different situations:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

class Dog(Animal):
    def speak(self) -> str:
        return self.name + " says woof"

class Fish(Animal):
    pass

def talk(a: ref[Animal]) -> str:
    return a.speak()

print(talk(Dog("rex")))
print(talk(Fish("nemo")))
```

Output:

```text
rex says woof
...
```

| | Base class | Protocol |
|---|---|---|
| What is shared | fields *and* method bodies | only a list of methods |
| How many | a class has one base class | a class can satisfy any number of protocols |
| Who must opt in | each class must extend the base | none: any class with the methods qualifies |
| Hierarchy | classes are related to each other | classes are unrelated, only the capability is shared |
| Typical use | "a Dog *is an* Animal", shared data and behaviour | "anything that can speak", a capability across unrelated types |

Use a base class when the classes really are variations of one thing and share state. Use a protocol when
the classes have nothing in common except what a function needs from them; in particular, when you want to
accept classes you did not write, or that already extend something else.

## What is in this chapter

* [Defining and Satisfying Protocols](ch07-01-defining-protocols.md): the syntax, the two ways a class
  satisfies a protocol, and the errors the compiler reports.
* [Default Methods](ch07-02-default-methods.md): methods a protocol provides itself, which classes can use
  or replace.
* [Protocol Values and Dynamic Dispatch](ch07-03-dynamic-dispatch.md): lists of mixed objects, fields,
  return values, ownership, and checking which class an object is.
* [Generic Bounds](ch07-04-generic-bounds.md): constraining type parameters, and when to prefer a bound to a
  protocol value.

## Check your understanding

List the operations a caller needs from two unrelated classes. Use that list to decide what a
protocol should require.
