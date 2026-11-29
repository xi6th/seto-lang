# Getting started

## Install

**Prebuilt** (no Rust needed). You need only the GNU binutils (`as` and `ld`) and `curl`:

```sh
curl -fsSL https://github.com/xi6th/seto-lang/releases/latest/download/get.sh | sh
```

This downloads the latest release for x86-64 Linux, checks its SHA-256, puts `seto` and `setoc` in
`~/.local/bin` (`PREFIX=/usr/local` for another place, `SETO_VERSION=v0.1.0` for a specific release), and
installs the VS Code extension if VS Code is found (`NO_EDITOR=1` skips it).

**From source** (needs a Rust toolchain to build the compiler):

```sh
git clone https://github.com/xi6th/seto-lang && cd seto-lang
./install.sh
```

Either way, `seto` is the only command you type: the compiler `setoc` is installed next to it and `seto`
calls it. Nothing needs the repository or Rust afterwards, because programs link with no libc and the
runtime is built into the compiler.

## Run a program

```sh
seto hello.seto                 # compile to a temporary binary and run it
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

Both installers also install the Seto extension into VS Code (or VSCodium, or Cursor) when it finds one:
syntax highlighting, snippets, error squiggles and a Run button. Reload the editor window afterwards.
Use `./install.sh --no-editor` to skip it. To install the extension alone, run
`code --install-extension editors/vscode/seto-0.1.0.vsix`, and `editors/vscode/build-vsix.py` rebuilds
that file from source.

## Next

Next, write your first program in the following chapter.
