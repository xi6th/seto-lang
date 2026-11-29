# Classes

A class has `__init__`, `self.x`, methods, properties,
keyword and default arguments, dunder methods, decorators and single inheritance.

```seto
class Account:
    def __init__(self, owner: str, balance: i64 = 0):
        self.owner = owner                  # field types come from the parameters
        self.balance = balance

    def deposit(self: mut[Account], amount: i64):
        self.balance += amount

    @property
    def summary(self) -> str:
        return self.owner + ":" + str(self.balance)

    def __str__(self) -> str:
        return "Account(" + self.summary + ")"

a = Account("ada", balance=100)
a.deposit(50)
print(a)
print(a.summary)
```

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name
    def speak(self) -> str:
        return "..."
    def intro(self) -> str:
        return self.name + " says " + self.speak()

class Dog(Animal):
    def speak(self) -> str:                 # virtual: chosen by the object's real class
        return "woof"

zoo: list[Animal] = [Animal("generic"), Dog("rex")]
for a in zoo:
    print(a.intro())
```
