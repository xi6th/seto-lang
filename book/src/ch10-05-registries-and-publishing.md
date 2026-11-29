# Registries and Publishing

A **registry** is a collection of packages that `seto` can search and download from. It is where
`seto add mathx` finds `mathx`, and where `seto publish` puts your own package. This page explains what a
registry is made of, the three ways to host one, how `seto` chooses which to use, and how to package,
publish, search for, install and withdraw packages.

There is no single central registry built in: you choose one with a command-line option, an environment
variable or a configuration file. A registry can be a folder on your disk, a shared network drive, a git
repository, or a plain web server, which makes it easy to run a private one for a team.

## What a registry is

A registry is a directory tree with two parts:

```text
index/<name>                    one file per package, with one entry per release
packages/<name>-<version>.tar.gz   the release archives
```

The index file for a package lists its releases in TOML. Here is the file `index/mathx` after publishing
version 1.0.0 of a package that depends on `utils`:

```toml
[[version]]
vers = "1.0.0"
checksum = "94918b3bea8536f86d8e7889ee3324204cdecb48bb7fb33278ad02497243530a"
yanked = false

[[version.deps]]
name = "utils"
req = "^1.0"
```

Each `[[version]]` entry has:

| Key | Meaning |
|---|---|
| `vers` | the version, `MAJOR.MINOR.PATCH` |
| `checksum` | the SHA-256 of `packages/<name>-<vers>.tar.gz` |
| `yanked` | `true` means "do not choose this for new projects" |
| `deps` | the dependencies, each with a `name` and a `req` (version requirement) |
| `description` | optional text describing the package |

The resolver reads only the small index files to decide which versions to use. A package archive is
downloaded only when a build needs it.

## Choosing a registry

`seto` takes the registry from the first of these that is set:

1. the **`--registry`** option of the command;
2. the **`SETO_REGISTRY`** environment variable;
3. a line `registry = "..."` in **`$SETO_HOME/config.toml`** (the default for `$SETO_HOME` is `~/.seto`).

The value says both where the registry is and how to reach it:

| Value | Meaning |
|---|---|
| `/srv/registry` or `file:///srv/registry` | a directory on this machine (a shared mount works too). `seto publish` writes to it directly |
| `git+https://host/registry.git` | a git repository with that layout, cloned into the cache and updated as needed |
| `https://host/registry` | a static web server that serves `index/<name>` and `packages/...`; files are fetched with `curl` |

If no registry is configured, a command that needs one says so and tells you the three ways to set it:

```sh
$ seto build
seto: error: no registry is configured: pass --registry, set SETO_REGISTRY, or put `registry = "..."` in $SETO_HOME/config.toml (required by app2 v0.1.0)
```

A package that only depends on paths and git repositories never needs a registry.

A one-time setup for a team is a line in the configuration file:

```sh
$ cat ~/.seto/config.toml
registry = "git+https://git.example.org/team/registry.git"
```

### Where things are kept

`$SETO_HOME` (by default `~/.seto`) is the cache:

| Folder | Contents |
|---|---|
| `registry/` | clones of git registries and downloaded indexes |
| `pkg/<name>-<vers>/` | verified, unpacked releases |
| `git/` | repositories of git dependencies and their checkouts |
| `bin/` | programs installed by `seto install` |

Deleting the cache is always safe: `seto fetch` fills it again.

## Packaging a release

`seto package` creates the archive that would be published and prints its checksum, without publishing:

```sh
$ cd utils
$ seto package
    Packaged 3 files into target/package/utils-1.0.0.tar.gz
sha256 aaaa0f7be567055cbb838c96fcba831748c3bc6112f81c89cc7df0d610a3bd3f
$ ls target/package
utils-1.0.0.tar.gz
```

The archive holds `seto.toml`, the sources in `src/`, and the `tests/` and `examples/` directories, but not
`target/`:

```sh
$ tar -tzf target/package/utils-1.0.0.tar.gz
utils-1.0.0/
utils-1.0.0/seto.toml
utils-1.0.0/src/
utils-1.0.0/src/lib.seto
utils-1.0.0/tests/
utils-1.0.0/tests/basic.seto
```

It is reproducible: packaging the same sources twice gives the same bytes and so the same checksum.

## Publishing

`seto publish` checks the manifest, builds the package, makes the archive, and adds it to the registry:

```sh
$ seto publish
seto: warning: the package has no `description` in [package]
   Compiling utils v1.0.0 (/home/me/demo/utils)
    Finished debug
    Packaged 3 files, sha256 aaaa0f7be567055c
   Published utils v1.0.0 to /home/me/demo/registry
```

After this the registry directory contains

```text
index/utils
packages/utils-1.0.0.tar.gz
```

and the index entry is

```toml
[[version]]
vers = "1.0.0"
checksum = "aaaa0f7be567055cbb838c96fcba831748c3bc6112f81c89cc7df0d610a3bd3f"
yanked = false
deps = []
```

Add a `description` to `[package]` (and a `license`) to silence the warning.

Before publishing for real, `--dry-run` does everything except writing to the registry:

```sh
$ seto publish --dry-run
seto: warning: the package has no `description` in [package]
   Compiling utils v1.0.0 (/home/me/demo/utils)
    Finished debug
    Packaged 3 files, sha256 aaaa0f7be567055c
     Dry run would publish utils v1.0.0 to /home/me/demo/registry; nothing was written
```

### The rules of publishing

