# Packages and the `seto` tool

`seto` is the package manager and build tool. It reads a manifest
(`seto.toml`), resolves and downloads dependencies, records the exact versions in `seto.lock`, and calls
the compiler (`setoc`) with everything it needs. It is written in Rust with no external crates, and needs
only `tar`, `gzip`, and, for git and HTTP sources, `git` and `curl`.

```text
$ seto new geometry --lib
$ cd geometry
$ seto add mathx          # newest release from the registry, written as ^MAJOR.MINOR
$ seto test
```

## A package

A package is a directory with a `seto.toml` and some sources:

```text
geometry/
  seto.toml
  seto.lock          written by seto; commit it for programs
  src/main.seto      the program (optional)
  src/lib.seto       the library other packages import (optional)
  src/shapes.seto    other modules: `import geometry.shapes`
  tests/*.seto       tests: each is a program that must exit with status 0
  examples/*.seto    packaged with the sources
  target/            build output (debug/, release/, test/, package/); ignored by git
```

A package may have a program, a library, or both. The library is imported by the package name, so
`geometry` above provides `import geometry` (the file `src/lib.seto`) and `import geometry.shapes`
(`src/shapes.seto`). A package's own program and tests can import its library the same way.

All modules share one namespace per build, so the dependency graph has exactly **one version of each
package**. Two packages may each have an internal module called `utils` without clashing, because
module names are made unique per package by the compiler.

## The manifest

```toml
[package]
name = "geometry"            # lowercase letters, digits and _, starting with a letter
version = "0.1.0"            # MAJOR.MINOR.PATCH, optionally with -prerelease
description = "Shapes and areas"
license = "MIT"

[dependencies]
mathx = "1.2"                                              # from the registry
utils = { path = "../utils" }                              # a directory on disk
fmt = { git = "https://example.org/fmt.git", tag = "v1.0.0" }   # a git repository

[dev-dependencies]           # only for `seto test`
check = "0.3"
```

Dependency forms:

| form | meaning |
|------|---------|
| `name = "1.2"` | a registry package whose version matches the requirement |
| `name = { version = ">=1.0, <2.0" }` | the same, as a table |
| `name = { path = "../dir" }` | a package in a directory, relative to this manifest |
| `name = { git = "url" }` | a git repository (its default branch) |
| `name = { git = "url", tag = "v1" }` | a tag; `branch = "..."` and `rev = "..."` also work |

The key must be the dependency's own package name. A path or git repository holds one package, its
`seto.toml` at the top.

### Version requirements

| requirement | allows |
|-------------|--------|
| `1.2.3`, `^1.2.3` | `>=1.2.3, <2.0.0` (caret is the default) |
| `1.2`, `^1.2` | `>=1.2.0, <2.0.0` |
| `^0.3.1` | `>=0.3.1, <0.4.0` (before 1.0 the minor version is the breaking one) |
| `^0.0.3` | exactly `0.0.3` |
| `~1.2.3` | `>=1.2.3, <1.3.0` |
| `=1.2.3` | exactly that version |
| `>=1.0, <2.0` | all comparators must hold (`>`, `>=`, `<`, `<=`, `=`) |
| `1.*`, `1.2.*`, `*` | any version with that prefix |

Pre-release versions (`1.0.0-beta.1`) are only chosen when the requirement names a pre-release of the
same `MAJOR.MINOR.PATCH`.

## Resolution and the lock file

`seto build` (and `run`, `test`, `check`, `tree`, ...) first makes sure `seto.lock` matches the manifest:

- If the lock file still describes the manifest (every dependency present and matching, nothing stale,
  path packages unchanged) it is used as is. That needs no network.
- Otherwise the dependencies are resolved: for each package the highest matching version is tried first,
  with **backtracking**: if a later requirement conflicts, older releases of earlier choices are tried
  before giving up. Versions already in the lock file are preferred, so adding a dependency does not
  upgrade others. Yanked releases are skipped (unless already locked).
