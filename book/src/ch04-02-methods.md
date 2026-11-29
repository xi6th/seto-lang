# Methods and self

While reading a method, look at `self` before the other arguments. Its type answers whether
the call reads the object, changes it, or receives ownership. You can often predict what the
caller can do next from that one parameter.

A method is a function defined inside a class. You call it with a dot, `account.deposit(50)`, and the
object in front of the dot is passed to the method as its first parameter, conventionally called `self`.

What makes Seto's methods different from ordinary functions is that the *way* `self` is received is part
of the method's signature. A method says whether it only looks at the object, whether it changes it,
or whether it takes it away. The compiler then checks every call against that promise.

## The three ways to receive self

```seto
class Counter:
    n: i64

    def get(self) -> i64:
        return self.n

    def bump(self: mut[Counter]):
        self.n += 1

    def finish(self: Counter) -> i64:
        return self.n * 100

c = Counter(0)
c.bump()
c.bump()
print(c.get())
print(c.finish())
```

Output:

```text
2
200
```

| Spelling | Meaning | The method may |
|---|---|---|
| `self` | a shared borrow | read fields and call other read-only methods |
| `self: mut[Counter]` | a mutable borrow | also change fields and call mutating methods |
| `self: Counter` | ownership | do anything, and the caller loses the object |

`self` with no annotation is the common case, so most methods in a class are written the short way.

### Read-only methods

A method written with plain `self` cannot change the object. The compiler rejects an attempt, so a reader
can trust a read-only method to be read-only:

```text
class Counter:
    n: i64

    def reset(self):
        self.n = 0
```

The compiler stops with:

```text
prog.seto: error: line 5: cannot change 'self': it is a shared borrow (declare the parameter as mut[...])
     5 |         self.n = 0
       |         ^^^^^^^^^^
```

Read-only methods may be called through any kind of access to the object: on a variable you own, through
a `ref[Counter]` parameter, or through a `mut[Counter]` parameter.

```seto
class Counter:
    n: i64

    def get(self) -> i64:
        return self.n

def show(c: ref[Counter]) -> str:
    return "count is " + str(c.get())

print(show(Counter(7)))
```

Output:

```text
count is 7
```

### Mutating methods

A method that changes the object declares `self: mut[ClassName]`. Inside it you can assign to fields,
use `+=`, and append to list fields:

```seto
class Bag:
    items: list[str]
    count: i64

    def add(self: mut[Bag], item: str):
        self.items.append(item)
        self.count += 1

bag = Bag([], 0)
bag.add("apple")
bag.add("pear")
print(bag)
```

Output:

```text
Bag(items=['apple', 'pear'], count=2)
```

A mutating method can only be called on an object you are allowed to change: a variable you own, or a
`mut[...]` parameter. A function that received only a `ref[...]` has promised not to change the object,
and it cannot call a mutating method on it:

```text
class Counter:
    n: i64

    def bump(self: mut[Counter]):
        self.n += 1

def look(c: ref[Counter]):
    c.bump()
```

The compiler stops with:

```text
prog.seto: error: line 8: cannot change 'c': it is a shared borrow (declare the parameter as mut[...])
     8 |     c.bump()
       |     ^^^^^^^^
```

Likewise a read-only method cannot call a mutating method on `self`:

```text
class Counter:
    n: i64

    def bump(self: mut[Counter]):
        self.n += 1

    def peek(self) -> i64:
        self.bump()
        return self.n
```

The compiler stops with:

```text
prog.seto: error: line 8: cannot change 'self': it is a shared borrow (declare the parameter as mut[...])
     8 |         self.bump()
       |         ^^^^^^^^^^^
```

To fix either one you would change the receiving signature to `mut[...]`, which makes the change
visible to every caller.

### Methods that take the object

A method declared `self: Counter` (no `mut[...]`, no `ref[...]`) receives the object itself. It becomes
the method's to keep, consume or hand on, and the caller can no longer use it:

```text
class Counter:
    n: i64

    def finish(self: Counter) -> i64:
        return self.n * 100

c = Counter(3)
print(c.finish())
print(c.n)
```

The compiler stops with:

```text
prog.seto: error: line 9: use of moved value 'c' (moved at line 8)
     9 | print(c.n)
       | ^^^^^^^^^^
```

This is the right shape for "finishing" operations such as closing a file, committing a transaction,
or turning an object into something else. The message, `use of moved value 'c' (moved at line 8)`, points at the call that took the object.

## Calling methods on parts of an object

Methods can be called on fields and on list elements, with the same rules. Mutating through a path
needs a mutable path:

```seto
class Person:
    name: str
    age: u8

    def birthday(self: mut[Person]):
        self.age += 1

class Team:
    lead: Person
    members: list[Person]

team = Team(Person("ada", 36), [Person("grace", 40), Person("linus", 28)])
team.lead.birthday()
team.members[1].birthday()
print(team.lead.age)
print(team.members[1].age)
```

Output:

```text
37
29
```

## Methods with arguments and results

Methods take parameters and return values like any function, including default values and keyword
arguments:

```seto
class Account:
    def __init__(self, owner: str, balance: i64 = 0):
        self.owner = owner
        self.balance = balance

    def deposit(self: mut[Account], amount: i64, note: str = "deposit") -> i64:
        self.balance += amount
        print(note + ": " + str(amount))
        return self.balance

    def withdraw(self: mut[Account], amount: i64) -> bool:
        if amount > self.balance:
            return False
        self.balance -= amount
        return True

acct = Account("ada")
print(acct.deposit(100))
print(acct.deposit(25, note="gift"))
print(acct.withdraw(500))
print(acct.withdraw(60))
print(acct.balance)
```

