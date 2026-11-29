# Floating-Point Numbers and Booleans

A comparison can make a tiny rounding difference visible. If two calculations give answers
that look the same when printed, inspect how each result was produced before depending on
`==`. The examples below show both the rounding and the boolean value it leads to.

This page covers two more basic types. The first, `f64`, holds numbers with a fractional part: prices,
measurements, averages. The second, `bool`, holds the two truth values, and it is what every decision in a
program is based on.

## Floating-point numbers

Seto's decimal type is **`f64`**, a 64-bit *floating-point* number (it is also available as `float`). The
name describes how it works: the decimal point "floats" so that the same 64 bits can hold both very large
and very small numbers. An `f64` keeps about 15 to 17 significant digits and can reach roughly
`1.8 x 10^308` at the top and `5 x 10^-324` at the bottom.

You write a decimal literal with a decimal point or an exponent. Underscores may be used for readability,
and `e` introduces a power of ten:

```seto
pi_ish = 3.14159
price = 19.99
avalanche = 1.5e9          # 1.5 x 10^9
tiny = 2.5e-3              # 0.0025
big = 1_000.5
print(pi_ish, price, avalanche, tiny, big)
```

```text
3.14159 19.99 1500000000.0 0.0025 1000.5
```

The literal needs digits on both sides of the point: `.5` and `5.` are errors; write `0.5` and `5.0`. A
literal with a point is always an `f64`, and `2.0` and `2` are *different types* (a decimal number and a
whole number), a distinction that matters in the next section.

### Arithmetic

The operators are `+`, `-`, `*`, `/`, `**` and `%`:

```seto
x = 7.5
y = 2.0
print(x + y)
print(x - y)
print(x * y)
print(x / y)          # / is the division operator for decimals
print(x ** y)         # power
print(x % y)          # remainder, with the sign of the left side
print(-7.5 % 2.0)
```

```text
9.5
5.5
15.0
3.75
56.25
1.5
-1.5
```

Floats follow the usual precedence rules, just as integers do. Two operators from the integer page are
absent: `//` is not defined for decimal numbers (use `floor(x / y)` if you want a rounded-down quotient),
and the exponent of `**` must itself be an `f64`.

```text
print(7.5 // 2.0)
```

The compiler says:

```text
main.seto: error: line 1: '//' does not work on f64 values
     1 | print(7.5 // 2.0)
       | ^^^^^^^^^^^^^^^^^
```

### Integers and floats never mix implicitly

Adding `1` to `2.5` looks harmless, but Seto refuses: one side is a whole number, the other a decimal
number, and the compiler will not decide for you which one the answer should be.

```text
count = 3
price = 2.5
print(count * price)
```

The compiler says:

```text
main.seto: error: line 3: '*' needs both sides to have the same type, found i64 and f64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     3 | print(count * price)
       | ^^^^^^^^^^^^^^^^^^^^
```

Convert one side explicitly with `f64(...)` (or `float(...)`), and say which one:

```seto
count = 3
price = 2.5
print(f64(count) * price)

whole = 17
print(f64(whole) / 2.0)
```

```text
7.5
8.5
```

The same strictness applies to annotations and assignments: a variable declared `f64` cannot be given the
literal `1`, only `1.0`:

```text
price: f64 = 1
```

The compiler says:

```text
main.seto: error: line 1: 'price' is declared f64, cannot assign i64
     1 | price: f64 = 1
       | ^^^^^^^^^^^^^^
```

This rule removes a famous category of bug where an integer division silently throws away a fraction.
Here, `17 / 2` is rejected outright, and you must write either `17 // 2` (the whole-number answer, `8`) or
`f64(17) / 2.0` (the exact answer, `8.5`), and so you have said what you meant.

### Converting a float to an integer

Going from `f64` to an integer type truncates toward zero. It *saturates* instead of failing: a value too
large for the target type becomes the largest value of that type, and `NaN` (see below) becomes `0`:

```seto
print(i64(7.9), i64(-7.9))
print(i64(floor(7.9)), i64(round(7.5)))
print(u8(300.0), u8(-5.0), i32(1e20))
```

```text
7 -7
7 8
255 0 2147483647
```

If you want rounding instead of truncation, round first (below).

### Printing floats

Seto prints the *shortest* text that reads back as exactly the same number. Whole-valued floats keep a
`.0` so that you can tell them from integers:

```seto
print(1.0, 2.5, 100.0, 0.1)
print(1.0 / 3.0)
print(1e15, 1e16)
print(0.0001, 0.00001)
print(-0.0)
```

```text
1.0 2.5 100.0 0.1
0.3333333333333333
1000000000000000.0 1e16
0.0001 1e-5
-0.0
```

For very large or very small magnitudes it switches to exponent form: `1e16` and above, and `1e-5` and
below. When you need control over how a number is shown (two decimals for money, a fixed width in a
table), use a format specification in an f-string:

```seto
price = 19.5
print(f"{price}")
print(f"{price:.2f}")
print(f"{price:8.3f}|")
print(f"{price:<8.1f}|")
print(f"{1234567.891:,.2f}")
```

