# Getting started

## Install

Seto is built from source. You need a Rust toolchain (to build the compiler) and the GNU binutils
(`as` and `ld`). Programs are linked statically with no libc, so no C compiler is needed to *use* Seto.

```sh
git clone https://github.com/xi6th/seto-lang && cd seto-lang
cargo build --release          # builds setoc (the compiler) and seto (the package manager)
```

The binaries are `target/release/setoc` and `target/release/seto`. Put them on your PATH, for example:

```sh
ln -s "$PWD"/target/release/setoc ~/.local/bin/setoc
ln -s "$PWD"/target/release/seto  ~/.local/bin/seto
```

## Run a program

```sh
setoc run hello.seto                   # compile to a temporary binary and run it, like python3 hello.py
setoc build hello.seto -o hello        # a standalone native executable
./hello
```

| Option | Effect |
|---|---|
| `--release`, `-O` | wrap on integer overflow instead of stopping with an error |
| `--emit-asm` | write the generated assembly instead of an executable |
| `--no-opt`, `-O0` | skip the assembly optimizer |
| `--package NAME=DIR` | declare a package for `import NAME` |

`SETO_DEBUG_LEAKS=1 ./hello` makes a program report any heap object it failed to free.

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
