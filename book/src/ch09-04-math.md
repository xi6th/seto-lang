# Math and Numbers

This page covers the numeric functions that are built in: the floating-point math library, `abs`, `min`,
`max`, `gcd` and `**`, the rules of integer division and overflow, reading numbers from text with
`parse_int` and `parse_float`, and printing numbers with `str` and f-string format specs. The number types
themselves are introduced in [Integer Types](ch02-02-integers.md) and
[Floating-Point Numbers and Booleans](ch02-03-floats-and-booleans.md).

Nothing on this page needs an `import`. The names are always available.

## Constants

`PI` and `E` are `f64` constants. A variable of your own with the same name takes precedence:

```seto
print(PI)
print(E)
print(2.0 * PI * 3.0)
```

Output:

```text
3.141592653589793
2.718281828459045
18.84955592153876
```

## Floating-point functions

Each of these takes an `f64` (or two) and returns an `f64`. Passing an integer is a compile error, because
Seto never converts numbers implicitly: write `sqrt(f64(n))`.

| Function | Result |
|---|---|
| `sqrt(x)` | the square root; `NaN` for a negative `x` |
| `floor(x)`, `ceil(x)` | the nearest whole number below or above (still an `f64`) |
| `round(x)` | the nearest whole number, halves away from zero |
| `trunc(x)` | the whole-number part, rounding toward zero |
| `sin(x)`, `cos(x)`, `tan(x)` | trigonometry, with `x` in radians |
| `asin(x)`, `acos(x)`, `atan(x)` | the inverse functions, in radians |
| `atan2(y, x)` | the angle of the point `(x, y)`, in radians |
| `exp(x)` | *e* raised to `x` |
| `log(x)`, `log2(x)`, `log10(x)` | natural, base-2 and base-10 logarithms |
| `pow(x, y)` | `x` raised to `y` (the same as `x ** y` for floats) |
| `hypot(x, y)` | `sqrt(x*x + y*y)` without intermediate overflow |

```seto
print(sqrt(2.0), sqrt(16.0))
print(floor(2.7), ceil(2.1), trunc(-2.7))
print(floor(-2.5), ceil(-2.5))
print(round(2.5), round(3.5), round(-2.5), round(0.4))
print(sin(0.0), cos(0.0), cos(PI))
print(atan(1.0), atan2(1.0, 1.0))
print(exp(1.0), log(E), log10(1000.0), log2(8.0))
print(pow(2.0, 10.0), 2.0 ** 0.5)
print(hypot(3.0, 4.0))
```

Output:

```text
1.4142135623730951 4.0
2.0 3.0 -2.0
-3.0 -2.0
3.0 4.0 -3.0 0.0
0.0 1.0 -1.0
0.7853981633974483 0.7853981633974483
2.718281828459045 1.0 3.0 3.0
1024.0 1.4142135623730951
5.0
```

The functions follow the usual rules for the edge cases, and the results are the correctly rounded value
whenever one exists:

```seto
print(sqrt(-1.0))
print(log(0.0))
print(log(-1.0))
print(exp(710.0), exp(-1000.0))
print(1.0 / 0.0, -1.0 / 0.0, 0.0 / 0.0)
```

Output:

```text
NaN
-inf
NaN
inf 0.0
inf -inf NaN
```

`NaN` ("not a number") is the result of an undefined operation, and `inf` is infinity. A `NaN` is never
equal to anything, not even itself, so test for it with `x != x`:

```seto
x = sqrt(-1.0)
print(x == x)
print(x != x)
```

Output:

```text
false
true
```

### Rounding to a number of decimals

`round` rounds to a whole number. To round to two decimal places, scale, round and scale back; to *print*
two decimals, use a format spec (see below):

```seto
price = 2.5678
print(round(price * 100.0) / 100.0)
print(f"{price:.2f}")
```

Output:

```text
2.57
2.57
```

### Converting between floats and integers

`f64(n)` converts an integer to a float. Going back, `i64(x)` (or `i32(x)`, `u8(x)`, ...) truncates toward
zero and **saturates**: a float too large for the type gives the largest value, a float too small the
smallest, and `NaN` gives 0:

```seto
print(f64(7) / 2.0)
print(i64(3.99), i64(-3.99))
print(i32(1e20), i32(-1e20))
print(i64(0.0 / 0.0))
print(i64(floor(2.7)))
```

Output:

```text
3.5
3 -3
2147483647 -2147483648
0
2
```

## `abs`, `min` and `max`

