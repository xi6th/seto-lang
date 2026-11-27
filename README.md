# Seto

A statically typed, general-purpose language with **Python syntax** that compiles **straight to
x86-64 machine code**. No VM, no interpreter, no garbage collector.

> "Seto" is a working name (and `.seto` a working file extension); both may change.

Python is the source of the *syntax* only. The semantics are borrowed from systems languages:

| From | What Seto takes |
|---|---|
| Rust | ownership and moves, no GC, sized integers, overflow checks, enums with data, `match`, `Option`/`Result`, traits |
| C++ | destructors (`__del__`), operator overloading, templates (as monomorphized generics) |
| Java | classes, single inheritance, virtual methods, interfaces |
| Go | structural interfaces (a class satisfies a protocol by having its methods) |
| Python | the syntax: indentation, `def`, `class`, `match`, decorators, keyword and default arguments, `__init__`/dunder methods |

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

See [docs/TOUR.md](docs/TOUR.md) for a tour of the language; every example in it is compiled and run
by the test suite.

## Building and running

You need a Rust toolchain, the GNU assembler (`as`) and `g++` (the small runtime is C++ plus a few
lines of assembly, and is linked into every program).

```sh
cargo build --release
./target/release/setoc examples/shapes.seto -o shapes && ./shapes
./target/release/setoc prog.seto --emit-asm      # look at the generated assembly
./target/release/setoc prog.seto --release       # wrap on integer overflow instead of trapping
./target/release/setoc run prog.seto args...     # compile to a temporary binary and run it
```

`SETO_DEBUG_LEAKS=1 ./prog` makes a program report any heap object it failed to free.

## What is in the language

- **Numbers**: `i8`..`i64`, `u8`..`u64`, `f64`; truncating `//` and `%`, `/` for floats; checked
  overflow; explicit casts (`i32(x)`); hex/binary literals; bitwise operators.
- **Ownership**: values have one owner; `x = y` moves; `ref[T]` and `mut[T]` parameters borrow;
  `.clone()` copies; blocks are scopes with drops; moves are tracked through branches and loops.
- **Types**: `str`, `list[T]`, classes, enums with data, generics (`class Box[T]`, `def f[T]`),
  protocols (`class P(Protocol)`) with defaults, dynamic dispatch and generic bounds,
  tuples (`tuple[i64, str]`) with unpacking (`a, b = f()`, `for k, v in pairs`) and multiple return values.
- **Strings**: f-strings with Python's format specs (`f"{x:>8.2f}"`), and `print(a, b, sep=..., end=...)`.
- **Classes**: `__init__`/`self.x`, properties, `@dataclass`/`@staticmethod`/`@classmethod`,
  keyword and default arguments, dunder methods and operator overloading, single inheritance with
  `super()` and virtual methods, `isinstance`.
- **Control flow**: `if`/`elif`/`else`, `while`, `for` over `range`, lists and strings,
  `break`/`continue`, `match` with guards, nested patterns and exhaustiveness checking.
- **Errors**: `Option`, `Result`, `.try_()`, `panic`.
- **Modules**: `import m`, `from m import x as y`, `if __name__ == "__main__":`; private `_names`; import
  cycles are errors. Files are found next to the importer, then in `SETO_PATH`.

## Layout

```
src/lexer.rs, src/parser.rs     Python-style front end
src/modules.rs                  imports: loads, renames and merges modules before code generation
src/codegen.rs                  type checking, ownership checking, x86-64 code generation
src/codegen/                    numbers, classes/enums/match, generics, protocols
runtime/rt.cpp, runtime/sys.s   the runtime linked into every program
runtime/prelude.seto            Option and Result, written in Seto
tests/                          run.sh (everything), asan.sh, check_docs.sh and the test programs
```

## Tests

```sh
tests/run.sh          # compiles and runs every program in tests/, checking output and leaks
tests/asan.sh         # the same programs under AddressSanitizer and UBSan
tests/check_docs.sh   # the examples in the documentation
```

`tests/gen_numeric.py` and `tests/gen_match.py` generate large test programs whose expected output
comes from equivalent Rust (run with `rustc`); the generated files are committed, so running the suite
does not need Rust beyond building the compiler.

## Status

Early but working. Functions are values: `Callable[[A], R]` types, lambdas, nested
`def` closures with `nonlocal`, and `Option`/`Result` combinators (see docs/TOUR.md).
Known gaps include multiple inheritance, generic classes that inherit, and a larger standard library.
