# The Command Line

Two programs make up the toolchain: **`seto`**, the command you normally use, and **`setoc`**, the compiler
that `seto` calls. This page is a reference for both: how to run a single file, the options, what an error
looks like, what exit status you get, and the environment variables that matter. The package commands
(`seto new`, `seto add`, ...) are described on the pages that follow, but they are all listed here too.

`seto version` and `setoc --version` print the version:

```sh
$ seto version
seto 0.1.0
$ setoc --version
setoc 0.1.0
```

## Running one file

```sh
$ seto hello.seto
Hello, world!
```

When the first argument ends in `.seto`, `seto` compiles the file to a temporary program, runs it, and
returns the program's own exit status. Everything after the file name goes to your program:

```sh
$ cat args.seto
print(len(args()))
for a in args():
    print(a)
$ seto args.seto x y
2
x
y
```

The same thing can be written `seto run args.seto x y`.

The other single-file commands each do one job and stop:

| Command | What it does |
|---|---|
| `seto prog.seto [args]` | compile and run (also `seto run prog.seto [args]`) |
| `seto build prog.seto [-o out] [--release]` | write a native executable, named `prog` unless `-o` says otherwise |
| `seto check prog.seto` | type-check and report errors; no executable is made |
| `seto asm prog.seto` | write the generated assembly to `prog.s` |
| `seto version` | print the version |

`check` is the quickest way to find out whether a file is correct; it prints nothing when it is, and exits
with status 0. Errors give status 1:

```sh
$ seto check add.seto
$ echo $?
0
$ seto check bad.seto
bad.seto: error: line 1: 'x' is declared i64, cannot assign str
     1 | x: i64 = "a"
       | ^^^^^^^^^^^^
$ echo $?
1
```

`seto build` produces a standalone program. It does not depend on `seto`, `setoc` or anything else:

```sh
$ seto build hello.seto -o hello
$ ./hello
Hello, world!
```

### Options for one file

| Option | Meaning |
|---|---|
| `-o FILE` | name of the program (for `build`) or of the output file |
| `--release`, `-O` | wrap on integer overflow instead of stopping (see [Build Options](ch10-07-build-options.md)) |
| `--no-opt`, `-O0` | skip the optimizer that improves the generated assembly |
| `--package NAME=DIR` | declare a package so `import NAME` works (repeatable); `seto` does this for you inside a package |

Options go after the file name. The compiler reads options that come **directly** after the file name; the
first argument that is not an option, and everything after it, belongs to your program. So
`seto args.seto --release x y` runs `args.seto` in release mode and gives the program `x` and `y`, while
`seto args.seto x --release` gives the program both `x` and the text `--release`.

## The compiler, `setoc`

`setoc` is the compiler itself. Most of the time you will not call it, but it has a few extras that `seto`
does not repeat:

```text
setoc build <file.seto> [-o output] [--emit-asm] [--release]
setoc run   <file.seto> [--release] [program arguments...]
setoc <file.seto> [-o output] [--emit-asm] [--release]        (same as build)
```

| Option | Meaning |
|---|---|
| `--emit-asm` | write the generated assembly (`<file>.s`) instead of an executable |
| `--emit-ir` | like `--emit-asm`, with the register allocator's decisions as `# regalloc:` comments |
| `--dump-types` | like `--emit-asm`, with a `# types:` comment for each declared variable |
| `--emit-runtime` | write the assembly of the runtime's own sources |
| `--runtime` | the file is a runtime-mode source, not a program |
| `-V`, `--version` | print the version |
| `-h`, `--help` | show the help |

[Build Options](ch10-07-build-options.md) shows what these produce, and
[Reading the Generated Assembly](ch11-06-reading-assembly.md) explains how to read it.

## Package commands

These work on the package whose `seto.toml` is in the current directory or the nearest parent directory.
Run outside a package they report:

```sh
$ cd /tmp && seto build
seto: error: could not find `seto.toml` in `/tmp` or any parent directory
```

| Command | What it does | Page |
|---|---|---|
| `seto new NAME [--lib]` | create a package in a new directory | [Creating Packages](ch10-03-packages.md) |
| `seto init [--lib] [--name N]` | create a package in the current directory | [Creating Packages](ch10-03-packages.md) |
| `seto build [--release] [--locked]` | compile the package and its dependencies | [Creating Packages](ch10-03-packages.md) |
| `seto run [--release] [-- ARGS]` | build and run the package's program | [Creating Packages](ch10-03-packages.md) |
| `seto check` | type-check without linking | [Creating Packages](ch10-03-packages.md) |
| `seto clean` | delete `target/` | [Creating Packages](ch10-03-packages.md) |
| `seto test [FILTER]` | run the programs in `tests/` | [Testing](ch10-06-testing.md) |
| `seto add DEP` | add a dependency | [Dependencies](ch10-04-dependencies.md) |
| `seto remove NAME` | remove a dependency | [Dependencies](ch10-04-dependencies.md) |
| `seto update [NAME]` | re-resolve to newer versions | [Dependencies](ch10-04-dependencies.md) |
| `seto fetch` | download every dependency | [Dependencies](ch10-04-dependencies.md) |
| `seto tree` | print the dependency tree | [Dependencies](ch10-04-dependencies.md) |
| `seto package` | build the package tarball | [Registries](ch10-05-registries-and-publishing.md) |
| `seto publish` | publish to a registry | [Registries](ch10-05-registries-and-publishing.md) |
| `seto search [TEXT]` | list registry packages | [Registries](ch10-05-registries-and-publishing.md) |
| `seto install` | build a program and install it | [Registries](ch10-05-registries-and-publishing.md) |
| `seto help [COMMAND]` | help for one command | |

