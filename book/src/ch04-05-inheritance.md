# Inheritance and Virtual Methods

When a derived object comes into being, its base fields need initial values too. Trace the
constructor call from the derived class to `super()`, then trace a virtual call in the other
direction to see where the method implementation comes from.

Sometimes one class is a more specific version of another. A dog is an animal; a savings account is an
account. *Inheritance* lets you write the general class once and then define the specific class as an
extension of it. The new class, the *subclass*, gets all the fields and methods of the *base class*
without repeating them, and may add to them or change them.

You name the base class in parentheses after the new class:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

    def intro(self) -> str:
        return self.name + " says " + self.speak()

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

class Cat(Animal):
    def speak(self) -> str:
        return "meow"

print(Animal("generic").intro())
print(Dog("rex").intro())
print(Cat("tom").intro())
```

Output:

```text
generic says ...
rex says woof
tom says meow
```

`Dog` has no `__init__` and no `intro` of its own, yet `Dog("rex")` works and `.intro()` is available:
both were inherited from `Animal`. `Dog` defines only what is different, its own `speak`.

Seto supports **single inheritance**: a class has at most one base class. A chain is fine (`Puppy` can
inherit from `Dog`, which inherits from `Animal`), but a class cannot name two bases. The compiler says so:

```text
class A:
    x: i64

class B:
    y: i64

class C(A, B):
    z: i64
```

The compiler stops with:

```text
prog.seto: error: line 7: a class can have only one base class (the others must be protocols)
     7 | class C(A, B):
       | ^^^^^^^^^^^^^^
```

(The "others must be protocols" in the message refers to [protocols](ch07-00-protocols.md), which a class
can list in addition to one base class.)

## Fields are inherited

A subclass has every field of its base class plus its own. When the constructor is generated from
declared fields, the base class's fields come first:

```seto
class Animal:
    name: str
    legs: i64 = 4

class Dog(Animal):
    tricks: i64 = 0

class Puppy(Dog):
    age: i64 = 1

print(Animal("a"))
print(Dog("d", 4, 3))
print(Puppy("p"))
print(Puppy("p", 4, 2, 7))

d = Dog(name="x", tricks=5)
print(d.name, d.legs, d.tricks)
```

Output:

```text
Animal(name='a', legs=4)
Dog(name='d', legs=4, tricks=3)
Puppy(name='p', legs=4, tricks=0, age=1)
Puppy(name='p', legs=4, tricks=2, age=7)
x 4 5
```

A `Puppy` is a `Dog` is an `Animal`, so a `Puppy` has `name`, `legs`, `tricks` and `age`, in that order.

A subclass may not redeclare a field of its base. There would be two different fields with one name, and
the compiler refuses that:

```text
class Animal:
    name: str

class Dog(Animal):
    name: str
```

The compiler stops with:

```text
prog.seto: error: line 4: field 'name' is already defined in Animal
     4 | class Dog(Animal):
       | ^^^^^^^^^^^^^^^^^^
```

## Calling the base constructor with super()

When a subclass writes its own `__init__`, it usually wants to run the base class's `__init__` first, to
set up the inherited fields. `super()` stands for the base class, so `super().__init__(...)` calls it:

```seto
class Animal:
    def __init__(self, name: str, legs: i64 = 4):
        self.name = name
        self.legs = legs

class Dog(Animal):
    def __init__(self, name: str, tricks: i64):
        super().__init__(name)
        self.tricks = tricks

class Bird(Animal):
    def __init__(self, name: str):
        super().__init__(name, 2)

d = Dog("rex", 3)
b = Bird("tweety")
print(d)
print(b)
```

Output:

```text
Dog(name='rex', legs=4, tricks=3)
Bird(name='tweety', legs=2)
```

`Dog.__init__` has different parameters from `Animal.__init__`: it takes `tricks` too. That is allowed;
constructors are free to differ. (Ordinary methods are not; see the next section.) The compiler checks
that `super()` is meaningful:

```text
class Rock:
    n: i64

    def f(self) -> i64:
        return super().f()
```

The compiler stops with:

```text
prog.seto: error: line 5: Rock has no base class, so super() has nothing to call
     5 |         return super().f()
       |         ^^^^^^^^^^^^^^^^^^
```

```text
class Animal:
    name: str

class Dog(Animal):
    def f(self) -> i64:
        return super().nothing()
```

The compiler stops with:

```text
prog.seto: error: line 6: Animal has no method 'nothing'
     6 |         return super().nothing()
       |         ^^^^^^^^^^^^^^^^^^^^^^^^
