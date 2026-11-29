# Creating Packages

A **package** is a directory with a manifest file, `seto.toml`, and some source files. It has a name and a
version, it can contain a program, a library, or both, it keeps its tests in a known place, and it can
depend on other packages. Packages are what you share: when you run `seto add mathx` you are adding a
package to yours.

This page shows how to create a package, what the files in it are for, and how to build, run and check it.
[Dependencies and the Lock File](ch10-04-dependencies.md) then covers using other packages, and
[Registries and Publishing](ch10-05-registries-and-publishing.md) sharing yours.

## Creating a program

```sh
$ seto new hello
     Created binary package `hello`
$ cd hello
```

`seto new NAME` makes a directory called `NAME` with three files:

```text
hello/
  seto.toml          the manifest
  src/main.seto      the program
  .gitignore         ignores target/
```

The manifest is small:

```toml
[package]
name = "hello"
version = "0.1.0"

[dependencies]
```

and `src/main.seto` is a hello-world program:

```text
print("Hello, world!")
```

Build and run it with `seto run`:

```sh
$ seto run
   Compiling hello v0.1.0 (/home/me/hello)
    Finished debug
     Running /home/me/hello/target/debug/hello
Hello, world!
```

The compiled program is `target/debug/hello`. It is an ordinary executable that you can copy anywhere.
The first line of the output names what was compiled; if nothing changed, `seto` still compiles again
(the compiler is fast), so you can always trust that the program matches the source.

### The package commands

| Command | What it does |
|---|---|
| `seto build` | compile the package; the program goes to `target/debug/NAME` |
| `seto build --release` | the same with optimisations on and overflow wrapping; output in `target/release/NAME` |
| `seto run` | build, then run the program |
| `seto run -- ARGS` | the same, passing `ARGS` to the program |
| `seto check` | compile to assembly only, to find errors quickly |
| `seto test` | run the programs in `tests/` (see [Testing](ch10-06-testing.md)) |
| `seto tree` | print the package and its dependencies |
| `seto clean` | delete the `target` directory |

```sh
$ seto build
   Compiling hello v0.1.0 (/home/me/hello)
    Finished debug
$ ls target
debug
$ seto build --release
   Compiling hello v0.1.0 (/home/me/hello)
    Finished release
$ ls target
debug  release
$ seto check
    Checking hello v0.1.0 (/home/me/hello)
    Finished checks
$ seto tree
hello v0.1.0 (/home/me/hello)
$ seto clean
     Removed /home/me/hello/target
```

`seto build` also writes `seto.lock` the first time (see the next page). Programs run through `seto run`
get their arguments after `--`: `seto run -- one two`.

## Creating a library

A library is code meant to be imported by others. Create one with `--lib`:

```sh
$ seto new geometry --lib
     Created library package `geometry`
```

```text
geometry/
  seto.toml
  src/lib.seto       the library
  tests/basic.seto   a first test
  .gitignore
```

`src/lib.seto` starts with a function and `tests/basic.seto` with a test for it:

```text
def add(a: i64, b: i64) -> i64:
    return a + b
```

```text
from geometry import add

if add(2, 3) != 5:
    print("add(2, 3) should be 5")
    exit(1)
```

Note that the test imports the library by the package's own name. Run it:

```sh
$ seto test
test tests/basic.seto ... ok

test result: ok. 1 passed; 0 failed
```

## Programs and libraries together

A package may have `src/main.seto` (a program), `src/lib.seto` (a library), or both. Other `.seto` files in
`src/` are the library's submodules. Consider this package, created with `seto new geometry` and then
extended:

```text
geometry/
  seto.toml
  src/main.seto      import geometry.shapes
                     from geometry import describe
                     print(describe(3))
                     print(geometry.shapes.sides("square"))
  src/lib.seto       def describe(n: i64) -> str:
                         return "a shape with " + str(n) + " sides"
  src/shapes.seto    def sides(name: ref[str]) -> i64:
                         if name == "square":
                             return 4
                         return 3
  examples/five.seto import geometry
                     print(geometry.describe(5))
```

The library is imported by the package's name: `import geometry` loads `src/lib.seto`, and
`import geometry.shapes` loads `src/shapes.seto`. The package's own program, its tests and its examples can
all import its library in this way:

```sh
$ seto run
   Compiling geometry v0.1.0 (/home/me/geometry)
    Finished debug
     Running /home/me/geometry/target/debug/geometry
a shape with 3 sides
4
```

