# Protocols

A `Protocol` lists methods. A class satisfies it by having them, or declares it
(`class Cat(Speaker)`) to get its default methods. Protocol values dispatch dynamically, and
`def f[T: Speaker](...)` bounds a generic.

```seto
class Speaker(Protocol):
    def speak(self) -> str: ...
    def shout(self) -> str:
        return self.speak() + "!"

class Dog:
    def speak(self) -> str:
        return "woof"

class Cat(Speaker):
    def speak(self) -> str:
        return "meow"

def talk(s: ref[Speaker]) -> str:
    return s.speak()

crowd: list[Speaker] = [Dog(), Cat()]
for s in crowd:
    print(talk(s))
print(Cat().shout())
```
