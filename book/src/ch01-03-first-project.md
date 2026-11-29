# Your First Project

Imagine you're going to send your greeter to a friend. A package gives your friend one
directory to open and one command, `seto run`, to start with. The files you create here also
give you a place to put the greeting logic and test it independently.

A single file is perfect for experiments, but a real program grows. It wants several files, tests, a name
and a version, and eventually other people's code. In Seto the unit that holds all of that is a *package*,
and the `seto` command creates and manages packages. This page builds a small one from start to finish.

(The files in this page belong to a package, not to a single program: they import each other by package
name. They are shown as plain text for that reason, and you type them into the files named above each one.)

## Creating a package

Ask `seto` for a new package called `greeter`:

```sh
seto new greeter
```

```text
     Created binary package `greeter`
```

It makes a folder with the following contents:

```text
greeter/
├── seto.toml
├── .gitignore
└── src/
    └── main.seto
```

Go into it and look at each file.

```sh
cd greeter
cat seto.toml
```

```text
[package]
name = "greeter"
version = "0.1.0"

[dependencies]
```

**`seto.toml`** is the package's *manifest*. The `[package]` section gives the package its `name` and its
`version`. The `[dependencies]` section is empty now; when your program needs someone else's package you
list it there (or let `seto add` write the line for you; see
[Dependencies and the Lock File](ch10-04-dependencies.md)).

**`src/main.seto`** is the program. The generated one is the same line you wrote earlier:

```text
print("Hello, world!")
```

**`.gitignore`** contains the single line `/target`, which tells the version-control tool Git not to
store build output.

## Running it

Inside the package, `seto run` builds the program and runs it:

```sh
seto run
```

```text
   Compiling greeter v0.1.0 (/home/you/greeter)
    Finished debug
     Running /home/you/greeter/target/debug/greeter
Hello, world!
```

The first three lines are progress messages from `seto` (they go to the error stream, so they never mix
with your program's output). The last line is the program's own output. Two new things appeared in the
folder:

- **`target/`** holds everything the build produced. The program is `target/debug/greeter`; you can run it
  directly with `./target/debug/greeter`. Delete `target/` whenever you like (`seto clean` does it), and
  the next build recreates it.
- **`seto.lock`** records exactly which version of every dependency the build used, so that a build next
  month uses the same code. With no dependencies yet it contains only a header. You should keep it with
  your source, and you should not edit it by hand.

The default package build checks integer arithmetic for overflow. To build with wrapping
integer arithmetic and put the executable in the release output directory, run:

```sh
seto run --release
```

```text
   Compiling greeter v0.1.0 (/home/you/greeter)
    Finished release
     Running /home/you/greeter/target/release/greeter
Hello, world!
```

Release builds live in `target/release/`. They differ in one visible way: integer arithmetic that
overflows *wraps around* instead of stopping the program. [Build Options](ch10-07-build-options.md)
explains the choice.

## Making the program useful

Let us make `greeter` greet the names given on the command line. Replace the contents of `src/main.seto`
with:

```text
names = args()
if len(names) == 0:
    print("Hello, world!")
else:
    for name in names:
        print("Hello, " + name + "!")
```

`args()` is a built-in function that returns the program's command-line arguments as a list of strings.
Everything after `--` in `seto run` goes to your program:

```sh
seto run -- Ada Grace
```

```text
   Compiling greeter v0.1.0 (/home/you/greeter)
    Finished debug
     Running /home/you/greeter/target/debug/greeter
Hello, Ada!
Hello, Grace!
```

Run it with no names and it still says `Hello, world!`. You have written a real command-line tool.

## Splitting code into files

Greeting people is something other code might want to do, so move it into its own function in its own
file. In a package, a file called `src/lib.seto` is the package's *library*: the code it offers to
others, and to its own program and tests. Create `src/lib.seto`:

```text
def greet(name: ref[str]) -> str:
    return "Hello, " + name + "!"
```

This defines a function named `greet`. Its parameter `name` has the type `ref[str]`, which means "a
string that the function may look at but does not take ownership of" ([References and
Borrowing](ch03-01-references-and-borrowing.md) explains the idea; for now, think of it as an ordinary
string). The arrow `-> str` says it gives back a string. Seto asks you to write the types of parameters
and results, and it checks every call against them.

Now `main.seto` can use it. Import the function from the package by the package's name:

```text
from greeter import greet

names = args()
if len(names) == 0:
    print(greet("world"))
else:
    for name in names:
        print(greet(name))
```

```sh
seto run -- Ada
```

```text
   Compiling greeter v0.1.0 (/home/you/greeter)
    Finished debug
     Running /home/you/greeter/target/debug/greeter
Hello, Ada!
```

The package folder now looks like this:

```text
greeter/
├── seto.toml
├── seto.lock
├── src/
│   ├── lib.seto      the library: what the package offers
│   └── main.seto     the program: what runs
└── target/           build output
```

A package may have a library, a program, or both. `seto new greeter --lib` makes a library-only package
(with a sample test); the plain form makes a program.

## Testing

Programs need tests. In Seto, a test is just a program in the `tests/` folder that stops with status `0`
when everything is fine and with any other status when something is wrong. There is no special test
framework to learn; you write ordinary code and use the built-in `assert` and `assert_eq`. Create
`tests/greet.seto`:

```text
from greeter import greet

assert_eq(greet("Ada"), "Hello, Ada!")
assert_eq(greet(""), "Hello, !")
```

`assert_eq(a, b)` does nothing when the two values are equal and stops the program with an error when they
are not. Run every test in the package with `seto test`:

```sh
seto test
```

```text
test tests/greet.seto ... ok

test result: ok. 1 passed; 0 failed
```

Tests can import the package's library by its name, just as `main.seto` does. Now add a test that fails, to
see what that looks like. Create `tests/bad.seto`:

```text
assert_eq(1 + 1, 3)
```

```sh
seto test
```

```text
seto: panic: assertion failed: left != right
  left: 2
 right: 3
test tests/bad.seto ... FAILED (exit status 1)
test tests/greet.seto ... ok

test result: FAILED. 1 passed; 0 failed
failures:
    tests/bad.seto
```

The failing test prints the two values that were compared, and `seto test` itself exits with a failure
status, so a build server notices. To run only some tests, give a name filter: `seto test greet` runs the
tests whose file name contains `greet`. Delete `tests/bad.seto` before moving on. [Testing](ch10-06-testing.md)
covers tests in depth.

## The everyday commands

| Command | What it does |
|---|---|
| `seto run` | Build the package's program, then run it. Arguments after `--` go to the program. |
| `seto build` | Build only. The program lands in `target/debug/<name>`. |
| `seto check` | Check the package for errors without producing a program. The fastest way to find out whether you broke something. |
| `seto test` | Run every program in `tests/` and report. |
| `seto clean` | Delete `target/`. |
| `seto new name` | Create a new package in a new folder. `seto init` does the same in the current folder. |

Add `--release` to `run`, `build` and `test` to use the release profile.

Single files and packages share the same compiler, so everything in the rest of this book works in
either. You can try ideas in a scratch file with `seto file.seto` and move them into a package when they
deserve a home.

## When something goes wrong

The messages are the same as for single files. If `main.seto` imports a name that `lib.seto` does not
define, the compiler says so and names the file. If you misspell the package name in an import, you get
a message listing where it looked:

```text
from greter import greet
print(greet("world"))
```

The compiler says:

```text
main.seto: error: line 1: cannot find the module 'greter' (looked at: ./greter.seto, ./greter/mod.seto)
     1 | from greter import greet
       | ^^^^^^^^^^^^^^^^^^^^^^^^
```

If you run `seto run` outside a package, you get a clear message instead of a crash:

```sh
cd /tmp
seto run
```

```text
seto: error: could not find `seto.toml` in `/tmp` or any parent directory
```

## Check your understanding

Add a second assertion for a different input to the greeter test. Run the package tests,
change the expected value to see the failure, then restore it. Compare that workflow with
running the greeter from the terminal.

## Summary

- A package is a folder with a `seto.toml` manifest, a `src/` folder, and optionally `tests/`.
- `seto new name` creates one; `seto run`, `seto build`, `seto check` and `seto test` work inside it.
- `src/main.seto` is the program; `src/lib.seto` is the library, and both the program and the tests can
  import it by the package's name.
- `seto.lock` pins dependency versions and `target/` holds build output; keep the first, ignore the second.
- A test is any program in `tests/` that exits with status `0`; `assert` and `assert_eq` make that easy.
- Debug builds check integer overflow; `--release` builds are faster and wrap instead.

Last in this chapter, make your editor understand Seto: [Editor Support](ch01-04-editor-support.md).
