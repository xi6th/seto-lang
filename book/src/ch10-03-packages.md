# Creating Packages

Start with the entry point your caller needs. Someone running the package needs a program;
someone importing it needs a library. If you provide both, the program can handle arguments
while the library holds the reusable work.

## Choose a program or library

```sh
seto new greeter
cd greeter
seto run
```

A program package starts at `src/main.seto`. If your goal is reusable code, use
`seto new greeter --lib` in a directory where that package name is available. A library
package starts at `src/lib.seto` and can be imported by its package name.

`seto init` adds package files to an existing directory. Each package has a `seto.toml`
manifest with its name and version. Build output goes under `target/`.

## Keep the public entry point small

Put reusable functions in the library and call them from the program. Both entry points can
live in one package, and your tests can import the same library as its users.