`seto help` shows the full list, and `seto help add` (or `seto add --help`) the usage of one command:

```sh
$ seto help add
usage: seto add <name>[@req] [--dev]
       seto add <name> --git <url> [--tag <t> | --branch <b> | --rev <r>] [--dev]
       seto add [<name>] --path <dir> [--dev]

Add a dependency to seto.toml and update seto.lock. Without a requirement the newest registry release is used as ^MAJOR.MINOR.
```

Options accepted by most package commands:

| Option | Meaning |
|---|---|
| `--release` | optimise and wrap on overflow; output goes to `target/release` |
| `--registry WHERE` | the registry to use (a directory, `git+URL` or an `http(s)` URL) |
| `--locked` | fail instead of changing `seto.lock` |

## How errors look

**Compile errors** name the file, the line and the problem, then show the line with a marker under it. The
compiler stops at the first one. When the error is in an imported module, the file name is that module's:

```text
bad.seto: error: line 1: 'x' is declared i64, cannot assign str
     1 | x: i64 = "a"
       | ^^^^^^^^^^^^
```

**Run-time errors** are written to standard error as `seto: ` and a message, and the program exits with
status 1. A message that has a source position includes the line number:

```text
seto: line 2: list index out of range
seto: integer overflow
seto: integer division or modulo by zero
seto: panic: assertion failed
```

**Tool errors** (`seto` itself, not your program) are written as `seto: error: ` and a message, again with
status 1:

```text
seto: error: unknown command `frobnicate` (try `seto help`)
seto: error: could not find `seto.toml` in `/tmp` or any parent directory
```

**Exit status.** `seto` returns 0 on success and 1 on any failure of its own. When it runs your program it
returns *the program's* status, so shell scripts can test it:

```sh
$ seto exits.seto; echo "status $?"
status 3
```

## Environment variables

| Variable | Used by | Meaning |
|---|---|---|
| `SETO_PATH` | compiler | extra directories to search for modules (colon-separated) |
| `SETOC` | `seto` | path of the compiler to use; otherwise `setoc` next to `seto`, then in `PATH` |
| `SETO_HOME` | `seto` | the cache and configuration directory (default `~/.seto`) |
| `SETO_REGISTRY` | `seto` | the default registry |
| `SETO_JOBS` | `seto` | how many downloads, compiles or tests run at once (default: one per CPU core; `-j n` overrides it) |
| `SETO_DEBUG_LEAKS` | your program | set to `1` to make a program report heap objects it did not free |
| `SETOC_OPT=0` | compiler | skip the optimizer (same as `--no-opt`) |
| `SETOC_IR=0` | compiler | skip the register-based back end for integer functions |
| `SETOC_REGALLOC=0` | compiler | skip register promotion |
| `SETOC_AS_PAD=0` | compiler | do not ask the assembler to pad branches |
| `SETO_HOSTS`, `SETO_RESOLV_CONF` | your program | redirect the network resolver ([Networking](ch09-06-networking.md)) |

The `SETOC_*` switches exist for debugging the compiler; you should never need them. The ones you will
use are `SETO_PATH`, `SETO_HOME`, `SETO_REGISTRY` and `SETO_DEBUG_LEAKS`.

## Putting `seto` on your path

The installers described in [Installation](ch01-01-installation.md) put `seto` and `setoc` in
`~/.local/bin`. `seto` looks for `setoc` in its own directory first, so the two should be kept together.

## Summary

* `seto file.seto [args]` compiles and runs a file; `seto build`, `check` and `asm` do the other single-file
  jobs; `setoc` is the compiler with a few extra options.
* Any other word is a package command that works on the nearest `seto.toml`.
* Compile errors show the file, line and source; run-time errors start with `seto:`; the exit status is the
  program's own when `seto` runs it, and 1 for tool failures.
* A handful of environment variables (`SETO_PATH`, `SETO_HOME`, `SETO_REGISTRY`, `SETO_DEBUG_LEAKS`,
  `SETOC`) configure behaviour.