- When no solution exists the error names the package, the versions available and who required what:

```text
seto: error: conflicting requirements for `utils`: v1.1.0 was selected because app v0.1.0 requires `^1`, but mathx v1.1.0 requires `^2.0`
```

Dependency cycles are errors too (`cyclic dependency: a -> b -> a`).

`seto update` re-resolves everything to the newest allowed versions; `seto update name` only moves
`name` (and what it needs). `--locked` makes a command fail instead of changing the lock file, which is
what CI should use.

```toml
# seto.lock
version = 1

[[package]]
name = "mathx"
version = "1.0.0"
source = "registry+/srv/seto-registry"
checksum = "3f7a...e1"
dependencies = ["utils"]

[[package]]
name = "utils"
version = "1.1.0"
source = "path+../utils"
dependencies = []
```

Sources are `registry+<registry>`, `path+<directory relative to the manifest>` and
`git+<url>[?tag=..|?branch=..|?rev=..]#<commit>`. A git dependency stays on the locked commit until
`seto update`. Registry packages carry the SHA-256 of their tarball, which is verified on every
download.

## Registries

A registry is a directory tree:

```text
index/<name>                  one TOML file per package, one [[version]] table per release
packages/<name>-<vers>.tar.gz the release tarballs
```

```toml
# index/mathx
[[version]]
vers = "1.0.0"
checksum = "3f7a...e1"        # sha256 of packages/mathx-1.0.0.tar.gz
yanked = false                # true: never chosen for new resolutions
description = "Math helpers"
deps = [{ name = "utils", req = "^1.0" }]
```

It can be served three ways, and the same text is used everywhere (`--registry`, `SETO_REGISTRY`, or
`registry = "..."` in `$SETO_HOME/config.toml`, in that order):

| location | meaning |
|----------|---------|
| `/srv/reg` or `file:///srv/reg` | a local directory (also a shared mount); `seto publish` writes to it |
| `git+https://host/reg.git` | a git repository with that layout, cloned and updated into the cache |
| `https://host/reg` | a static HTTP(S) server, fetched with `curl` (`index/<name>`, `packages/...`) |

Everything is cached under `$SETO_HOME` (default `~/.seto`): `registry/` (git clones and downloaded
indexes), `pkg/<name>-<vers>/` (verified, unpacked releases), `git/` (dependency repositories and
checkouts) and `bin/` (programs from `seto install`).

A package with a bad checksum is never unpacked: `checksum mismatch for mathx v1.0.0: ...`.

### Publishing

`seto publish` checks the manifest, builds the package, creates a reproducible tarball and adds it to
the registry. A published package may only depend on registry packages (no `path` or `git`
dependencies; dev-dependencies are not published). An existing version is never overwritten: bump
`version` first. To yank a release, set `yanked = true` in its index entry.

For a local directory registry the tarball and index entry are written directly. For git and HTTP
registries seto cannot write, so it prints the steps instead: copy the tarball to `packages/`, append
the printed `[[version]]` table to `index/<name>`, then commit and push or upload.
`seto publish --dry-run` does everything except writing to the registry.

## Commands