```

## Overriding methods

A subclass replaces an inherited method by defining one with the same name. `Dog.speak` and `Cat.speak`
above override `Animal.speak`. An override must keep the method's *signature*: the same parameters and the
same return type. Anything else would break code that calls the method through the base class:

```text
class Animal:
    name: str

    def speak(self, loud: bool) -> str:
        return "a"

class Dog(Animal):
    def speak(self) -> str:
        return "d"
```

The compiler stops with:

```text
prog.seto: error: line 8: Dog.speak overrides Animal.speak with a different signature
     8 |     def speak(self) -> str:
       |     ^^^^^^^^^^^^^^^^^^^^^^^
```

An override can still use the base class's version with `super()`:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

class Puppy(Dog):
    def speak(self) -> str:
        return "yip (" + super().speak() + ")"

print(Puppy("bit").speak())
```

Output:

```text
yip (woof)
```

## Virtual methods

Here is the central idea. A variable of type `Animal` may hold a `Dog`, because a dog is an animal. When
you call `a.speak()`, which `speak` runs: the one in `Animal` or the one in `Dog`? In Seto the answer is
always: **the one belonging to the object's real class**. Methods are *virtual*. The type written in
the code limits which methods you may *name*; the object decides which one *runs*.

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

    def intro(self) -> str:
        return self.name + " says " + self.speak()

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

class Cat(Animal):
    def speak(self) -> str:
        return "meow"

def talk(a: ref[Animal]) -> str:
    return a.intro()

zoo: list[Animal] = [Animal("generic"), Dog("rex"), Cat("tom")]
for a in zoo:
    print(talk(a))
```

Output:

```text
generic says ...
rex says woof
tom says meow
```

`talk` was written knowing only about `Animal`, and it works unchanged for dogs and cats. Look at `intro`:
it lives in `Animal`, but it calls `self.speak()`, and for a `Dog` object that reaches `Dog.speak`. A base
class can therefore define the *outline* of an operation (`intro`) and let subclasses supply the
detail (`speak`). New subclasses can be added later without touching `talk` or `intro`.

A subclass object can be used wherever its base class is expected: passed to a `ref[Animal]` parameter,
stored in a `list[Animal]`, assigned to an `Animal` variable. The object keeps its real class even
when copied:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

d = Dog("fido")
x: Animal = d.clone()
print(x.speak())
```

Output:

```text
woof
```

### The base type limits what you can name

The other direction is not automatic. A variable declared `Animal` only promises the methods of
`Animal`. Even if it holds a `Dog`, you cannot call a method that only `Dog` has, and you cannot assign
an `Animal` to a variable declared `Dog`:

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

    def fetch(self) -> str:
        return "ball"

a: Animal = Dog("x", 1)
print(a.fetch())
```

The compiler stops with:

```text
prog.seto: error: line 11: Animal has no method 'fetch'
    11 | print(a.fetch())
       | ^^^^^^^^^^^^^^^^
```

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

d: Dog = Animal("x")
```

The compiler stops with:

```text
prog.seto: error: line 7: 'd' is declared Dog, cannot assign Animal
     7 | d: Dog = Animal("x")
       | ^^^^^^^^^^^^^^^^^^^^
```

To get at the subclass part of an object you ask which class it really is, either with `isinstance` or,
better, with a `match` that also binds the fields. See [Exhaustiveness and
Downcasts](ch05-04-exhaustiveness-and-downcasts.md).

## Checking the class with isinstance

`isinstance(object, Class)` is true when the object's real class is `Class` or a subclass of it:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

class Dog(Animal):
    pass

class Puppy(Dog):
    pass

zoo: list[Animal] = [Animal("a"), Dog("d"), Puppy("p")]
for a in zoo:
    print(a.name, isinstance(a, Animal), isinstance(a, Dog), isinstance(a, Puppy))
```

Output:

```text
a true false false
d true true false
p true true true
```

Each row reads: is it an animal, a dog, a puppy. The `Puppy` is all three; the `Dog` is a dog and an
animal; the plain `Animal` only an animal.

`isinstance` does not change the *type* the compiler sees. After `if isinstance(a, Dog):` the variable is
still an `Animal`, so `a.fetch()` is still rejected. That is why the `match` form is preferred.

The compiler also refuses questions that can never be true, and a second argument that is not a class:

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

class Rock:
    n: i64

r = Rock(1)
print(isinstance(r, Dog))
```

The compiler stops with:

```text
prog.seto: error: line 11: a Rock can never be a Dog
    11 | print(isinstance(r, Dog))
       | ^^^^^^^^^^^^^^^^^^^^^^^^^
```

## Class methods and inheritance

A `@classmethod` receives `cls`, the class it was called on. Called on a subclass, it builds the
subclass:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def speak(self) -> str:
        return "..."

    @classmethod
    def named(cls, name: str) -> Animal:
        return cls(name)

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