```text
19.5
19.50
  19.500|
19.5    |
1,234,567.89
```

(`.2f` means "two digits after the point, fixed notation"; the number before the dot is a minimum width;
the full specification is in [Printing and Input](ch02-05-printing-and-input.md).)

## The catch with floating point

Computers store decimals in binary, and most decimal fractions, including `0.1`, have no exact binary
form. A float is the nearest representable number, and tiny errors appear in arithmetic:

```seto
print(0.1 + 0.2)
print(0.1 + 0.2 == 0.3)

total = 0.0
for step in range(10):
    total += 0.1
print(total)
print(total == 1.0)
```

```text
0.30000000000000004
false
0.9999999999999999
false
```

This is not a Seto quirk; it is how every computer represents decimals, and it follows from a fixed
format, so the same results appear everywhere. Two practical rules follow:

**Rule 1: never compare floats for exact equality** when they come from arithmetic. Compare their
difference to a small tolerance:

```seto
a = 0.1 + 0.2
b = 0.3
tolerance = 1e-9
print(abs(a - b) < tolerance)
```

```text
true
```

**Rule 2: do not use floats for money** that must add up to the cent. Count cents as integers (`1999` for
$19.99) and format only when printing.

### Special values: infinity and NaN

Dividing a float by zero does *not* stop the program (unlike integers). The result is a special value:

| Expression | Result | Printed as |
|---|---|---|
| `1.0 / 0.0` | positive infinity | `inf` |
| `-1.0 / 0.0` | negative infinity | `-inf` |
| `0.0 / 0.0` | *not a number* | `NaN` |
| `1e308 * 10.0` | overflows to infinity | `inf` |
| `sqrt(-1.0)` | *not a number* | `NaN` |

```seto
zero = 0.0
positive = 1.0 / zero
negative = -1.0 / zero
undefined = zero / zero
print(positive, negative, undefined)
print(positive > 1e308, negative < -1e308)
```

```text
inf -inf NaN
true true
```

`NaN` is never equal to anything, including itself, and every ordering comparison with it is false. That
makes it detectable:

```seto
zero = 0.0
nan = zero / zero
print(nan == nan, nan != nan)
print(nan < 1.0, nan > 1.0)
```

```text
false true
false false
```

So `x != x` is `True` exactly when `x` is `NaN`.

## Math functions

The usual functions are built in (no import needed). They take and return `f64`:

```seto
print(sqrt(2.0))
print(floor(2.7), ceil(2.1), trunc(-2.7))
print(round(2.4), round(2.5), round(-2.5))
print(abs(-3.5), min(1.5, 2.5), max(1.5, 2.5))
print(pow(2.0, 10.0), hypot(3.0, 4.0))
print(exp(1.0), log(2.718281828459045), log10(1000.0), log2(8.0))
print(sin(0.0), cos(0.0), atan2(1.0, 1.0))
```

```text
1.4142135623730951
2.0 3.0 -2.0
2.0 3.0 -3.0
3.5 1.5 2.5
1024.0 5.0
2.718281828459045 1.0 3.0 3.0
0.0 1.0 0.7853981633974483
```

- `floor` rounds down, `ceil` up, `trunc` toward zero, and `round` to the nearest, with halves rounded
  *away* from zero (`2.5` becomes `3.0`, `-2.5` becomes `-3.0`).
- They return `f64`, so convert with `i64(...)` when you need a whole number: `i64(round(x))`.
- `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log` (natural), `log10`, `log2`, `pow`,
  `hypot` are all there. Angles are in radians.

There is no built-in `pi`. Define your own constant:

```seto
PI = 3.141592653589793

def circle_area(radius: f64) -> f64:
    return PI * radius ** 2.0

print(circle_area(2.0))
print(f"{circle_area(10.0):.3f}")
```

```text
12.566370614359172
314.159
```

The [Math and Numbers](ch09-04-math.md) page lists everything in detail.

### Reading a float from text

`float("2.5")` converts text to a decimal number and stops the program if the text is not one;
`parse_float("2.5")` returns a `Result` you can check instead:

```seto
print(float("2.5") * 2.0)
print(float(" 1e3 "))

match parse_float("2.5x"):
    case Ok(value):
        print("number:", value)
    case Err(message):
        print("problem:", message)
```

```text
5.0
1000.0
problem: invalid number: 2.5x
```

## Booleans

A **`bool`** is either `True` or `False`, written with a capital letter. Booleans are what the comparison
operators produce, and what `if` and `while` consume.

```seto
x = 5
print(x > 3)
print(x == 5)
print(x != 5)

is_adult = x >= 18
print(is_adult)
```

```text
true
true
false
false
```

Notice that Seto prints booleans in lower case, `true` and `false`, while the source code spells them
`True` and `False`. `str(True)` is `"true"` as well.

### Comparison operators

| Operator | Meaning |
|---|---|
| `==` | equal |
| `!=` | not equal |
| `<` | less than |
| `<=` | less than or equal |
| `>` | greater than |
| `>=` | greater than or equal |

They work on numbers (both sides the same type) and on booleans and strings for `==` and `!=`. Ordering
comparisons (`<`, `>`) are for numbers. A common mistake is writing `=` where `==` is meant; the compiler
catches it in an `if`:

