# A tour of Seto

Seto looks like Python and compiles straight to x86-64 machine code. It is statically typed,
has no garbage collector (values have one owner, as in Rust), and uses Python 3 syntax throughout.
Every ```` ```seto ```` block below is compiled and run by `tests/check_docs.sh`, so the examples stay true.

## Numbers

Integers are sized (`i8` `i16` `i32` `i64` `u8` `u16` `u32` `u64`; `int` is `i64`) and floats are `f64`.
Arithmetic traps on overflow (or wraps with `setoc --release`), `//` and `%` truncate toward zero,
`/` is for floats, and nothing converts implicitly: write `f64(x)`, `i32(x)`, `u8(x)`.

```seto
a: u8 = 200
print(a + 55)              # 255; the literal takes the type of a
print(-7 // 2)             # -3, truncating like Rust and C
print(f64(7) / 2.0)        # 3.5
print(0xFF & 0b1010)       # 10
print(i32(3.99))           # 3: float to int saturates and truncates
print(u8(300))             # 44: int casts wrap, like Rust's `as`
```

## Ownership

`str` and `list` values have exactly one owner. Using a variable by value *moves* it; reading it
(`len`, `print`, `==`, indexing, `ref[...]` parameters) only borrows. `.clone()` copies explicitly.

```seto
def consume(s: str) -> i64:         # takes ownership
    return len(s)

def peek(s: ref[str]) -> i64:       # only borrows
    return len(s)

def grow(xs: mut[list[str]], extra: ref[str]):
    xs.append(extra.clone())

s = "hello"
print(peek(s))
print(consume(s))                   # s is moved here; using it again is a compile error
names: list[str] = []
grow(names, "ada")
grow(names, "grace")
print(names)
```

## Classes

A class is a Python-style class with Rust-style semantics: `__init__`, `self.x`, methods, properties,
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

## Enums and match

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

    def area(self) -> f64:
        match self:
            case Shape.Circle(r):
                return 3.0 * r * r
            case Shape.Rect(w, h):
                return w * h
            case Shape.Empty:
                return 0.0

print(Shape.Rect(2.0, 5.0).area())
```

`match` checks that every case is covered, supports guards (`case Shape.Circle(r) if r > 1.0:`),
literals, or-patterns and nested patterns, and acts as a safe downcast on class hierarchies.

## Generics, Option and Result

Generics use Python 3.12 syntax and are compiled once per use (no boxing). `Option` and `Result`
are generic enums; `.try_()` returns early on `Err`/`Nothing`, like Rust's `?`.

```seto
class Stack[T]:
    def __init__(self):
        self.items: list[T] = []
    def push(self: mut[Stack[T]], x: T):
        self.items.append(x)
    def pop(self: mut[Stack[T]]) -> T:
        return self.items.pop()

def parse_digit(s: ref[str]) -> Result[i64, str]:
    match s:
        case "1": return Ok(1)
        case "2": return Ok(2)
        case _: return Err("not a digit: " + s)

def add(a: ref[str], b: ref[str]) -> Result[i64, str]:
    x = parse_digit(a).try_()
    y = parse_digit(b).try_()
    return Ok(x + y)

st = Stack[i64]()
st.push(4)
print(st.pop())
print(add("1", "2"))
print(add("1", "x"))
```

## Functions as values and closures

A function can be passed, stored and returned. Its type is `Callable[[Args], Ret]`
(`Callable[[], None]` for no result). A `lambda` is an expression whose types come from
context, and a nested `def` is a closure over the enclosing function.

```seto
def double(x: i64) -> i64:
    return x * 2

def apply(f: Callable[[i64], i64], x: i64) -> i64:
    return f(x)

def make_adder(n: i64) -> Callable[[i64], i64]:
    return lambda x: x + n            # n is copied into the closure

def make_counter() -> Callable[[], i64]:
    count = 0
    def next() -> i64:
        nonlocal count                # the closure's own copy of count
        count += 1
        return count
    return next

