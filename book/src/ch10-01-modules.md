# Modules

A **module** is just a `.seto` file that another file loads with `import`. Modules let you split a program
into pieces that each have a clear job, give each piece its own set of names, and reuse a piece in several
programs. This page explains the three forms of `import`, what is shared and what is private, when a
module's own code runs, how nested directories work, and where Seto looks for the files.

Modules are made of several files, so the examples on this page are shown as files followed by a shell
session, with the output of the real commands.

## Importing a module

Suppose a file `geometry.seto` sits next to your program:

```text
# geometry.seto
PI2 = 6.28318

def area(r: f64) -> f64:
    return PI * r * r

def circumference(r: f64) -> f64:
    return PI2 * r / 2.0 * _two()

def _two() -> f64:
    return 2.0

class Point:
    def __init__(self, x: i64, y: i64):
        self.x = x
        self.y = y

    def norm1(self) -> i64:
        return abs(self.x) + abs(self.y)

print("geometry loaded")

if __name__ == "__main__":
    print("run directly")
```

and a program `main.seto` in the same directory uses it:

```text
# main.seto
import geometry
from geometry import area as circle_area, Point

print(geometry.area(1.0))
print(circle_area(2.0))
p = Point(3, -4)
print(p.norm1())
q = geometry.Point(1, 1)
print(q.norm1())
print(geometry.PI2)

if __name__ == "__main__":
    print("main program")
```

```sh
$ seto main.seto
geometry loaded
3.141592653589793
12.566370614359172
7
2
6.28318
main program
```

There are three ways to bring names in:

| Form | Effect |
|---|---|
| `import geometry` | the module's names are used as `geometry.area`, `geometry.Point`, ... |
| `import geometry as g` | the same, under a shorter name: `g.area` |
| `from geometry import area, Point` | the listed names are used directly, as `area` and `Point` |
| `from geometry import area as circle_area` | one name, renamed |

Everything a module defines at its top level can be imported: functions, classes, enums, protocols and
variables. Types from a module can be used in annotations as `geometry.Point`.

`import m` is the better default for names you use rarely, because the prefix says where a function comes
from. `from m import x` is better for a few names used a lot.

## Where the file is found

`import geometry` looks for the module in this order:

1. `geometry.seto` in the directory of the file that contains the `import`;
2. `geometry/mod.seto` in the same directory;
3. if the first part of the name is a declared package (see below), the file inside that package;
4. the same two forms as 1 and 2 in each directory listed in the environment variable **`SETO_PATH`** (a
   colon-separated list, like `PATH`).

The first place that has the file wins.

If none of them exists, the error tells you where it looked:

```sh
$ cat missing.seto
import nothing_here
$ seto missing.seto
missing.seto: error: line 1: cannot find the module 'nothing_here' (looked at: ./nothing_here.seto, ./nothing_here/mod.seto)
     1 | import nothing_here
       | ^^^^^^^^^^^^^^^^^^^
```

`SETO_PATH` is a convenient place for modules you share between programs that do not belong to a package:

```sh
$ cat usepath.seto
import textutil
print(textutil.shout("hi"))
$ seto usepath.seto
usepath.seto: error: line 1: cannot find the module 'textutil' (looked at: ./textutil.seto, ./textutil/mod.seto)
     1 | import textutil
       | ^^^^^^^^^^^^^^^
$ SETO_PATH=/home/me/libs seto usepath.seto
HI!
```

## Nested directories

A dotted name names a directory path: `import shapes.square` loads `shapes/square.seto` (or
`shapes/square/mod.seto`). The module is then used with its full dotted name, or renamed:

```text
shapes/
  square.seto        def sides() -> i64: return 4
main.seto
```

```text
import shapes.square as sq
from shapes.square import sides
print(sq.sides(), sides())
```

```sh
$ seto main.seto
4 4
```

A missing piece of the path is reported in full:

```sh
$ seto missing_path.seto
missing_path.seto: error: line 1: cannot find the module 'shapes.nothing' (looked at: ./shapes/nothing.seto, ./shapes/nothing/mod.seto)
     1 | import shapes.nothing
       | ^^^^^^^^^^^^^^^^^^^^^
```

## Private names

A name that starts with an underscore belongs to its module alone. In `geometry.seto` above, `_two` is a
helper: the module's own functions can call it, but nobody else can:

```sh
$ cat private.seto
import lib
print(lib._hidden())
$ seto private.seto
private.seto: error: line 2: '_hidden' is private to the module 'lib'
     2 | print(lib._hidden())
       | ^^^^^^^^^^^^^^^^^^^^
```

`from lib import _hidden` is refused in the same way. Use the underscore for anything that is an
implementation detail, so you remain free to change it.

## What a module's code does

A module is an ordinary file, so it can contain statements as well as definitions. Seto runs a module's
top-level statements **once**, the first time it is imported, before the importing file continues. That is
how a module can set itself up. Importing the same module again, even under another name, shares the one
instance, so a module's variables are shared state:

```text
# counter.seto
count = 0

def bump() -> i64:
    global count
    count += 1
    return count

print("loading")
```

```text
import counter
import counter as again
print(counter.bump(), again.bump())
print(counter.count)
```

```sh
$ seto main.seto
loading
1 2
2
```

"loading" is printed once, even though the module was imported twice, and both names refer to the same
`count`. A module may read another module's variable (`counter.count`) but may not assign to it from
outside: write a function in the module for that.

```sh
$ seto assign.seto
assign.seto: error: line 2: cannot assign to the module attribute 'lib.x' (lib owns it)
     2 | lib.x = 5
       | ^^^^^^^^^
```

### Running as a program or as a module

The statement `if __name__ == "__main__":` runs its body only in the file you started the program with, not
when the file is imported. It is the place for a module's demonstration code or a small command-line front
end. In the example above, `geometry.seto` printed `run directly` only when it was run itself:

```sh
$ seto geometry.seto
geometry loaded
run directly
```

(`__name__` has this one use. It is not a variable you can print.)

## Mistakes the compiler catches

**A name defined twice.** A name that you import cannot also be defined in the importing file:

```sh
$ cat clash.seto
from lib import shown
def shown() -> i64:
    return 3
$ seto clash.seto
clash.seto: error: line 1: 'shown' is imported here but also defined in this file
     1 | from lib import shown
       | ^^^^^^^^^^^^^^^^^^^^^
```

**Importing the same name twice** in one file is an error too (`the name 'lib' is already imported`); use
`as` to give the second import another name.

**A name the module does not have:**

```sh
$ seto unknown.seto
unknown.seto: error: line 2: the module 'lib' has no name 'missing'
     2 | print(lib.missing())
       | ^^^^^^^^^^^^^^^^^^^^
```

**An import cycle.** If `a` imports `b` and `b` imports `a`, neither could be loaded first, so Seto
refuses and shows the cycle:

```sh
$ seto cycle.seto
./b.seto: error: line 1: import cycle: a -> b -> a
     1 | import a
       | ^^^^^^^^
```

Break a cycle by moving what both modules need into a third module that imports neither.

An error inside a module is reported with that module's file name and line, so you always see where it
really is.

## Modules across packages

A [package](ch10-03-packages.md) is a named collection of modules. Its library is imported by the package
name, and its other files by dotted names: if a package `geometry` has `src/lib.seto` and `src/shapes.seto`,
then `import geometry` loads the first and `import geometry.shapes` the second. Packages do not clash even
when they each have an internal module of the same name, because the compiler keeps the names of each
package apart.

When you build with `seto build` the package manager tells the compiler where each dependency lives. When you
call the compiler yourself, the `--package NAME=DIR` option does the same thing:

```sh
$ setoc run usepkg.seto --package greeter=/home/me/pkgs/greeter
hi ada
abab
```

where `usepkg.seto` is

```text
import greeter
import greeter.extra
print(greeter.greet("ada"))
print(greeter.extra.twice("ab"))
```

and `/home/me/pkgs/greeter/src/lib.seto` and `src/extra.seto` hold the code.

## Summary

* `import m`, `import m as a` and `from m import x as y` bring in a module's functions, classes and
  variables. A dotted name such as `shapes.square` names a path of directories.
* Modules are found next to the importing file, then in the `SETO_PATH` directories, then in declared
  packages.
* Names that start with `_` are private to their module.
* A module's top-level code runs once, in import order; `if __name__ == "__main__":` runs only in the entry file.
* Duplicate names, unknown names, missing modules and import cycles are compile errors with the file
  and line.
