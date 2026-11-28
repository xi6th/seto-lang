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

You need a Rust toolchain, the GNU assembler (`as`) and `g++`. The runtime is being moved from C++ to
Seto itself (compiled by this compiler, no libc): the core is done, the rest is still C++ and is linked
into every program with `g++` for now. See [docs/RUNTIME.md](docs/RUNTIME.md).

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
- **Concurrency**: `spawn` (OS threads; arguments move in), `Channel[T]`, `Mutex[T]`, `Atomic`,
  `defer(call)` and `with`.
- **Standard library**: string methods, `dict[K, V]`, list methods, math, `parse_int`/`parse_float`,
  file and console I/O, `args()`, `exit()`; errors are `Option`/`Result`, not exceptions.
- **Modules**: `import m`, `from m import x as y`, `if __name__ == "__main__":`; private `_names`; import
  cycles are errors. Files are found next to the importer, in declared packages
  (`--package NAME=DIR`, `import NAME.sub` reads `DIR/src/sub.seto`), then in `SETO_PATH`; dotted
  imports (`import a.b`) name nested directories. `assert` and `assert_eq` are built in.

## Packages

`seto` is the package manager and build tool: `seto new`, `seto add`, `seto build`, `seto run`, `seto test`,
`seto publish`. Packages have a `seto.toml` manifest and a `seto.lock` lock file; dependencies come from a
registry (a directory, a git repository or a static HTTP server), from git, or from a path, with semantic
version requirements, backtracking resolution and verified checksums.

```sh
cargo build --release          # builds setoc and seto; seto finds setoc next to itself
seto new hello && cd hello && seto run
seto add mathx                 # a dependency from the registry in $SETO_REGISTRY
```

See [docs/PACKAGES.md](docs/PACKAGES.md) for the manifest, registry layout, lock file and every command.

## Layout

The layout follows the big language repos (Rust, Go, Zig): the compiler, the standard library written in
the language, and the native runtime each get their own top-level folder.

```text
compiler/            the setoc crate
  src/lexer.rs, parser.rs   Python-style front end
  src/modules.rs            imports and packages: loads, renames and merges modules
  src/codegen.rs            type checking, ownership checking, x86-64 code generation
  src/codegen/              numbers, classes/enums/match, generics, closures, tuples, f-strings,
                            concurrency, standard library, dict
  src/optimize.rs           peephole optimizer over the generated assembly (--no-opt disables it)
  src/ir/                   typed three-address IR and back end for integer functions: lower, opt, alloc (linear
                            scan), emit
  src/lir.rs                the instruction stream in structured form (operands, memory locations, functions)
  src/regalloc.rs           register promotion: hot locals live in rbx, r12-r15 instead of memory
library/             the language's own library, written in Seto
  core/prelude.seto         Option, Result, Task, Channel, ...
  std/stdlib.seto           assert, string and list helpers on top of the runtime
runtime/             what every program links with
  core/*.seto               the runtime written in Seto: allocator, process, strings, printing, tasks and channels
  start.s, thread.s         `_start` and `rt_clone`: the only hand-written assembly
  rt.cpp, fmt.cpp, ...      the C++ that has not been ported yet (docs/RUNTIME.md has the plan)
tools/
  seto/                     the seto package manager (toml, semver, resolver, lock file, registry)
  fuzz/                     test generators and fuzzers (Rust oracle, ownership, optimizer)
tests/
  run-pass/                 compile, run, diff the output and check for leaks
  compile-fail/             must be rejected with the expected message
  run-fail/                 must compile and then fail at run time with the expected message
  modules/  pkg/            module/package tests and the package-manager integration tests
  runtime/                  tests of the low-level layer and the runtime, linked without libc
  run.sh asan.sh check_docs.sh run_modes.sh
docs/                TOUR.md (the language), PACKAGES.md (the package manager), RUNTIME.md (the runtime), COMPILER.md (the compiler's stages and passes)
examples/            small programs to read and run
bench/               benchmarks against C and Python (bench/RESULTS.md)
x                    one entry point: ./x build | test | asan | docs | bench | fuzz | all
```

## Tests

```sh
tests/run.sh          # compiles and runs every program in tests/, checking output and leaks
tests/asan.sh         # the same programs under AddressSanitizer and UBSan
tests/check_docs.sh   # the examples in the documentation
tests/pkg/run.sh      # the package manager (fake setoc for most checks, the real one when it supports packages)
cargo test            # unit tests: optimizer, toml, semver, resolver, lock file, registry index, sha256
```

`tools/fuzz/gen_numeric.py` and `tools/fuzz/gen_match.py` generate large test programs whose expected output
comes from equivalent Rust (run with `rustc`); the generated files are committed, so running the suite
does not need Rust beyond building the compiler.

## Status

Early but working: roughly 370 test programs run on every change, all of them under AddressSanitizer
and a leak counter, plus random-program fuzzers and generators checked against Rust and Python.
The optimizer speeds integer-heavy code up by 2-5x (see `bench/RESULTS.md`); it is still a stack-machine
code generator, so expect it to be slower than `gcc -O2` on tight loops.

Known gaps: multiple inheritance, a generic subclass without its own `__init__` cannot infer its type
arguments, sorting objects by `__lt__`, `input()`/`read_line()` are not covered by the automated tests,
and the language name is a placeholder.