print(apply(double, 4))
print(apply(lambda x: x * x, 7))
add5 = make_adder(5)
print(add5(10))
c = make_counter()
print(c())
print(c())
print(Some(4).map(lambda x: x * 10))
```

A closure is a single-owner heap object. Numbers and bools are copied in, heap values
(strings, lists, classes) are moved in, and a borrowed variable cannot be captured by value.
When a lambda is passed straight to a `ref[Callable[...]]` parameter, it borrows what it
uses instead, so the caller keeps the data. Assigning to a captured name needs `nonlocal`.
Generic helpers such as `map_list[T, U]` infer `U` from the lambda body, and `Option` and
`Result` have `map`, `and_then`, `unwrap_or_else`, `map_err` and `or_else`.

## Traits

A `Protocol` lists methods. A class satisfies it by having them (as in Go), or declares it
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

## Tuples and unpacking

A tuple groups a fixed number of values of different types. Like every heap value it has one owner:
building one moves its parts in, and unpacking a returned tuple moves them out. Functions return
several values by returning a tuple (Go style). Indexes must be constants, so the type of `t[0]` is known.

```seto
def min_max(xs: ref[list[i64]]) -> tuple[i64, i64]:
    lo = xs[0]
    hi = xs[0]
    for x in xs:
        if x < lo:
            lo = x
        if x > hi:
            hi = x
    return lo, hi

lo, hi = min_max([4, 9, 2, 7])
print(lo)
print(hi)

a, b = 1, 2
a, b = b, a                       # swap
print(a)

point = (3, "three", 3.5)
print(point[1])
print(point)

pairs: list[tuple[i64, str]] = [(1, "a"), (2, "b")]
for n, name in pairs:             # the strings are borrowed from the list
    print(name + str(n))
```

An rvalue is consumed when unpacked (its heap parts move into the new names); unpacking a variable
copies plain values and clones heap parts, so the variable stays whole. Use `move(t)` to consume it.

## f-strings and print

f-strings take any expression, `{{` and `}}` escapes, and Python's format specs
(`[[fill]align][+][0][width][,][.precision][type]` with types `d x X b o f e E s`).
The values are only borrowed, nothing in the braces is moved. `print` accepts several arguments
and the keywords `sep` and `end`.

```seto
name = "ada"
age = 36
score = 3.14159
print(f"{name} is {age}, next year {age + 1}")
print(f"[{name:>6}] [{name:*^9}] [{age:05}] [{score:8.2f}]")
print(f"{255:x} {255:#<6b}| {1234567:,} {{braces}}")
print("a", "b", 3, sep="-")
print("no newline", end="")
print("!")
```

## Concurrency

`spawn(f, args...)` runs a top-level function on a new OS thread and returns a `Task`; the
arguments are *moved* into the thread, so two threads never own the same value. Threads talk
through shared handles: `Channel[T]`, `Mutex[T]` and `Atomic`, each given to a thread with `.share()`.
`defer(call)` runs a call when the function exits (last deferred first), whichever way it leaves,
and `with resource as r:` calls `r.__exit__()` at the end of the block.

```seto
def square(n: i64, out: Channel[i64]):
    out.send(n * n)

def produce(count: i64, ch: Channel[i64]):
    for i in range(count):
        ch.send(i)
    ch.close()

def total_of(ch: Channel[i64], result: Channel[i64]):
    t = 0
    while True:
        match ch.recv():
            case Some(v):
                t += v
            case None:
                break
    result.send(t)

def work():
    defer(print("cleanup"))
    print("working")

results = Channel[i64]()
tasks: list[Task] = []
for i in range(1, 5):
    tasks.append(spawn(square, i, results.share()))
for t in tasks:
    t.join()
total = 0
for i in range(4):
    total += results.recv().unwrap()
print(total)                                  # 30