Output:

```text
deposit: 100
100
gift: 25
125
false
true
65
```

A method may return a number, a boolean, a new object, or a new string. Returning a heap value that
lives *inside* the object is different: handing out the field would take it from the object, so you
return a copy, with `.clone()`:

```seto
class Profile:
    name: str

    def name_copy(self) -> str:
        return self.name.clone()

    def name_length(self) -> i64:
        return len(self.name)

p = Profile("ada lovelace")
print(p.name_copy())
print(p.name_length())
```

Output:

```text
ada lovelace
12
```

## Passing other objects to a method

A method can take other objects as parameters, borrowed or owned, using the same `ref[...]`, `mut[...]`
and by-value forms as functions. A transfer between two accounts borrows both mutably:

```seto
class Account:
    def __init__(self, owner: str, balance: i64 = 0):
        self.owner = owner
        self.balance = balance

    def withdraw(self: mut[Account], amount: i64) -> bool:
        if amount > self.balance:
            return False
        self.balance -= amount
        return True

    def transfer(self: mut[Account], to: mut[Account], amount: i64) -> bool:
        if self.withdraw(amount):
            to.balance += amount
            return True
        return False

a = Account("ada", 100)
b = Account("grace")
print(a.transfer(b, 30))
print(a.transfer(b, 500))
print(a.balance, b.balance)
```

Output:

```text
true
false
70 30
```

Notice that `transfer` calls `self.withdraw(amount)`. That is allowed because `transfer` has `self` as
`mut[Account]`, so it may call other mutating methods on it.

Two mutable borrows of the same object at once would be a hazard: `a.transfer(a, 5)` would change `a`
through two names while the method runs. The compiler refuses:

```text
class Account:
    balance: i64

    def transfer(self: mut[Account], to: mut[Account], amount: i64):
        self.balance -= amount
        to.balance += amount

a = Account(100)
a.transfer(a, 5)
```

The compiler stops with:

```text
prog.seto: error: line 9: 'a' is used twice in this call, and one use moves it or borrows it mutably
     9 | a.transfer(a, 5)
       | ^^^^^^^^^^^^^^^^
```

## Static methods

Some functions belong with a class but do not need an object. Put `@staticmethod` above them and leave
out `self`. You call them on the class:

```seto
class Account:
    balance: i64

    @staticmethod
    def bonus(amount: i64) -> i64:
        return amount // 10

print(Account.bonus(250))
```

Output:

```text
25
```

A static method is an ordinary function whose name is kept next to the class it relates to. It cannot
touch any particular object. The compiler checks that you did not leave `self` in:

```text
class C:
    n: i64

    @staticmethod
    def f(self) -> i64:
        return 1
```

The compiler stops with:

```text
prog.seto: error: line 5: a @staticmethod has no 'self'
     5 |     def f(self) -> i64:
       |     ^^^^^^^^^^^^^^^^^^^
```

## Class methods

A `@classmethod` receives the *class itself* as its first parameter, written `cls`. Its usual use is a
*factory*: an alternative way to build objects. Calling `cls(...)` inside it runs the constructor:

```seto
class Account:
    def __init__(self, owner: str, balance: i64 = 0):
        self.owner = owner
        self.balance = balance

    def deposit(self: mut[Account], amount: i64):
        self.balance += amount

    @classmethod
    def opened_with(cls, owner: str, first: i64) -> Account:
        acct = cls(owner)
        acct.deposit(first)
        return acct

a = Account.opened_with("grace", 40)
print(a.owner, a.balance)
```

Output:

```text
grace 40
```

Class methods really shine with inheritance, because `cls` is whichever class the method was called
on. A subclass inherits the factory and gets objects of its own type (see
[Inheritance](ch04-05-inheritance.md)).

A class method belongs to the class, not to an object, so it must be called on the class. Calling it on
an object is an error:

```text
class Animal:
    def __init__(self, name: str):
        self.name = name

    @classmethod
    def named(cls, name: str) -> Animal:
        return cls(name)

a = Animal("x")
b = a.named("y")
```

The compiler stops with:

```text
prog.seto: error: line 10: 'named' is a classmethod: call it on the class, as Animal.named(...)
    10 | b = a.named("y")
       | ^^^^^^^^^^^^^^^^
```

## Choosing between the kinds of method

A helpful first draft is to write the call the way you would want to read it six months from
now. If the call describes an operation on one existing object, ask what access it needs to
that object. If it describes work associated with the class as a whole, consider a static or
class method.

| You want | Write |
|---|---|
| to read the object | `def name(self, ...)` |
| to change the object | `def name(self: mut[C], ...)` |
| to consume the object | `def name(self: C, ...)` |
| a function related to the class, with no object | `@staticmethod def name(...)` |
| an alternative constructor | `@classmethod def name(cls, ...)` |

## Check your understanding

Write down the receiver type for a method that reports a value, a method that changes a field,
and a method that takes ownership. Predict which calls leave the original object available.

## Summary

* A method is a function in a class; `self` is the object it was called on.
* `self` alone borrows the object read-only, `self: mut[C]` borrows it mutably, and `self: C` takes it.
  The compiler enforces each promise at every call.
* A function that only has a `ref[...]` cannot call mutating methods; a read-only method cannot call
  mutating methods on `self`.
* One call cannot use the same object both as the receiver and as another mutable argument.
* `@staticmethod` makes a function with no object, and `@classmethod` gives a factory that receives the
  class as `cls`. Both are called on the class.