class Cat(Animal):
    def speak(self) -> str:
        return "meow"

print(Animal.named("a").speak())
print(Dog.named("d").speak())
print(Cat.named("c").speak())
```

Output:

```text
...
woof
meow
```

One catch: `cls(name)` assumes every subclass can be built with the same arguments as the class that
wrote it. If a subclass changes `__init__`, the compiler notices when you call the factory on it:

```text
class Animal:
    def __init__(self, name: str):
        self.name = name

    @classmethod
    def named(cls, name: str) -> Animal:
        return cls(name)

class Pup(Animal):
    def __init__(self, name: str, age: i64):
        super().__init__(name)
        self.age = age

x = Pup.named("p")
```

The compiler stops with:

```text
prog.seto: error: line 14: Pup.__init__ takes different parameters than Animal.__init__, but Animal.named builds its instances with cls(...)
    14 | x = Pup.named("p")
       | ^^^^^^^^^^^^^^^^^^
```

## Inherited properties and operators

Everything in a class is inherited: properties, setters, static and class methods, and special
methods. A subclass of a class that defines `__eq__` and `__add__` gets them, and a subclass object works
as an operand:

```seto
@dataclass
class Base:
    id: i64
    label: str = "base"

    @property
    def tag(self) -> str:
        return self.label + "#" + str(self.id)

    def __eq__(self, other: Base) -> bool:
        return self.id == other.id

    def __add__(self, other: Base) -> i64:
        return self.id + other.id

@dataclass
class Derived(Base):
    extra: f64 = 1.5

b = Base(1)
d = Derived(2)
e = Derived(3, "named", 2.0)
print(e.tag)
print(b + d)
print(b == Derived(1))
print(b == d)
```

Output:

```text
named#3
3
true
false
```

## Destructors in a hierarchy

A `__del__` method runs when an object is freed (see
[Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md)). A subclass that defines its own
`__del__` replaces the base class's, so it should call `super().__del__()` if the base class's cleanup
still has to happen:

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name

    def __del__(self):
        print("free " + self.name)

class Bird(Animal):
    def __del__(self):
        print("bird gone")
        super().__del__()

def scope():
    b = Bird("tweety")
    print("in scope")

scope()
print("after")
```

Output:

```text
in scope
bird gone
free tweety
after
```

## What inheritance cannot do

* **Multiple inheritance** is not supported. Combine behaviors with [protocols](ch07-00-protocols.md).
* A class cannot inherit from an *enum*, from itself through a cycle, or from a class that does not
  exist. The compiler reports each case:

```text
class E(Enum):
    A: None

class C(E):
    x: i64
```

The compiler stops with:

```text
prog.seto: error: line 4: 'C' cannot inherit from the enum 'E'
     4 | class C(E):
       | ^^^^^^^^^^^
```

```text
class A(B):
    x: i64

class B(A):
    y: i64
```

The compiler stops with:

```text
prog.seto: error: line 1: 'A' inherits from itself
     1 | class A(B):
       | ^^^^^^^^^^^
```

```text
class A(Nope):
    x: i64
```

The compiler stops with:

```text
prog.seto: error: line 1: the base 'Nope' of 'A' is not defined
     1 | class A(Nope):
       | ^^^^^^^^^^^^^^
```

* A list is not covariant: a `list[Dog]` is not a `list[Animal]`, because code holding the second type
  could append a `Cat` to what is really a list of dogs. Put your dogs in a `list[Animal]` from the
  start:

```text
class Animal:
    name: str

class Dog(Animal):
    tricks: i64

def total(xs: ref[list[Animal]]) -> i64:
    return len(xs)

dogs: list[Dog] = []
print(total(dogs))
```

The compiler stops with:

```text
prog.seto: error: line 11: total expects ref[list[Animal]], got list[Dog]
    11 | print(total(dogs))
       | ^^^^^^^^^^^^^^^^^^
```

## Check your understanding

Create an instance of the derived class and trace its constructor into the base constructor.
For an overridden virtual method, identify the implementation that runs through a base-typed
value.

## Summary

* `class Dog(Animal):` makes `Dog` inherit all fields and methods of `Animal`; there is exactly one base
  class.
* Base fields come first in the generated constructor, and a subclass cannot redeclare them.
* `super().__init__(...)` runs the base constructor; `super().method()` runs the base class's version of
  a method.
* An override must have the same signature as the method it replaces.
* Methods are virtual: a call runs the method of the object's real class, even through a base-class
  variable, parameter or list.
* A base-typed variable may only name base-class methods; `isinstance` reports the real class, and a
  `match` is the way to use subclass fields and methods.
* Class methods build the class they were called on; properties, operators and destructors are inherited.
