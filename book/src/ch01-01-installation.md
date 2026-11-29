# Installation

Before downloading anything, run `uname -m` to check the architecture of the Linux environment
where you plan to run Seto. The prebuilt release in this guide targets `x86_64`. You'll use
the verification commands below to check the installation from that same environment.

This page installs `seto` and its compiler `setoc`. There are two ways: download a **prebuilt release**
(the quick way, and the one most people want) or **build from source**. Either way you end up with the
same two programs in the same place.

## Before you start

Check that your machine has an x86-64 Linux system and the GNU binutils:

```sh
uname -sm        # should print: Linux x86_64
as --version     # the GNU assembler
ld --version     # the GNU linker
```

If `as` or `ld` is missing, install the `binutils` package with your system's package manager. On Debian
and Ubuntu:

```sh
sudo apt install binutils
```

On Fedora, `sudo dnf install binutils`; on Arch, `sudo pacman -S binutils`.

Why does Seto need them? The compiler produces assembly text and hands it to `as` and `ld` to turn into an
executable (the diagram in the [previous page](ch01-00-getting-started.md) shows the steps). The binutils are the only extra tools Seto
needs, and the programs it produces need nothing installed to run.

## Option 1: install a prebuilt release

Run the installer script with `curl`. It needs nothing but `curl`, `tar` and the binutils:

```sh
curl -fsSL https://github.com/xi6th/seto-lang/releases/latest/download/get.sh | sh
```

Here is what the script does, step by step, so there is no mystery in it:

1. It checks that it is running on x86-64 Linux and warns if `as` or `ld` is not found.
2. It downloads `seto-x86_64-linux.tar.gz`, the latest release, and its checksum file.
3. It verifies the SHA-256 checksum. If the file is damaged or has been tampered with, it stops and
   installs nothing.
4. It unpacks the archive and copies two programs, `seto` and `setoc`, into `~/.local/bin`.
5. If it finds Visual Studio Code (or VSCodium, or Cursor), it installs the Seto extension into it.
6. It tells you if `~/.local/bin` is not on your `PATH`, and what line to add to fix that.

The programs in the release are fully static executables, so they run on any x86-64 Linux regardless of
which distribution or library versions you have.

You can change the script's behaviour with environment variables placed before `sh`:

| Variable | Effect | Example |
|---|---|---|
| `PREFIX` | Install into `$PREFIX/bin` instead of `~/.local/bin` | `PREFIX=/usr/local` |
| `SETO_VERSION` | Install a specific release instead of the latest | `SETO_VERSION=v0.1.0` |
| `NO_EDITOR` | Do not install the editor extension | `NO_EDITOR=1` |

For example, to install a particular version without touching your editor:

```sh
curl -fsSL https://github.com/xi6th/seto-lang/releases/latest/download/get.sh | SETO_VERSION=v0.1.0 NO_EDITOR=1 sh
```

If you prefer to read a script before running it (a good habit), download it first, open it, then run it:

```sh
curl -fsSL -o get.sh https://github.com/xi6th/seto-lang/releases/latest/download/get.sh
less get.sh
sh get.sh
```

## Option 2: build from source

Building from source needs a Rust toolchain, because the compiler itself is written in Rust. Install one
from <https://rustup.rs> if you do not have it, then:

```sh
git clone https://github.com/xi6th/seto-lang
cd seto-lang
./install.sh
```

`install.sh` checks that `cargo`, `as` and `ld` exist, builds the compiler in release mode, copies `seto`
and `setoc` into `~/.local/bin` (or `$PREFIX/bin` if you set `PREFIX`), and installs the editor extension
if it finds an editor. Pass `--no-editor` to skip that last step:

```sh
./install.sh --no-editor
```

Building takes a few minutes the first time. You only need Rust for this step: once `seto` and `setoc`
are installed they do not use it, and you can even delete the cloned folder. The compiler carries its
runtime inside itself.

