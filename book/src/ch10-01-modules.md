# Modules

As a program grows, a qualified name such as `helpers.double` makes it easier to see where to
look next. Keep the two sample files side by side while trying the first import, so you can
see which file defines the function and which one calls it.

## Split a program into two files

Put a reusable function in `helpers.seto` and keep the program entry point in `main.seto`.

```text
# helpers.seto
def double(value: i64) -> i64:
    return value * 2
```

```text
# main.seto
import helpers
print(helpers.double(21))
```

Run `seto main.seto` from the directory containing both files. The program prints `42`.
The qualified name tells the reader which module provides the function.

## Import a package library

Inside a package, import the package name to use its `src/lib.seto`. A library package named
`geometry` can also expose `src/shapes.seto` as `geometry.shapes`. See
[Creating Packages](ch10-03-packages.md) for the directory layout.
