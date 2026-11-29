# Getting started

## Install

Seto is built from source. You need a Rust toolchain (to build the compiler) and the GNU binutils
(`as` and `ld`). Programs are linked statically with no libc, so no C compiler is needed to *use* Seto.

```sh
git clone https://github.com/xi6th/seto-lang && cd seto-lang
./install.sh
```

`install.sh` builds the compiler and puts one command, `seto`, in `~/.local/bin` (`PREFIX=/usr/local
./install.sh` for another place). The compiler `setoc` is installed next to it and `seto` calls it, so
`seto` is the only command you type. Nothing needs the repository afterwards.

## Run a program

```sh
seto hello.seto                 # compile to a temporary binary and run it, like python3 hello.py
seto hello.seto arg1 arg2       # arguments go to your program
seto build hello.seto -o hello  # a standalone native executable
./hello
seto check hello.seto           # report errors without linking
seto asm hello.seto             # write the generated assembly to hello.s
```

| Option | Effect |
|---|---|
| `--release`, `-O` | wrap on integer overflow instead of stopping with an error |
| `--no-opt`, `-O0` | skip the assembly optimizer |
| `--package NAME=DIR` | declare a package for `import NAME` |

`SETO_DEBUG_LEAKS=1 ./hello` makes a program report any heap object it failed to free.
`setoc` (the compiler on its own) accepts the same options if you prefer to call it directly.

## Projects

`seto` creates and builds packages:

```sh
seto new hello && cd hello && seto run
seto add mathx                 # a dependency from the registry in $SETO_REGISTRY
```

See [PACKAGES.md](PACKAGES.md) for the manifest, registries, the lock file and every command.

## Editor

The VS Code extension in [editors/vscode](../editors/vscode) gives syntax highlighting, snippets, error
squiggles and a Run button. Install it with `editors/vscode/install.sh` and reload the window.

## Next

Read the [tour](TOUR.md).