* **A version is never overwritten.** Publishing the same version twice is an error; raise the version in
  `seto.toml` first:

  ```sh
  $ seto publish
  seto: error: utils v1.0.0 is already published to /home/me/demo/registry; bump the version in seto.toml
  ```

  This is what makes `seto.lock` trustworthy: version 1.0.0 means the same code forever.
* **Only registry dependencies.** A published package may depend on other registry packages, but not on
  `path` or `git` dependencies, since users could not find them:

  ```sh
  $ seto publish --registry /home/me/demo/registry
  seto: error: cannot publish: the dependency `pathdep` is a path dependency (path `/home/me/demo/pathdep`); published packages may only depend on registry packages
  ```

  Dev-dependencies are not published.
* **Follow the version rules.** Raise `MAJOR` for a change that can break a user's code, `MINOR` for new
  features, `PATCH` for fixes. Other packages depend on a range such as `^1.2`, and trust you.

### Registries that `seto` cannot write to

For a git or an HTTP registry, `seto publish` cannot write the files itself, so it does all the other work
and tells you the remaining steps, including the exact text to add to the index:

```sh
$ seto publish --registry https://example.org/registry
   Compiling lib2 v1.0.0 (/home/me/demo/lib2)
    Finished debug
    Packaged 3 files, sha256 37247462de6f3aa5
The registry https://example.org/registry is not a local directory, so seto cannot write to it. To publish:
  1. copy /home/me/demo/lib2/target/package/lib2-1.0.0.tar.gz to packages/lib2-1.0.0.tar.gz in the registry
  2. append this to index/lib2 in the registry:

[[version]]
vers = "1.0.0"
checksum = "37247462de6f3aa5f5ec413007690237b0a65ba94f4a0f1d49ddb68285bf677c"
yanked = false
deps = []

  3. commit and push (git registry) or upload both files (HTTP registry)
```

The same three steps work for a git registry: copy the archive into `packages/`, append the entry, commit
and push. After that, everyone using the registry can see the release.

## Searching

`seto search` lists the packages of a registry whose name contains some text, with their newest version.
Without text it lists them all:

```sh
$ seto search
mathx = "1.0.0"
utils = "1.0.0"
$ seto search ma
mathx = "1.0.0"
```

Searching works on local and git registries. A plain web server has no directory listing to search, and
says so:

```sh
$ seto search --registry https://example.org/registry
seto: error: searching needs a local or git registry (an HTTP registry has no listing)
```

## Installing programs

`seto install` builds a package's program in release mode and copies it into `$SETO_HOME/bin`, which makes
it a command you can run from anywhere once that directory is on your `PATH`:

```sh
$ cd app
$ seto install --path .
   Compiling app v0.1.0 (/home/me/demo/app)
    Finished release
   Installed app v0.1.0 to /home/me/.seto/bin/app
seto: warning: /home/me/.seto/bin is not in your PATH
$ ~/.seto/bin/app
20
```

(The warning appears while `bin` is not yet in `PATH`; add it to your shell's start-up file.)

## Yanking a release

If a release turns out to be bad, you cannot delete it (that would break every lock file that mentions it),
but you can **yank** it: set `yanked = true` in its entry in the registry's `index/<name>` file. A yanked
release is never chosen when dependencies are resolved for a new project; projects whose `seto.lock`
already names it keep working until they run `seto update`.

```toml
[[version]]
vers = "1.1.0"
checksum = "589faa0d4cdd4ca7d9674d9539a134660beb5486751c2fcba9e2734bd092e7b6"
yanked = true
deps = []
```

A new project then gets the previous release:

```sh
$ seto new app2
$ cd app2
$ seto add mathx
      Adding mathx v1.0.0
      Adding utils v1.0.0
      Adding mathx ^1.0 to dependencies
$ seto tree
app2 v0.1.0 (/home/me/demo/app2)
└── mathx v1.0.0
    └── utils v1.0.0
```

(`utils` 1.1.0 exists but is yanked, so version 1.0.0 was chosen.)

## Checksums protect you

Every download is compared with the checksum in the registry index. If they differ, the package is **never
unpacked**:

```sh
$ seto fetch
seto: error: checksum mismatch for mathx v1.0.0: the registry says 94918b3bea8536f86d8e7889ee3324204cdecb48bb7fb33278ad02497243530a but the package file has 795b6904e54f82411df4b0e27a373a55eea3f9d66dac5a9bce1dd92f7b401da5
```

The lock file stores the checksum as well, so a registry that changed a release after you locked it is
caught too.

## Running your own registry

The simplest registry is a shared directory:

```sh
$ mkdir -p /srv/registry
$ export SETO_REGISTRY=/srv/registry
$ seto publish          # in each package
```

To serve it over the network, put the same directory on a web server (the files are static) or in a git
repository. People then set `SETO_REGISTRY` (or `registry = ...` in their `config.toml`) to the URL.

## Summary

* A registry is a directory of `index/<name>` files and `packages/<name>-<vers>.tar.gz` archives, hosted
  as a directory, a git repository or a static web server.
* `seto` picks the registry from `--registry`, then `SETO_REGISTRY`, then `$SETO_HOME/config.toml`.
* `seto package` builds the archive, `seto publish` adds it (never overwriting a version), and
  `--dry-run` rehearses; git and HTTP registries are updated by hand with the steps `seto` prints.
* `seto search` lists packages, `seto install` installs a program into `$SETO_HOME/bin`, and yanking a
  release in the index hides it from new projects.
* Downloads are verified against SHA-256 checksums.