`abs(x)` works on integers and floats. The absolute value of the smallest integer of a type does not fit,
so that case stops the program (or wraps, in a `--release` build). `min(a, b)` and `max(a, b)` take two
numbers of the same type; with a single list argument they find the smallest or largest item (see
[List Methods](ch09-02-lists.md)):

```seto
print(abs(-3), abs(-2.5), abs(0))
print(max(2, 7), min(2, 7))
print(max(2.5, 1.0), min(-1, -2))
print(max([4, 2, 9]), min([4, 2, 9]))
```

Output:

```text
3 2.5 0
7 2
2.5 -2
9 2
```

```text
print(max(1, 2.0))
```

The compiler stops with:

```text
main.seto: error: line 1: conflicting types for T: i64 and f64
     1 | print(max(1, 2.0))
       | ^^^^^^^^^^^^^^^^^^
```

## `gcd`

`gcd(a, b)` is the greatest common divisor of two `i64` values. The signs are ignored and `gcd(0, 0)` is 0.

```seto
print(gcd(12, 18), gcd(-12, 18), gcd(7, 13), gcd(0, 5), gcd(0, 0))
```

Output:

```text
6 6 1 5 0
```

## Integer arithmetic

The integer operators are `+ - * // % **` and the bitwise `& | ^ ~ << >>`. A few rules matter:

* `/` is for floats only. For integers, `//` is division and `%` the remainder. Both **truncate toward zero**,
  so `-7 // 2` is -3 and `-7 % 3` is -1, and the identity `a == (a // b) * b + a % b` always holds.
* Dividing by zero, or taking a remainder by zero, stops the program.
* `x ** n` raises an integer to a non-negative integer power; a negative exponent stops the program.
* `%` also works on floats, with the sign of the left operand. `//` does not work on floats.

```seto
print(7 // 2, -7 // 2, 7 // -2)
print(7 % 3, -7 % 3, 7 % -3)
print(7.0 % 3.0, -7.5 % 2.0)
print(2 ** 10, 3 ** 0, 2 ** 3 ** 2)
print(5 & 3, 5 | 3, 5 ^ 3, ~5)
print(1 << 4, 256 >> 2, -8 >> 1)
```

Output:

```text
3 -3 -3
1 -1 1
1.0 -1.5
1024 1 512
1 7 6 -6
16 64 -4
```

```text
print(7 / 2)
```

The compiler stops with:

```text
main.seto: error: line 1: '/' is for floats; use // for integer division
     1 | print(7 / 2)
       | ^^^^^^^^^^^^
```

### Overflow

An integer operation whose result does not fit its type is an error: the program stops with
`integer overflow`. This applies to `+ - *` and to `**`. Casts between
integer types (as opposed to arithmetic) wrap instead, keeping the low bits. Building with `--release`
makes arithmetic wrap too ([Build Options](ch10-07-build-options.md)).

```seto
print(u8(300), i8(200), u32(-1))
print(2 ** 62)
```

Output:

```text
44 -56 4294967295
4611686018427387904
```

```text
print(2 ** 63)
```

The program stops with exit status 1 and:

```text
seto: integer overflow
```

```text
big = 9223372036854775807
print(big + 1)
```

The program stops with exit status 1 and:

```text
seto: integer overflow
```

## Reading numbers from text

`parse_int(s)` and `parse_float(s)` convert text to numbers. They return a `Result`, so a bad input is a
value you handle, not a crash: `Ok(number)` on success and `Err(message)` on failure, where the message is
`invalid integer: <text>` or `invalid number: <text>`.

`parse_int` accepts an optional `+` or `-` followed by decimal digits, with white space allowed on both
sides. It rejects an empty string, anything else in the text (including `0x10` and `1_000`), and a number
that does not fit in an `i64`:

```seto
print(parse_int("42"))
print(parse_int("  -7 "))
print(parse_int("+7"))
print(parse_int("4 2"))
print(parse_int(""))
print(parse_int("0x10"))
print(parse_int("12abc"))
print(parse_int("9223372036854775807"))
print(parse_int("9223372036854775808"))
```

Output:

```text
Result[i64, str].Ok(42)
Result[i64, str].Ok(-7)
Result[i64, str].Ok(7)
Result[i64, str].Err('invalid integer: 4 2')
Result[i64, str].Err('invalid integer: ')
Result[i64, str].Err('invalid integer: 0x10')
Result[i64, str].Err('invalid integer: 12abc')
Result[i64, str].Ok(9223372036854775807)
Result[i64, str].Err('invalid integer: 9223372036854775808')
```

`parse_float` accepts decimal numbers with an optional sign, a fraction, and an exponent (`3.14`, `.5`,
`5.`, `1e3`), plus `inf`, `nan` and hexadecimal floats such as `0x1p3`. The conversion is correctly
rounded, and a value too large for a float becomes infinity:

```seto
print(parse_float("3.14"))
print(parse_float("-0.5"))
print(parse_float("1e3"))
print(parse_float(".5"), parse_float("5."))
print(parse_float("inf"), parse_float("nan"))
print(parse_float("1e400"))
print(parse_float("1.5x"))
print(parse_float(""))
```

Output:

```text
Result[f64, str].Ok(3.14)
Result[f64, str].Ok(-0.5)
Result[f64, str].Ok(1000.0)
Result[f64, str].Ok(0.5) Result[f64, str].Ok(5.0)
Result[f64, str].Ok(inf) Result[f64, str].Ok(NaN)
Result[f64, str].Ok(inf)
Result[f64, str].Err('invalid number: 1.5x')
Result[f64, str].Err('invalid number: ')
```

The usual way to use a `Result` is `match`, or one of its helper methods:

```seto
def read_age(text: ref[str]) -> i64:
    match parse_int(text):
        case Ok(n):
            return n
        case Err(message):
            print("warning: " + message)
            return -1

print(read_age("31"))
print(read_age("thirty"))
print(parse_int("12").unwrap() + 1)
print(parse_int("zz").unwrap_or(0))
```

Output:

```text
31
warning: invalid integer: thirty
-1
13
0
```

[Result and the try_ Method](ch06-03-result-and-try.md) shows how to pass the error up to the caller
instead of handling it on the spot.

## Printing numbers

### `str` and `print`

`str(x)` and `print` write an integer in decimal. A float is written with the **shortest** digits that read
back as the same number, always with a `.0` or an exponent so it is recognisably a float. Very large and very
small numbers switch to exponent form:

```seto
print(3.0, 0.1 + 0.2, 100.0)
print(1.0 / 3.0)
print(123456789.123456789)
print(1e15, 1e16, 1e21)
print(1e-5, 1.5e-7, 2.5e-5)
print(-0.0)
```

Output:

```text
3.0 0.30000000000000004 100.0
0.3333333333333333
123456789.12345679
1000000000000000.0 1e16 1e21
1e-5 1.5e-7 2.5e-5
-0.0
```

### Format specs in f-strings

Inside an f-string, `{value:spec}` formats the value. The general shape is

```text
[[fill]align][+][0][width][,][.precision][type]
```

* `align` is `<` (left), `>` (right) or `^` (centre); `fill` is the character used for padding (default a space).
  Numbers align right by default, strings left.
* `+` always shows the sign. `0` pads with zeros after the sign.
* `width` is the minimum width. `,` inserts thousands separators.
* `.precision` is the number of digits after the point for floats, or the maximum length for strings.
* `type` is `d` (decimal integer), `x` / `X` (hexadecimal), `o` (octal), `b` (binary), `f` (fixed-point)
  or `e` (exponent).

```seto
pi = 3.14159265
print(f"{pi:.2f}|{pi:8.3f}|{pi:<10.1f}|")
print(f"{42:5d}|{42:<5d}|{42:^5d}|{42:05d}|{-42:05d}|{42:+d}|")
print(f"{255:x} {255:X} {255:o} {255:b} {255:08b}")
print(f"{1234567:,} {1234567.891:,.2f}")
print(f"{0.5:e} {123456.0:.2e}")
print(f"{'ab':>5}|{'ab':*^7}|{'ab':-<6}|{'abcdef':.3}")
```

Output:

```text
3.14|   3.142|3.1       |
   42|42   | 42  |00042|-0042|+42|
ff FF 377 11111111 11111111
1,234,567 1,234,567.89
5.000000e-01 1.23e+05
   ab|**ab***|ab----|abc
```

Fixed-point output rounds to the nearest even digit when the value is exactly halfway: `{2.5:.0f}` is `2`
and `{3.5:.0f}` is `4`. A spec outside this grammar (for example `{x:g}`, `{x:#x}` or `{x:%}`) is a compile
error that shows the grammar.

## Summary

* `PI`, `E`, `sqrt`, `floor`, `ceil`, `round`, `trunc`, the trigonometric, exponential and logarithmic
  functions, `pow`, `atan2` and `hypot` take and return `f64`.
* `abs`, `min`, `max` and `gcd` work on numbers; `//` and `%` truncate toward zero; `/` is for floats.
* Integer overflow and division by zero stop the program; casts between integer types wrap, and casts
  from float to integer saturate.
* `parse_int` and `parse_float` return a `Result`, so bad input is an ordinary value.
* Floats print with the shortest round-trip digits; f-string format specs control width, precision,
  alignment and base.
