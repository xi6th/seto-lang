# Math and Numbers

Choose the type based on what the number represents. A count of records is exact. A distance
computed from two measurements may require rounding. That choice helps you understand both the
function arguments and the result.

## Work with floating-point math

Functions such as `sqrt`, `sin`, `cos`, `log` and `hypot` work with floating-point values.
Use an explicit conversion when a value comes from an integer calculation.

```seto
width = 3
height = 4
print(hypot(f64(width), f64(height)))
```

The result is five. The conversion makes the boundary between integer and floating-point
arithmetic visible.

## Keep integer operations exact

Use a helper such as `gcd` when the problem is about divisibility. Compare floating-point
results with an appropriate tolerance when rounding matters. See
[Floating-Point Numbers and Booleans](ch02-03-floats-and-booleans.md).
