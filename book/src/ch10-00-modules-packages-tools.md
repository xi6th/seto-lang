# Modules, Packages and Tools

A program that fits in one file is easy to run, but few programs stay that small. This chapter is about the
three levels at which Seto lets you organise code, and about the `seto` command that works at every level.

| Level | What it is | Page |
|---|---|---|
| **File** | a single `.seto` file that you run with `seto file.seto` | [Hello, World!](ch01-02-hello-world.md) |
| **Module** | a `.seto` file that another file loads with `import` | [Modules](ch10-01-modules.md) |
| **Package** | a directory with a `seto.toml`, a library and/or a program, tests, and dependencies on other packages | [Creating Packages](ch10-03-packages.md) |

Each level adds something. A **module** gives you a namespace: the names in `geometry.seto` do not clash
with the names in your program, and names starting with an underscore stay private. A **package** gives
you a name and a version, a conventional layout, a place for tests, and the ability to depend on other
people's packages and publish your own.

## One command for everything

The same executable, `seto`, runs a single file, builds a package, runs its tests, manages its
dependencies and publishes it. Underneath it calls the compiler, `setoc`, which you can also run directly.

| You want to... | You type |
|---|---|
| run one file | `seto hello.seto` |
| build one file into a program | `seto build hello.seto -o hello` |
| check one file for errors | `seto check hello.seto` |
| start a project | `seto new myapp` |
| build and run a project | `seto run` |
| test a project | `seto test` |
| use someone else's package | `seto add name` |
| share your package | `seto publish` |

`seto` decides which mode you mean from the arguments: a name ending in `.seto` is a single file, and
anything else is a package command that works on the package in the current directory (or the nearest
parent directory that has a `seto.toml`).

## The pages in this chapter

* [Modules](ch10-01-modules.md) explains `import`, `from ... import`, private names, import order, and
  where Seto looks for files.
* [The Command Line](ch10-02-command-line.md) is the reference for `seto` and `setoc`: every command and
  option, how errors are reported, and the environment variables that matter.
* [Creating Packages](ch10-03-packages.md) shows how a package is laid out, what goes into `seto.toml`,
  and how a package's library, program and tests fit together.
* [Dependencies and the Lock File](ch10-04-dependencies.md) covers `seto add`, version requirements,
  `seto.lock`, and dependencies from registries, directories and git.
* [Registries and Publishing](ch10-05-registries-and-publishing.md) explains what a registry is and how
  to publish, search and install.
* [Testing](ch10-06-testing.md) covers `seto test`, the `tests/` directory, and `assert` and `assert_eq`.
* [Build Options](ch10-07-build-options.md) covers release builds and what they change, looking at the
  generated assembly, the leak checker, and the environment variables of the compiler.

## A first look

Here is the whole life of a small project, from creation to a published dependency. Every command is
explained in the pages above.

```sh
$ seto new geometry
     Created binary package `geometry`
$ cd geometry
$ seto run
   Compiling geometry v0.1.0 (/home/me/geometry)
    Finished debug
     Running /home/me/geometry/target/debug/geometry
Hello, world!
$ seto add mathx            # a package from the registry
$ seto test                 # run tests/*.seto
$ seto publish              # share the package
```

## Summary

* Code is organised in files, modules (files that are imported) and packages (directories with a manifest).
* `seto` is the single command for running files, building and testing packages, managing dependencies and
  publishing; `setoc` is the compiler it calls.
* A name ending in `.seto` means "one file"; any other word is a package command.