When other packages depend on `geometry`, they use exactly the same `import geometry` and
`import geometry.shapes`.

## What each file and folder is for

| Path | Purpose |
|---|---|
| `seto.toml` | the manifest: name, version, dependencies |
| `seto.lock` | the exact versions of every dependency; written by `seto`, commit it for programs |
| `src/main.seto` | the program (optional) |
| `src/lib.seto` | the library that others import by the package name (optional) |
| `src/NAME.seto`, `src/NAME/mod.seto` | other modules of the library: `import pkg.NAME` |
| `tests/*.seto` | tests: each is a program that must exit with status 0 |
| `examples/*.seto` | example programs, included when the package is published |
| `target/` | build output (`debug/`, `release/`, `test/`, `package/`); never edit or commit it |

A package needs at least one of `src/main.seto` and `src/lib.seto`; without either, `seto build` stops with
`the package `nolib` has neither src/main.seto nor src/lib.seto`.

## The manifest

`seto.toml` is a small TOML file. The part you will edit by hand is the `[package]` table:

```toml
[package]
name = "geometry"            # lowercase letters, digits and _, starting with a letter
version = "0.1.0"            # MAJOR.MINOR.PATCH
description = "Shapes and areas"
license = "MIT"

[dependencies]
# filled in by `seto add`

[dev-dependencies]
# used only by `seto test`
```

* **`name`** is required and must be lowercase letters, digits and underscores, starting with a letter. It
  is the name other packages import, so choose it with care.
* **`version`** is required and has three numbers, `MAJOR.MINOR.PATCH`, with an optional pre-release tag
  such as `1.0.0-beta.1`. Raise `MAJOR` for a breaking change, `MINOR` for new features and `PATCH` for
  fixes; the dependency resolver depends on you following this.
* **`description`** and **`license`** are optional text. Publishing without a description prints a warning.
* **`[dependencies]`** lists packages needed to build the package; **`[dev-dependencies]`** lists packages
  needed only by the tests. [The next page](ch10-04-dependencies.md) describes the entries.

A missing or malformed field is reported with the file name:

```sh
$ seto build
seto: error: /home/me/broken/seto.toml: [package] needs a `version`
$ seto build
seto: error: /home/me/broken/seto.toml: `1.0` is not a version (expected MAJOR.MINOR.PATCH)
```

## Creating a package in an existing directory

`seto init` does what `seto new` does but in the current directory, and keeps every file that is already
there. The package is named after the directory unless you give `--name`:

```sh
$ ls
keep.txt
$ seto init
     Created binary package `existing`
$ ls -A
.gitignore  keep.txt  seto.toml  src
$ seto init
seto: error: `/home/me/existing/seto.toml` already exists
```

`seto init --lib` creates a library instead. `seto new` and `seto init` refuse names that are not valid, and
`seto new` refuses to overwrite a directory:

```sh
$ seto new 9lives
seto: error: invalid package name `9lives`: use lowercase letters, digits and `_`, starting with a letter
$ seto new My-App
seto: error: invalid package name `My-App`: use lowercase letters, digits and `_`, starting with a letter
$ seto new geometry
seto: error: the directory `geometry` already exists
```

## Where seto looks for the package

Package commands work on the nearest `seto.toml`, searching from the current directory upwards. That means
you can run `seto test` or `seto run` from any subdirectory of a package, and in a directory with no
manifest above it you get `could not find seto.toml`.

## What `seto build` really does

For a package with dependencies `a` and `b`, `seto build` runs the compiler like this:

```text
setoc build src/main.seto -o target/debug/geometry --package a=<directory of a> --package b=<directory of b>
```

The package's own library is passed the same way, which is why its program, tests and examples can
`import geometry`. If you are curious, the program is compiled from `src/main.seto`, and a library is
compiled and checked as well, so errors in `src/lib.seto` are reported even for a package whose program
does not use it yet.

## Summary

* `seto new NAME` makes a program package, `seto new NAME --lib` a library package, and `seto init` does
  the same in the current directory.
* A package has `seto.toml`, sources in `src/` (`main.seto` and/or `lib.seto`, plus submodules), tests in
  `tests/`, and examples in `examples/`.
* The library is imported by the package's name (`import geometry`, `import geometry.shapes`), including
  from its own program and tests.
* `seto build`, `run`, `check`, `test`, `tree` and `clean` work on the nearest `seto.toml`; the output is in
  `target/`.