pipe = Channel[i64](2)                        # bounded: the producer waits for the consumer
answer = Channel[i64]()
p = spawn(produce, 100, pipe.share())
c = spawn(total_of, pipe.share(), answer.share())
p.join()
c.join()
print(answer.recv().unwrap())                 # 4950
work()
```

## Standard library

Strings, lists, `dict`, math and I/O follow Python's names. Functions that would raise in Python
return `Option` or `Result` here, and `d[k]` for a missing key stops with an error.

```seto
text = "the quick brown fox"
words = text.split()
print(words)
print(", ".join(words))
print(text.upper())
print(text.replace("quick", "slow"))
print(text.find("brown"))
print(words.index("fox"))

counts: dict[str, i64] = {}
for w in ["a", "b", "a", "c", "a"]:
    if w in counts:
        counts[w] += 1
    else:
        counts[w] = 1
print(counts)
print(counts.get("a").unwrap_or(0))
print(counts.get("zzz").unwrap_or(0))

nums = [5, 3, 9, 1]
nums.sort()
print(nums)
print(sum(nums))
print(max(nums))
for i, x in enumerate(nums):
    print(f"{i}: {x}")

print(sqrt(2.0))
print(2 ** 10)
match parse_int("42"):
    case Ok(n):
        print(n + 1)
    case Err(e):
        print(e)
```

## Modules

A program can be split over several files with Python's import syntax. `utils.seto` is found next to
the file that imports it, then in the directories listed in the `SETO_PATH` environment variable.

```text
main.seto
geometry.seto
```

```text
# geometry.seto
counter = 0                      # a variable of this module
_secret = 42                     # a leading underscore makes a name private

class Point:
    def __init__(self, x: i64, y: i64):
        self.x = x
        self.y = y

def bump() -> i64:
    global counter
    counter += 1
    return counter

if __name__ == "__main__":       # runs only when this file is the program
    print("geometry run directly")

# main.seto
import geometry
import geometry as g
from geometry import Point, bump as tick

p = Point(3, 4)                  # imported name
q = geometry.Point(1, 2)         # qualified through the module
print(tick() + g.bump())         # 3
print(geometry.counter)          # 2
```

- `import m`, `import m as a`, `from m import x, y as z` (there is no `from m import *`).
- A module is loaded once; its top-level code runs once, before the importer's own, in import order.
- Each module has its own variables: `counter` in `main.seto` is not `geometry.counter`.
- Names starting with `_` are private; importing or using one from outside is a compile error.
- Import cycles and name clashes are compile errors, and errors name the file they are in.
- Types work qualified: `x: geometry.Point`, `case geometry.Shape.Circle(r):`. For a generic class use
  `from m import Box` (`Box[i64](5)`), not `m.Box[i64](5)`.
- Dotted paths name nested files: `import shapes.circle` reads `shapes/circle.seto` (or `shapes/circle/mod.seto`),
  and its names are used as `shapes.circle.area(2)`; `import shapes.circle as c` shortens it.
- Packages: `setoc prog.seto --package geo=path/to/geo` makes `import geo` read `path/to/geo/src/lib.seto`
  and `import geo.shapes` read `path/to/geo/src/shapes.seto`. Two files with the same module name in
  different packages never clash. The `seto` package manager passes these flags for you.
- `assert(cond)` and `assert_eq(a, b)` are built in; a failure stops the program with the values.

```text
geo/
  src/lib.seto         import geo
  src/shapes.seto      import geo.shapes
  src/util/mod.seto    import geo.util
```

## The command line

```text
setoc run prog.seto [args...]      compile and run (the exit code is the program's)
setoc build prog.seto -o prog      compile to an executable
setoc prog.seto --emit-asm         write the generated assembly
setoc prog.seto --release          wrap on integer overflow instead of trapping
```

Errors print the file, the line and the offending source line:

```text
geometry.seto: error: line 4: function returns i64, found str
     4 |     return "text"
       |     ^^^^^^^^^^^^^
```