```text
x = 5
if x = 5:
    print("five")
```

The compiler says:

```text
main.seto: error: line 2: expected ':', found Assign
     2 | if x = 5:
       | ^^^^^^^^^
```

Comparisons cannot be chained the way they are written in mathematics: `1 < x < 10` is not allowed.
Say it with `and`:

```seto
x = 5
print(1 < x and x < 10)
```

```text
true
```

```text
x = 5
print(1 < x < 10)
```

The compiler says:

```text
main.seto: error: line 2: expected ')', found Lt
     2 | print(1 < x < 10)
       | ^^^^^^^^^^^^^^^^^
```

### Logical operators

Three words combine booleans:

| Operator | Meaning | Example |
|---|---|---|
| `and` | true only if both sides are true | `True and False` is `False` |
| `or` | true if at least one side is true | `True or False` is `True` |
| `not` | flips the value | `not True` is `False` |

```seto
a = True
b = False
print(a and b, a or b, not a, not b)

age = 30
has_ticket = True
print(age >= 18 and has_ticket)
print(age < 12 or age > 65)
```

```text
false true false true
true
false
```

When several operators appear together, `not` binds tightest, then `and`, then `or`. Parentheses make the
intent plain and are encouraged:

```seto
print(not False and False)         # (not False) and False
print(True or False and False)     # True or (False and False)
print((True or False) and False)
```

```text
false
true
false
```

### Short-circuit evaluation

`and` and `or` stop as soon as the answer is known: in `a and b`, if `a` is `False` then `b` is never
evaluated; in `a or b`, if `a` is `True` the same holds. This matters when the second operand has an effect
or could fail:

```seto
def check(label: str, value: bool) -> bool:
    print("checking", label)
    return value

result = check("first", False) and check("second", True)
print(result)

result = check("third", True) or check("fourth", True)
print(result)
```

```text
checking first
false
checking third
true
```

Only `first` and `third` were checked. The guard idiom relies on this: `n != 0 and 100 // n > 5` never
divides by zero, because the division is not evaluated when `n` is zero.

```seto
n = 0
print(n != 0 and 100 // n > 5)
n = 10
print(n != 0 and 100 // n > 5)
```

```text
false
true
```

### Booleans are not numbers

A number or a piece of text is never treated as true or false. A condition must be a real `bool`, and the
compiler enforces it:

```text
count = 5
if count:
    print("some")
```

The compiler says:

```text
main.seto: error: line 2: 'if' condition must be bool, found i64
     2 | if count:
       | ^^^^^^^^^
```

```text
print(not 5)
```

The compiler says:

```text
main.seto: error: line 1: 'not' needs a bool
     1 | print(not 5)
       | ^^^^^^^^^^^^
```

Write the comparison you mean: `if count != 0:`. Booleans do not take part in arithmetic either, and they
are not equal to numbers:

```text
print(True + 1)
```

The compiler says:

```text
main.seto: error: line 1: '+' needs both sides to have the same type, found bool and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     1 | print(True + 1)
       | ^^^^^^^^^^^^^^^
```

When you really need a number, convert explicitly. `int(True)` is `1` and `int(False)` is `0`, and
`f64(True)` is `1.0`:

```seto
flags = [True, False, True, True]
count = 0
for flag in flags:
    count += int(flag)
print(count)
```

```text
3
```

### Functions that return a boolean

A function whose name answers a yes/no question and returns a `bool` makes conditions read like prose:

```seto
def is_even(n: i64) -> bool:
    return n % 2 == 0

def in_range(x: i64, low: i64, high: i64) -> bool:
    return low <= x and x <= high

print(is_even(4), is_even(7))
print(in_range(5, 1, 10), in_range(50, 1, 10))
print(is_even(10) and in_range(10, 1, 20))
```

```text
true false
true false
true
```

You have now seen how a program asks a question. How it *acts* on the answer, with `if`, `while` and `for`,
is the subject of [Control Flow](ch02-07-control-flow.md).

## Check your understanding

Compare two decimal calculations that should agree in exact arithmetic. Print the intermediate
values and explain why a tolerance is more appropriate than exact equality for this
comparison.

## Summary

- `f64` (alias `float`) is the decimal type. Literals need digits on both sides of the point and may use
  `e` for exponents and `_` for readability.
- Arithmetic is `+ - * / ** %`; there is no `//` on floats, and integers and floats never mix
  implicitly: use `f64(x)`.
- Float-to-integer conversion truncates and saturates; `round`, `floor`, `ceil`, `trunc` round on purpose.
- Floats are approximate: do not test arithmetic results with `==`, and compare against a tolerance.
- Float division by zero gives `inf`, `-inf` or `NaN` instead of stopping; `NaN` is unequal to itself.
- `bool` values are `True` and `False` (printed `true` and `false`). Comparisons and `and`, `or`, `not`
  produce them; `and` and `or` short-circuit.
- Conditions must be real booleans; there is no truthiness and no chained comparison.

Next: text. [Strings](ch02-04-strings.md).
