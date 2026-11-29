# Seto

**Python's syntax. Rust's safety. C's speed.**

Seto is a statically typed language that looks like Python and compiles straight to x86-64 machine
code. There is no virtual machine, no interpreter and no garbage collector: values have one owner and
are freed when that owner goes out of scope. Programs are small static executables with no libc.

> "Seto" is a working name (and `.seto` a working file extension); both may change.

```seto
class Animal:
    def __init__(self, name: str):
        self.name = name
    def speak(self) -> str:
        return "..."

class Dog(Animal):
    def speak(self) -> str:
        return "woof"

def parse_digit(s: ref[str]) -> Result[i64, str]:
    match s:
        case "1": return Ok(1)
        case _: return Err("not a digit: " + s)

def twice(s: ref[str]) -> Result[i64, str]:
    return Ok(parse_digit(s).try_() * 2)        # .try_() is Seto's `?`

for a in [Animal("generic"), Dog("rex")]:
    print(a.name + " says " + a.speak())
```

Run it with `seto hello.seto`. Install with `./install.sh`; see [Getting started](docs/INSTALL.md).

## Python syntax, not Python semantics

You write indentation, `def`, `class`, `match`, decorators, f-strings and keyword arguments exactly as
in Python. What changes is what the code means:

| | Python | Seto |
|---|---|---|
| Types | dynamic | static, checked at compile time |
| Memory | garbage collected | one owner per value, freed at scope end |
| Integers | arbitrary size | `i8`..`i64`, `u8`..`u64`; overflow is an error (or wraps with `--release`) |
| Errors | exceptions | `Option` and `Result`, with `.try_()` |
| Running | interpreter | native machine code |

The semantics are borrowed from systems languages:

| From | What Seto takes |
|---|---|
| Rust | ownership and moves, sized integers, overflow checks, enums with data, `match`, `Option`/`Result`, traits |
| C++ | destructors (`__del__`), operator overloading, templates (as monomorphized generics) |
| Java | classes, single inheritance, virtual methods, interfaces |
| Go | structural interfaces, goroutine-style `spawn`, channels, `defer` |

## The language

**Ownership without a garbage collector.** A `str` or `list` has exactly one owner. Passing it by value
moves it; `ref[T]` and `mut[T]` borrow; `.clone()` copies. The compiler rejects any use of a moved value.

```seto
def consume(s: str) -> i64:         # takes ownership
    return len(s)

def peek(s: ref[str]) -> i64:       # only borrows
    return len(s)

s = "hello"
print(peek(s))
print(consume(s))                   # s is moved here; using it again is a compile error
```

**Enums with data and exhaustive `match`.**

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

    def area(self) -> f64:
        match self:
            case Shape.Circle(r):
                return 3.14159 * r * r
            case Shape.Rect(w, h):
                return w * h
            case Shape.Empty:
                return 0.0

print(Shape.Rect(3.0, 4.0).area())
```

**Generics and traits.**

```seto
class Box[T]:
    def __init__(self, value: T):
        self.value = value

    def get(self: ref[Box[T]]) -> T:
        return self.value

b = Box[i64](42)
print(b.get())
```

**Concurrency with threads and channels.**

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

Also in the language: closures and functions as values, tuples with unpacking, operator overloading,
`@dataclass`, properties, `defer` and `with`, modules and packages, `dict`, `Option`/`Result` helpers,
f-strings with Python's format specs, and file, console and network I/O.

## Documentation

| Read | To learn |
|---|---|
| [docs/TOUR.md](docs/TOUR.md) | the whole language, one feature at a time. Every example is compiled and run by the test suite |
| [docs/INSTALL.md](docs/INSTALL.md) | installing, running programs, the command line, editor support |
| [docs/PACKAGES.md](docs/PACKAGES.md) | `seto`, the package manager: manifests, dependencies, registries |
| [docs/RUNTIME.md](docs/RUNTIME.md) | the runtime: allocator, threads, I/O, numbers, written in Seto itself |
| [docs/COMPILER.md](docs/COMPILER.md) | how a `.seto` file becomes machine code, stage by stage |
| [examples/](examples/) | small programs to read and run |
| [CONTRIBUTING.md](CONTRIBUTING.md) | the repository layout, tests, and how to add a language feature |

## Editor support

A VS Code extension with syntax highlighting, snippets, error squiggles and a Run button is in
[editors/vscode](editors/vscode).

## Status

Early but working. Roughly 430 test programs run on every change, all with the allocator in leak-check
mode. Programs run within about 1.5x to 3x of `gcc -O2` on the benchmarks in [bench/](bench/RESULTS.md),
and match it on some.

Known gaps: multiple inheritance, a generic subclass without its own `__init__` cannot infer its type
arguments, sorting objects by `__lt__`, and the language name is a placeholder.