| command | what it does |
|---------|--------------|
| `seto new <name> [--lib]` | create a package in a new directory (program, or library with a test) |
| `seto init [--lib] [--name n]` | create a package in the current directory, keeping existing files |
| `seto build [-j n] [--release] [--locked]` | resolve, fetch, then compile to `target/debug/<name>` (or `target/release`); a library is checked as well |
| `seto run [-j n] [--release] [-- args]` | build, then run the program with the arguments |
| `seto test [filter] [-j n]` | compile and run each `tests/*.seto` against the package and its dev-dependencies; exit status 1 if any fails |
| `seto check [-j n]` | compile to assembly without linking, for quick error checking |
| `seto add <name>[@req]` | add a registry dependency (newest release as `^MAJOR.MINOR` without `@req`) |
| `seto add <name> --git <url> [--tag t \| --branch b \| --rev r]` | add a git dependency |
| `seto add [<name>] --path <dir>` | add a path dependency |
| `seto add ... --dev` | add to `[dev-dependencies]` instead |
| `seto remove <name>` | remove a dependency from the manifest and the lock |
| `seto update [name]` | re-resolve to newer versions |
| `seto fetch [-j n]` | download and verify everything in the lock file, several packages at a time |
| `seto tree` | print the dependency tree with versions and sources |
| `seto package` | create `target/package/<name>-<version>.tar.gz` and print its checksum |
| `seto publish [--registry r] [--dry-run]` | publish to a registry |
| `seto search [text]` | list registry packages whose name contains the text (local and git registries) |
| `seto install [--path dir]` | build a program in release mode and copy it to `$SETO_HOME/bin` |
| `seto clean` | remove `target/` |
| `seto help [command]` | help |

## Parallel jobs

`seto` uses every CPU core. `-j n` (or `--jobs n`, or the environment variable `SETO_JOBS`) sets how many
jobs run at once; the default is the number of cores and `-j1` is fully sequential. The commands that fetch,
compile or test (`build`, `run`, `check`, `test`, `fetch`) take it. A bad value (`-j0`, `-jmany`) is an error.

What runs in parallel:

* **Downloads.** The packages of the lock file are downloaded, checksum-verified and unpacked on several
  threads. Packages from the same git repository are fetched one after another, because they share a checkout.
* **Tests.** `seto test` compiles and runs the programs in `tests/` on several threads. Their output is
  captured and shown in test order as it becomes available, so it reads the same for every `-j`. A test gets an
  empty standard input, and runs in the package directory, so tests that write to the same file should be run
  with `-j1`.
* **The library and the program** of one package are compiled at the same time. If both fail, the library's
  messages are shown, as when they were compiled one after the other.

The dependencies themselves are not compiled one by one: `setoc` receives every package directory
(`--package name=dir`) and compiles the program with all of them in one run, so there is no separate compile
step per dependency to spread over the cores.

Everything else is unchanged by the number of jobs: the same files are produced, the lock file is the same, and
when something fails the message is that of the first failing item in order (a failure stops new work; the jobs
already running finish).

Measured with `tests/pkg/bench_parallel.sh` on 12 cores (best of 5, milliseconds):

| | `-j1` | `-j12` | speedup |
|---|---:|---:|---:|
| `seto fetch`, 30 registry packages, cold cache | 416 | 70 | 5.9x |
| `seto test`, 40 test programs | 1019 | 189 | 5.4x |
| `seto build`, a library and a program | 47 | 28 | 1.7x |

`seto add` and `seto remove` edit `seto.toml` in place, keeping comments and layout, and undo the
edit if the dependencies then fail to resolve.

```text
$ seto tree
app v0.1.0 (/home/me/app)
├── mathx v1.0.0
│   └── utils v1.1.0
└── fmt v1.0.0 (git https://example.org/fmt.git#9c1f02ab)
[dev-dependencies]
└── check v0.3.2
```

Errors are printed as `seto: error: ...` on stderr and the exit status is 1. The compiler is looked up
as `$SETOC`, then `setoc` next to the `seto` executable, then in `PATH`. `$SETO_JOBS` is the default for `-j`.

## How packages reach the compiler

For a package with dependencies `a` and `b`, `seto build` runs

```text
setoc build src/main.seto -o target/debug/geometry --package a=<dir of a> --package b=<dir of b>
```

where each directory is the package root (`$SETO_HOME/pkg/a-1.0.0`, a git checkout, or the path). The
compiler maps `import a` to `<dir>/src/lib.seto` and `import a.sub` to `<dir>/src/sub.seto`. The
package's own library is passed the same way, which is why its program and tests can import it.
