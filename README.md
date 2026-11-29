# Seto

Seto is a statically typed, general-purpose programming language that compiles straight to x86-64
machine code. There is no virtual machine, no interpreter and no garbage collector: every value has one
owner and is freed when that owner goes out of scope. A program is a small, static executable with no
runtime dependencies.

> "Seto" is a working name (and `.seto` a working file extension); both may change.

## Getting started

Install the `seto` command (see [docs/INSTALL.md](docs/INSTALL.md) for the details):

```sh
curl -fsSL https://github.com/xi6th/seto-lang/releases/latest/download/get.sh | sh
```

This installs a prebuilt `seto` for x86-64 Linux; it needs only the GNU binutils (`as`, `ld`). To build from
source instead, clone the repository and run `./install.sh`.

Write `hello.seto`, then run it:

```sh
seto hello.seto
```

```seto
print("Hello, world!")
```

Output:

```text
Hello, world!
```

## The language

This is a short guide. [The Seto Programming Language](https://seto-docs-e56287.gitlab.io/) (the book, in
[book/](book/src/SUMMARY.md)) covers every feature in full, and every example in both is compiled and run by
the test suite.

### Numbers

Integers are sized (`i8` `i16` `i32` `i64` `u8` `u16` `u32` `u64`; `int` is `i64`) and floats are `f64`. Arithmetic stops the program on overflow (or wraps when built with `--release`), `//` and `%` truncate toward zero, `/` is for floats, and nothing converts implicitly: write `f64(x)`, `i32(x)`, `u8(x)`.

```seto
a: u8 = 200
print(a + 55)              # 255; the literal takes the type of a
print(-7 // 2)             # -3, truncating toward zero
print(f64(7) / 2.0)        # 3.5
print(0xFF & 0b1010)       # 10
print(i32(3.99))           # 3: float to int saturates and truncates
print(u8(300))             # 44: int casts wrap
```

Output:

```text
255
-3
3.5
10
3
44
```

### Functions and control flow

Functions have typed parameters, default values and keyword arguments. Control flow is `if`/`elif`/`else`, `while`, `for` over `range`, lists and strings, with `break` and `continue`.

```seto
def greet(name: str, punctuation: str = "!") -> str:
    return "Hello, " + name + punctuation

def fib(n: i64) -> i64:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print(greet("Ada"))
print(greet(punctuation="?", name="Grace"))

for i in range(10):
    print(f"fib({i}) = {fib(i)}")

n = 27
while n != 1:
    if n % 2 == 0:
        n //= 2
    else:
        n = 3 * n + 1
print("reached 1")
```

### Strings and printing

f-strings take any expression and format specs such as `{x:>8.2f}`; `print` takes `sep=` and `end=`.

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

Output:

```text
ada is 36, next year 37
[   ada] [***ada***] [00036] [    3.14]
ff 11111111| 1,234,567 {braces}
a-b-3
no newline!
```

### Lists, dictionaries and the standard library

`list[T]`, `dict[K, V]`, string methods, math, `sum`/`max`/`sorted`, file and console I/O. Operations that can fail return `Option` or `Result` instead of raising.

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

### Ownership

A `str` or `list` has exactly one owner. Passing it by value *moves* it; `ref[T]` and `mut[T]` parameters borrow; `.clone()` copies explicitly. Using a moved value is a compile error, and there is no garbage collector and no manual `free`.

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

Output:

```text
5
5
['ada', 'grace']
```

### Classes

Classes have `__init__`, fields, methods, properties, keyword and default arguments, dunder methods, decorators and single inheritance with virtual methods.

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

Output:

```text
Account(ada:150)
ada:150
```

### Enums and match

Enum variants can carry data. `match` checks that every case is covered, and supports guards, literals, or-patterns and nested patterns.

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

Output:

```text
10.0
```

### Generics, Option and Result

Generics are compiled once per use, with no boxing. There are no exceptions: a function that can fail returns `Result[T, E]` or `Option[T]`, and `.try_()` returns early from the caller on `Err`.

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

Output:

```text
4
Result[i64, str].Ok(3)
Result[i64, str].Err('not a digit: x')
```

### Protocols

A `Protocol` lists methods. A class satisfies it by having them, or declares it to inherit the default methods. Protocol values dispatch dynamically.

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

Output:

```text
woof
meow
meow!
```

### Tuples

A function returns several values as a tuple, and tuples unpack in assignments and `for` loops.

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

Output:

```text
2
9
2
three
(3, 'three', 3.5)
a1
b2
```

### Concurrency

`spawn` runs a function on a new OS thread and returns a `Task`; `Channel[T]`, `Mutex[T]` and `Atomic` are shared between threads with `.share()`. `defer` runs a call when the function exits, and `with` closes a resource at the end of a block.

```seto
def square(n: i64, out: Channel[i64]):
    out.send(n * n)

results = Channel[i64]()
tasks: list[Task] = []
for i in range(1, 5):
    tasks.append(spawn(square, i, results.share()))
for t in tasks:
    t.join()
total = 0
for i in range(4):
    total += results.recv().unwrap()
print(total)
```

Output:

```text
30
```

### Modules

A program can be split over several files with `import m` and `from m import x as y`. A file is found
next to the importer, in a declared package (`import pkg.sub`), or in `SETO_PATH`. Names beginning with `_`
are private, and import cycles are errors.

## Tools

One command, `seto`, compiles and runs programs and manages packages.

| Command | What it does |
|---|---|
| `seto prog.seto [args]` | compile to a temporary program and run it |
| `seto build prog.seto -o prog` | write a standalone native executable |
| `seto check prog.seto` | report errors without linking |
| `seto asm prog.seto` | write the generated assembly |
| `seto new app` | create a package; then `seto run`, `seto test`, `seto add <dep>`, `seto publish` |

Add `--release` to wrap on integer overflow instead of stopping. `SETO_DEBUG_LEAKS=1 ./prog` reports any
heap object a program failed to free. A [VS Code extension](editors/vscode) provides highlighting,
snippets, error squiggles and a Run button.

## Documentation

| Read | To learn |
|---|---|
| [The book](https://seto-docs-e56287.gitlab.io/) | the whole language, one chapter per feature (source in [book/src](book/src/SUMMARY.md)) |
| [docs/INSTALL.md](docs/INSTALL.md) | installing, running programs, the command line |
| [docs/PACKAGES.md](docs/PACKAGES.md) | `seto` packages: manifests, dependencies, registries |
| [docs/RUNTIME.md](docs/RUNTIME.md) | the runtime: allocator, threads, I/O, numbers |
| [docs/COMPILER.md](docs/COMPILER.md) | how a `.seto` file becomes machine code |
| [examples/](examples/) | small programs to read and run |
| [CONTRIBUTING.md](CONTRIBUTING.md) | repository layout, tests, adding a language feature |

## Status

Early but working. About 430 test programs run on every change, all with the allocator in leak-check mode.
Known gaps: multiple inheritance, type inference for a generic subclass without its own `__init__`, and
sorting objects by `__lt__`.
