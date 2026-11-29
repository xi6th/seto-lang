# Classes

Start with an object you can describe plainly, such as a counter with a name and a count.
Those two facts become fields. The jobs you need it to do, such as incrementing the count,
suggest methods.

A *class* groups pieces of data together with the functions that work on that data. A bank account is
a good example: it has an owner and a balance (the data), and it can be asked to deposit money, to
withdraw it, or to describe itself (the behavior). Without classes you would keep the owner and the
balance in separate variables and pass them around by hand. With a class, they travel together as one
value, and the functions that are allowed to change them live right next to them.

This chapter explains how to define classes, how to give them methods, how to make them print and
compare like built-in values, and how to build one class on top of another.

## A first look

Here is a small class and a few lines that use it:

```seto
class Account:
    def __init__(self, owner: str, balance: i64 = 0):
        self.owner = owner
        self.balance = balance

    def deposit(self: mut[Account], amount: i64):
        self.balance += amount

    def describe(self) -> str:
        return self.owner + " has " + str(self.balance)

acct = Account("ada", 100)
acct.deposit(50)
print(acct.describe())

other = Account("grace")
print(other.describe())
```

Output:

```text
ada has 150
grace has 0
```

Reading it from the top:

* `class Account:` starts the definition. Everything indented under it belongs to the class.
* `__init__` is the *constructor*. It runs when you write `Account("ada", 100)` and sets up the new
  object. The values it stores in `self.owner` and `self.balance` become the object's *fields*.
* `deposit` and `describe` are *methods*: functions that belong to the class. Their first parameter,
  `self`, is the object the method was called on.
* `balance: i64 = 0` gives the constructor a default value, so `Account("grace")` is allowed.

Notice the two different spellings of `self`. `describe` just writes `self` and may only *look at*
the account. `deposit` writes `self: mut[Account]`, which says "this method changes the account".
The compiler enforces the difference, and [the next pages](ch04-02-methods.md) explain exactly how.

## Objects have one owner

A class instance, like a string or a list, lives on the heap and has exactly one owner at a time. You
met this idea in the [previous chapter](ch03-00-ownership.md); classes follow the same rules:

* Assigning an object to another variable, passing it to a function by value, or putting it in a list
  *moves* it. The old name can no longer be used.
* `ref[Account]` and `mut[Account]` parameters *borrow* the object for the length of a call.
* `.clone()` makes an independent copy.
* When the owner goes out of scope, the object is freed. If the class has a `__del__` method, it runs
  first (see [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md)).

```seto
class Note:
    text: str

a = Note("remember the milk")
b = a.clone()
b.text = "remember the bread"
print(a)
print(b)
```

Output:

```text
Note(text='remember the milk')
Note(text='remember the bread')
```

Because `b` is a real copy, changing it leaves `a` alone. If you wrote `b = a` instead, `a` would be
moved into `b` and could not be used again.

There is no garbage collector behind any of this. The compiler works out where every object is freed
and emits that code directly, so a class costs nothing at run time beyond the memory it occupies.

## What this chapter covers

* [Defining Classes](ch04-01-defining-classes.md): fields, constructors, defaults, keyword arguments,
  and what the compiler checks about them.
* [Methods and self](ch04-02-methods.md): the three ways a method can receive `self`, and static and
  class methods.
* [Properties and Decorators](ch04-03-properties-and-decorators.md): computed attributes with
  `@property`, setters, and what `@dataclass` does.
* [Operators and Dunder Methods](ch04-04-operators-and-dunder-methods.md): making `+`, `==`, `<`,
  `len`, indexing and `print` work on your own classes.
* [Inheritance and Virtual Methods](ch04-05-inheritance.md): building a class on top of another,
  `super()`, overriding, and `isinstance`.

A companion feature, the *enum*, models "one of several alternatives" and gets its own
[chapter](ch05-00-enums-and-match.md). Classes and enums together cover most of the ways you will
describe data in a Seto program.

## Terms used in this chapter

| Term | Meaning |
|---|---|
| class | a definition: a name, some fields and some methods |
| object, instance | one value created from a class |
| field | a named piece of data stored inside an object |
| method | a function defined inside a class; it receives the object as `self` |
| constructor | the `__init__` method, or the one the compiler writes for you |
| special method | a method whose name starts and ends with two underscores, such as `__init__` or `__add__`, that the language calls for you |

## Check your understanding

Read the first class and separate the data each instance stores from the operations callers
can perform. Then mark any method that needs to change that data.

## Summary

A class bundles fields and methods under one name. You create objects by calling the class like a
function. Objects follow the same ownership rules as strings and lists: one owner, moves, borrows,
and automatic cleanup. The rest of the chapter fills in the details.
