# Modules

A program can be split over several files with `import`. `utils.seto` is found next to
the file that imports it, then in the directories listed in the `SETO_PATH` environment variable.

```text
main.seto
geometry.seto
```

```text
# geometry.seto
counter = 0                      # a variable of this module
_secret = 42                     # a leading underscore makes a name private

class Point:
    def __init__(self, x: i64, y: i64):
        self.x = x
        self.y = y

def bump() -> i64:
    global counter
    counter += 1
    return counter

if __name__ == "__main__":       # runs only when this file is the program
    print("geometry run directly")

# main.seto
import geometry
import geometry as g
from geometry import Point, bump as tick

p = Point(3, 4)                  # imported name
q = geometry.Point(1, 2)         # qualified through the module
print(tick() + g.bump())         # 3
print(geometry.counter)          # 2
```

- `import m`, `import m as a`, `from m import x, y as z` (there is no `from m import *`).
- A module is loaded once; its top-level code runs once, before the importer's own, in import order.
- Each module has its own variables: `counter` in `main.seto` is not `geometry.counter`.
- Names starting with `_` are private; importing or using one from outside is a compile error.
- Import cycles and name clashes are compile errors, and errors name the file they are in.
- Types work qualified: `x: geometry.Point`, `case geometry.Shape.Circle(r):`. For a generic class use
  `from m import Box` (`Box[i64](5)`), not `m.Box[i64](5)`.
- Dotted paths name nested files: `import shapes.circle` reads `shapes/circle.seto` (or `shapes/circle/mod.seto`),
  and its names are used as `shapes.circle.area(2)`; `import shapes.circle as c` shortens it.
- Packages: `setoc prog.seto --package geo=path/to/geo` makes `import geo` read `path/to/geo/src/lib.seto`
  and `import geo.shapes` read `path/to/geo/src/shapes.seto`. Two files with the same module name in
  different packages never clash. The `seto` package manager passes these flags for you.
- `assert(cond)` and `assert_eq(a, b)` are built in; a failure stops the program with the values.

```text
geo/
  src/lib.seto         import geo
  src/shapes.seto      import geo.shapes
  src/util/mod.seto    import geo.util
```

