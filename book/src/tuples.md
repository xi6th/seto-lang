# Tuples and Unpacking

A tuple groups a fixed number of values of different types. Like every heap value it has one owner:
building one moves its parts in, and unpacking a returned tuple moves them out. Functions return
several values by returning a tuple. Indexes must be constants, so the type of `t[0]` is known.

```seto
def min_max(xs: ref[list[i64]]) -> tuple[i64, i64]:
    lo = xs[0]
    hi = xs[0]
    for x in xs:
        if x < lo:
            lo = x
        if x > hi:
            hi = x
    return lo, hi

lo, hi = min_max([4, 9, 2, 7])
print(lo)
print(hi)

a, b = 1, 2
a, b = b, a                       # swap
print(a)

point = (3, "three", 3.5)
print(point[1])
print(point)

pairs: list[tuple[i64, str]] = [(1, "a"), (2, "b")]
for n, name in pairs:             # the strings are borrowed from the list
    print(name + str(n))
```

An rvalue is consumed when unpacked (its heap parts move into the new names); unpacking a variable
copies plain values and clones heap parts, so the variable stays whole. Use `move(t)` to consume it.
