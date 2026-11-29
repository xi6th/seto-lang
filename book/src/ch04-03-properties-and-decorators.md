# Properties and Decorators

If a value such as area can be computed from fields you already store, a property gives
callers a name for it. Change one underlying field and the next read can reflect the change
without keeping a second stored value in sync.

A *decorator* is a line that starts with `@` and sits directly above a method or class. It tells the
compiler something about the definition that follows. You have already met two, `@staticmethod` and
`@classmethod`, in [Methods and self](ch04-02-methods.md). This page covers the rest:
`@property` and its setter, and `@dataclass`.

The decorators Seto knows are:

| Decorator | Goes on | Meaning |
|---|---|---|
| `@property` | a method | the method is read like a field, with no parentheses |
| `@name.setter` | a method | the method runs when the property is assigned to |
| `@staticmethod` | a method | a function with no object |
| `@classmethod` | a method | a function that receives the class as `cls` |
| `@dataclass` | a class | marks a class that is just data (see the end of this page) |

Any other name is an error, so a typo cannot silently change what a method does:

```text
class C:
    @memoize
    def f(self) -> i64:
        return 1
```

The compiler stops with:

```text
prog.seto: error: line 2: unknown decorator @memoize
     2 |     @memoize
       |     ^^^^^^^^
```

## Properties

A property looks like a field to the code that uses it, but its value is computed by a method each time
it is read. That lets a class offer a value that is always consistent with its data, and lets you change
how it is computed later without changing any caller.

```seto
class Rectangle:
    def __init__(self, width: i64, height: i64):
        self.width = width
        self.height = height

    @property
    def area(self) -> i64:
        return self.width * self.height

    @property
    def description(self) -> str:
        return str(self.width) + " by " + str(self.height)

r = Rectangle(3, 4)
print(r.area)
print(r.description)
r.width = 10
print(r.area)
```

Output:

```text
12
3 by 4
40
```

`r.area` is written like reading a field: no parentheses. Every read runs the method, so after
`r.width = 10` the area is 40 with no extra work. The property is not stored anywhere; there is no
`area` field in the object.

The getter method takes only `self` and must return a value. A getter that takes other parameters, or
returns nothing, is not a property:

```text
class C:
    n: i64

    @property
    def v(self, k: i64) -> i64:
        return 1
```

The compiler stops with:

```text
prog.seto: error: line 5: a @property takes only self and must return a value
     5 |     def v(self, k: i64) -> i64:
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

Properties are read-only unless you also write a setter, and the compiler says so when you try to
assign to one:

```text
class C:
    def __init__(self):
        self.n = 1

    @property
    def v(self) -> i64:
        return self.n

c = C()
c.v = 5
```

The compiler stops with:

```text
prog.seto: error: line 10: the property 'v' is read-only (it has no setter)
    10 | c.v = 5
       | ^^^^^^^
```

### Setters

A setter is a second method with the same name, decorated `@name.setter`, that takes the new value. It
receives `self` mutably, because assigning to the property changes the object:

```seto
class Thermostat:
    def __init__(self, target: i64):
        self.target = target

    @property
    def level(self) -> i64:
        return self.target

    @level.setter
    def level(self: mut[Thermostat], v: i64):
        if v < 10:
            self.target = 10
        elif v > 30:
            self.target = 30
        else:
            self.target = v

t = Thermostat(20)
print(t.level)
t.level = 5
print(t.level)
t.level = 99
print(t.level)
t.level += 3
print(t.level)
```

Output:

```text
20
10
30
30
```

The setter above *validates*: whatever you assign, the stored value stays between 10 and 30. This is the
main reason to prefer a property over a bare field. Code that assigns `t.level = 99` looks the same as
code that sets a field, yet the class keeps control. `t.level += 3` works too; it reads the property,
adds, and writes the result back through the setter.

A setter without a getter has nothing to be the setter *of*, and a property may not share its name with a
real field:

```text
class C:
    n: i64

    @v.setter
    def v(self, x: i64):
        pass
