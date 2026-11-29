# Defining Classes

Walk through the constructor as if you were making the first object by hand. What has been
assigned by the time the constructor finishes? That mental check makes a missing
initialization easier to spot when you add a field later.

There are two ways to say what an object contains. You can *declare its fields* and let the compiler
write the constructor, or you can *write `__init__`* yourself and let the compiler work out the fields
from what the constructor assigns. Both produce the same kind of object. This page covers both, and
then shows how to read, change, compare and copy the result.

## Declaring fields

The shortest class is a list of fields, each written as `name: type`:

```seto
class Point:
    x: i64
    y: i64

p = Point(3, 4)
print(p)
print(p.x + p.y)
p.x = 10
print(p)
```

Output:

```text
Point(x=3, y=4)
7
Point(x=10, y=4)
```

With no `__init__`, the compiler writes a constructor that takes one argument per field, in the order
the fields are declared. `Point(3, 4)` creates a point with `x` equal to 3 and `y` equal to 4. Fields
are read and written with a dot: `p.x`, `p.x = 10`.

Printing an object shows its class name and every field. You did not have to write any code for that.

### Keyword arguments

Arguments can be given by name, in any order, so a call documents itself:

```seto
class Point:
    x: i64
    y: i64

a = Point(x=1, y=2)
b = Point(y=7, x=5)
c = Point(9, y=0)
print(a)
print(b)
print(c)
```

Output:

```text
Point(x=1, y=2)
Point(x=5, y=7)
Point(x=9, y=0)
```

You can mix the two styles, but positional arguments must come first, just like in a function call.

### Default values

A field can have a default. The constructor then makes that argument optional:

```seto
class Tag:
    name: str
    level: i64 = 1
    visible: bool = True

print(Tag("draft"))
print(Tag("final", 3))
print(Tag("hidden", visible=False))
print(Tag(level=9, name="urgent"))
```

Output:

```text
Tag(name='draft', level=1, visible=true)
Tag(name='final', level=3, visible=true)
Tag(name='hidden', level=1, visible=false)
Tag(name='urgent', level=9, visible=true)
```

Fields that have defaults must come *after* the fields that do not, because positional arguments are
filled in from the left. The compiler checks this:

```text
class Tag:
    level: i64 = 1
    name: str
```

The compiler stops with:

```text
prog.seto: error: line 3: field 'name' without a default follows one with a default
     3 |     name: str
       |     ^^^^^^^^^
```

Defaults must be constants such as numbers, strings and booleans; they cannot be computed from
variables.

### An empty class

A class body may be just `pass`. Such a class has no fields, which is occasionally useful as a marker or
as a base class (see [Inheritance](ch04-05-inheritance.md)):

```seto
class Marker:
    pass

m = Marker()
print(m)
```

Output:

```text
Marker()
```

## Writing `__init__`

Declaring fields is perfect for plain data. When construction needs a little work (computing a field,
setting up an empty list, using a different parameter list than the fields) you write `__init__`
yourself:

```seto
class Library:
    def __init__(self, name: str):
        self.name = name
        self.books: list[str] = []
        self.open = True
        self.visits = 0

    def add(self: mut[Library], title: str):
        self.books.append(title)

lib = Library("central")
lib.add("dune")
lib.add("emma")
lib.visits += 1
print(lib)
print(len(lib.books), lib.open, lib.visits)
```

Output:

```text
Library(name='central', books=['dune', 'emma'], open=true, visits=1)
2 true 1
```

There is no list of fields at the top of this class. The compiler reads `__init__` and finds four
assignments to `self`, so `Library` has four fields: `name`, `books`, `open` and `visits`.

### Where field types come from

Every field has a type, and the type is never guessed at run time. The compiler learns it from the
assignment itself:

| Assignment | Field type | Because |
|---|---|---|
| `self.name = name` | `str` | the parameter `name` is declared `str` |
| `self.open = True` | `bool` | the value is a boolean |
| `self.visits = 0` | `i64` | an integer literal is an `i64` |
| `self.history = [balance]` | `list[i64]` | the list literal holds an `i64` |
| `self.books: list[str] = []` | `list[str]` | written out, because `[]` alone says nothing |

An empty list or dictionary does not reveal what it will hold, so you must annotate it, as
`self.books: list[str] = []` does. The compiler tells you when you forget:

```text
class Library:
    def __init__(self):
        self.books = []
```

The compiler stops with:

```text
prog.seto: error: line 3: cannot tell the type of field 'books'; write self.books: T = ...
     3 |         self.books = []
       |         ^^^^^^^^^^^^^^^
```

You can also use an annotation when the inferred type is not the one you want. A small integer type is
the usual case:

```seto
class Pixel:
    def __init__(self, shade: i64):
        self.shade: u8 = u8(shade)

print(Pixel(200))
```

Output:

```text
Pixel(shade=200)
```

### Every field must be set

An object must never exist with a field missing. So the fields of a class are the ones that `__init__`
assigns *at its top level*, not inside an `if` or a loop where the assignment might be skipped. An
assignment to a new field inside an `if` does not create the field:

```text
class C:
    def __init__(self, flag: bool):
        self.a = 1
        if flag:
            self.b = 2
```

The compiler stops with:

```text
prog.seto: error: line 5: C has no field 'b'
     5 |             self.b = 2
       |             ^^^^^^^^^^
```

If a field declared in the class body is never assigned at the top level, the compiler stops too, even
when every branch of an `if` assigns it:

```text
class C:
    a: i64
    b: i64

    def __init__(self, a: i64):
        self.a = a
```

The compiler stops with:

```text
prog.seto: error: line 5: field 'b' is not assigned at the top level of C.__init__
     5 |     def __init__(self, a: i64):
       |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

Declared fields and `__init__` can be combined, as above: the declaration says `b` exists, and the
constructor must then give it a value.

A field has one type for the life of the class. Declaring it as one type and annotating it as another is
an error, and so is assigning a value of another type later:

```text
class C:
    x: i64

    def __init__(self):
        self.x: str = "a"
```

The compiler stops with:

```text
prog.seto: error: line 5: field 'x' is i64, not str
     5 |         self.x: str = "a"
       |         ^^^^^^^^^^^^^^^^^
```

```text
class C:
    def __init__(self):
        self.x = 1
        self.x = "a"
```

The compiler stops with:

```text
prog.seto: error: line 4: field 'x' is i64, cannot assign str
     4 |         self.x = "a"
       |         ^^^^^^^^^^^^
```

## Fields that hold other objects

A field may hold any type: numbers, strings, lists, or other classes. Objects nest:

```seto
class Engine:
    power: i64

class Car:
    name: str
    engine: Engine
    wheels: i64 = 4

car = Car("roadster", Engine(300))
print(car)
car.engine.power += 50
print(car.engine.power)
car.engine = Engine(500)
print(car)
```

Output:

```text
Car(name='roadster', engine=Engine(power=300), wheels=4)
350
Car(name='roadster', engine=Engine(power=500), wheels=4)
```

The `Car` owns its `Engine`. Writing `Car("roadster", Engine(300))` *moves* the new engine into the car.
Replacing `car.engine` drops the old engine at that moment and puts the new one in its place. When the
car itself goes away, its engine goes with it.

Because a field is owned by its object, you cannot take a heap value (a string, a list, another object)
out of it just by naming it:

```text
class P:
    x: i64
    name: str

p = P(1, "n")
s = p.name
```

The compiler stops with:

```text
prog.seto: error: line 6: cannot move a borrowed str value out of its owner; use .clone() to copy it
     6 | s = p.name
       | ^^^^^^^^^^
```

Read it (`print(p.name)`, `len(p.name)`, `p.name == "n"`) or copy it with `.clone()`, as the message
suggests. Numbers and booleans are different: they are copied freely, so `n = p.x` is fine.

## Comparing and copying objects

Every class automatically supports `==`, `!=` and `.clone()`:

```seto
class Point:
    x: i64
    y: i64

a = Point(1, 2)
b = Point(1, 2)
c = Point(5, 6)
print(a == b)
print(a == c)
print(a != c)

d = a.clone()
d.x = 99
print(a)
print(d)
```

Output:

```text
true
false
true
Point(x=1, y=2)
Point(x=99, y=2)
```

`==` compares field by field, so two different objects with equal contents are equal. `.clone()` makes a
deep copy: the new object has its own copies of any strings, lists and nested objects, so changing one
never affects the other. (If you want `==` or printing to behave differently, define the
[special methods](ch04-04-operators-and-dunder-methods.md) `__eq__` or `__str__`.)

## Objects follow the ownership rules

Assigning an object to a new name moves it:

```text
class P:
    x: i64

p = P(1)
q = p
print(p)
```

The compiler stops with:

```text
prog.seto: error: line 6: use of moved value 'p' (moved at line 5)
     6 | print(p)
       | ^^^^^^^^
```

The same holds when you pass an object to a function by value or put it into a list. To let a function
look at an object without taking it, declare the parameter `ref[P]`, and to let it change the object,
`mut[P]`:

```seto
class Counter:
    n: i64

def peek(c: ref[Counter]) -> i64:
    return c.n

def bump(c: mut[Counter]):
    c.n += 1

c = Counter(0)
bump(c)
bump(c)
print(peek(c))
```

Output:

```text
2
```

## Mistakes the compiler catches

A few more errors you may run into while defining and constructing classes:

Reading a field that does not exist:

```text
class P:
    x: i64

p = P(1)
print(p.z)
```

The compiler stops with:

```text
prog.seto: error: line 5: P has no field 'z'
     5 | print(p.z)
       | ^^^^^^^^^^
```

Forgetting a constructor argument, or passing the wrong type:

```text
class P:
    x: i64
    name: str

p = P(1)
```

The compiler stops with:

```text
prog.seto: error: line 5: P() is missing the argument 'name'
     5 | p = P(1)
       | ^^^^^^^^
```

```text
class P:
    x: i64
    name: str

p = P(1, 2)
```

The compiler stops with:

```text
prog.seto: error: line 5: P() expects str, got i64
     5 | p = P(1, 2)
       | ^^^^^^^^^^^
```

Defining the same class twice, or using a built-in name such as `list` for a class:

```text
class P:
    x: i64

class P:
    y: i64
```

The compiler stops with:

```text
prog.seto: error: line 4: 'P' is already defined
     4 | class P:
       | ^^^^^^^^
```

```text
class list:
    x: i64
```

The compiler stops with:

```text
prog.seto: error: line 1: 'list' is a built-in name and cannot be used for a class
     1 | class list:
       | ^^^^^^^^^^^
```

## Check your understanding

Add a field to the constructor example and initialize it along every path through the
constructor. Print the field after creating an object to verify the initial value.

## Summary

* A class body lists fields (`name: type`, optionally with a constant default) and methods.
* With no `__init__`, the compiler writes a constructor that takes the fields in order, positionally or
  by keyword.
* With `__init__`, the fields are the ones it assigns at its top level; their types come from the
  assigned values, or from an annotation such as `self.books: list[str] = []`.
* Every object always has every field, and every field keeps one type.
* Objects own their fields. Heap values cannot be moved out of a field; read them or `.clone()` them.
* `==`, `!=`, printing and `.clone()` work on every class without any code.