If you are working on the compiler, the repository's `./x` script wraps the common tasks:
`./x build` builds, `./x test` runs the test suite, and `./x all` runs everything the project's automated
checks run.

## Check that it works

Open a new terminal (so your `PATH` is up to date) and ask each program for its version:

```sh
seto --version
setoc --version
```

```text
seto 0.1.0
setoc 0.1.0
```

Then write and run a one-line program. Create a file called `hello.seto` containing:

```seto
print("It works!")
```

```text
It works!
```

and run it:

```sh
seto hello.seto
```

```text
It works!
```

The very first time you compile anything, the compiler also builds its runtime, which takes about a third
of a second. The result is saved in your system's temporary directory (in a folder named
`setoc-rt-` followed by a hash), and every later compile reuses it, so compiling a small program takes
only a few milliseconds.

## Where everything lives

| What | Where |
|---|---|
| The `seto` and `setoc` programs | `~/.local/bin` (or `$PREFIX/bin`). `seto` looks for `setoc` in its own folder first, so keep the two together. |
| The compiled runtime cache | the temporary directory, in `setoc-rt-<hash>`. Safe to delete; it is rebuilt on demand. |
| Downloaded dependencies and settings | `$SETO_HOME`, which defaults to `~/.seto`. It does not exist until you use dependencies. |

A few environment variables change how the tools behave:

| Variable | Meaning |
|---|---|
| `SETO_HOME` | Where `seto` keeps its cache and configuration (default `~/.seto`). |
| `SETO_REGISTRY` | The default package registry. See [Registries and Publishing](ch10-05-registries-and-publishing.md). |
| `SETOC` | The path of the compiler that `seto` should run, if it is not next to `seto` or on the `PATH`. |
| `SETO_PATH` | Extra folders to search for imported modules. See [Modules](ch10-01-modules.md). |
| `SETO_DEBUG_LEAKS` | Set to `1` when running a compiled program to make it report any memory it failed to free. See [Scopes, Drops and Destructors](ch03-03-scopes-and-drops.md). |

## Updating and uninstalling

To update, run the installer again: it replaces the old programs with the new ones. To go back to a
particular release, set `SETO_VERSION`.

To uninstall, delete the two programs and, if you want, the cache:

```sh
rm ~/.local/bin/seto ~/.local/bin/setoc
rm -rf ~/.seto /tmp/setoc-rt-*
```

If you installed the editor extension, remove it from the Extensions panel of your editor.

## When something goes wrong

If the shell reports that it cannot find the command, start with the installation location and
your `PATH`. Once `seto` starts, a message about a missing assembler or linker is a different
problem. You can solve these in order without reinstalling everything.

**`seto: command not found`.** The programs are installed, but the folder is not on your `PATH`. Add this
line to `~/.bashrc` (or your shell's equivalent) and open a new terminal:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

**`setoc: assembling program: could not start (No such file or directory (os error 2))`.** The compiler
could not find the assembler `as` (or the linker `ld`, with a similar message). Install the `binutils`
package as shown above.

**The download fails or the checksum does not match.** Nothing was installed. Check your network and try
again. If you are behind a proxy, make sure `curl` is configured for it.

**``could not run `setoc` ... (is setoc installed next to seto, or in PATH?)``.** `seto` could not find the
compiler. Keep `setoc` in the same folder as `seto`, or set the `SETOC` variable to its full path.

## Check your understanding

Before continuing, open a fresh terminal and repeat the verification commands above. This
checks that a new shell can find the tools, which matters if the installer just changed your
shell configuration.

## Summary

- Seto needs an x86-64 Linux machine with the GNU binutils (`as` and `ld`), and nothing else to run.
- The quick install is one `curl` command; building from source needs Rust and `./install.sh`.
- Both put `seto` and `setoc` in `~/.local/bin`; `seto` is the command you use, and it calls `setoc`.
- `seto --version` confirms that it worked, and a one-line program confirms that compiling works.

Next, write your first program: [Hello, World!](ch01-02-hello-world.md)