```

The compiler stops with:

```text
prog.seto: error: the setter C.v has no @property getter
```

```text
class C:
    def __init__(self):
        self.n = 1

    @property
    def n(self) -> i64:
        return 2
```

The compiler stops with:

```text
prog.seto: error: the property C.n has the same name as a field
```

### Properties are ordinary methods underneath

Because a property's getter is a method taking `self`, it is a read-only method, and the usual rules
about borrowing apply. You can read a property through a `ref[...]` parameter, since reading does not
change anything:

```seto
class Rectangle:
    def __init__(self, width: i64, height: i64):
        self.width = width
        self.height = height

    @property
    def area(self) -> i64:
        return self.width * self.height

def report(r: ref[Rectangle]) -> str:
    return "area " + str(r.area)

print(report(Rectangle(5, 6)))
```

Output:

```text
area 30
```

Only a setter needs `mut[...]`, because only a setter changes the object.

## Decorators go directly above a definition

A decorator has to be followed by a method definition. A decorator in front of a field is an error:

```text
class C:
    x: i64

    @property
    y: i64
```

The compiler stops with:

```text
prog.seto: error: line 4: a decorator must be followed by a method
     4 |     @property
       |     ^^^^^^^^^
```

And among the class-level decorators only `@dataclass` exists. Using a method decorator on a class
stops the compiler:

```text
@staticmethod
class C:
    x: i64
```

The compiler stops with:

```text
prog.seto: error: line 1: only @dataclass can decorate a class, and the other decorators are for methods
     1 | @staticmethod
       | ^^^^^^^^^^^^^
```

## @dataclass

`@dataclass` marks a class whose purpose is to hold data. It is accepted above a class definition:

```seto
@dataclass
class Item:
    name: str
    qty: i64 = 1
    price: f64 = 0.5

    def total(self) -> f64:
        return f64(self.qty) * self.price

pen = Item("pen")
book = Item("book", 2, 12.0)
cup = Item("cup", price=3.0)
print(pen)
print(book.total())
print(cup)
print(pen == Item("pen"))
```

Output:

```text
Item(name='pen', qty=1, price=0.5)
24.0
Item(name='cup', qty=1, price=3.0)
true
```

In Seto the features people associate with a data class are already part of every class that declares its
fields: the constructor takes the fields in order with defaults, the class prints its contents, `==`
compares field by field, and `.clone()` copies. So `@dataclass` does not change what the compiler
produces; the same class without it behaves identically. Use it as documentation, to tell the reader
"this class is plain data".

It also works with [inheritance](ch04-05-inheritance.md). A subclass declared with `@dataclass` adds its
own fields after the fields of its base:

```seto
@dataclass
class Base:
    id: i64
    label: str = "base"

@dataclass
class Derived(Base):
    extra: f64 = 1.5

print(Base(1))
print(Derived(2))
print(Derived(3, "named", 2.0))
```

Output:

```text
Base(id=1, label='base')
Derived(id=2, label='base', extra=1.5)
Derived(id=3, label='named', extra=2.0)
```

The constructor of `Derived` takes the base fields first (`id`, `label`) and then its own (`extra`).

## Check your understanding

Use a property for a value derived from two fields. Change one field and read the property
again to see how it reflects the current object state.

## Summary

* A decorator is an `@name` line above a method or class. Only `property`, `name.setter`, `staticmethod`,
  `classmethod` (on methods) and `dataclass` (on classes) exist; anything else is an error.
* A `@property` is a read-only method that is used like a field: no parentheses, computed on every
  read. Its getter takes only `self` and returns a value.
* A `@name.setter` makes the property assignable, receives `self: mut[...]`, and is the place to
  validate. `+=` on a property reads it and writes it back through the setter.
* A property cannot share a name with a field, and a setter needs a getter.
* `@dataclass` is accepted on classes and documents that a class is plain data. Constructors with
  defaults, printing, `==` and `.clone()` come with every class anyway.
