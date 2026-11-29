# Integer Types

The width of an integer determines how much it can hold. A byte-sized unsigned count has room
for 0 through 255, so adding one to 255 forces the program to do something specific. That
boundary is a good input to keep around when you test a numeric choice.

An **integer** is a whole number: no fractional part, positive, negative or zero. Seto has eight integer
types. They all work the same way; they differ only in how many bits they use, and therefore in the range
of numbers they can hold, and in whether they can be negative.

| Type | Size | Signed? | Smallest value | Largest value |
|---|---|---|---|---|
| `i8` | 8 bits | yes | -128 | 127 |
| `i16` | 16 bits | yes | -32,768 | 32,767 |
| `i32` | 32 bits | yes | -2,147,483,648 | 2,147,483,647 |
| `i64` | 64 bits | yes | -9,223,372,036,854,775,808 | 9,223,372,036,854,775,807 |
| `u8` | 8 bits | no | 0 | 255 |
| `u16` | 16 bits | no | 0 | 65,535 |
| `u32` | 32 bits | no | 0 | 4,294,967,295 |
| `u64` | 64 bits | no | 0 | 18,446,744,073,709,551,615 |

The `i` stands for *integer* (signed: it has a sign and can be negative) and `u` for *unsigned* (only zero
and up). The number is the count of bits. With `n` bits a type has `2^n` possible values, so a signed type
covers `-2^(n-1)` to `2^(n-1) - 1` and an unsigned one covers `0` to `2^n - 1`.

If you write a whole number and say nothing else, it is an **`i64`**, which is also available under the
name `int`. That is the right choice for most numbers in most programs. Reach for the other types when the
size or sign carries meaning: a byte of binary data is a `u8`, a pixel channel is a `u8`, a file size is a
`u64`.

## Writing integer literals

A number written directly in the program is a *literal*. Decimal digits are the usual way, and underscores
may be put between digits to make long numbers readable; they have no effect on the value:

```seto
population = 8_100_000_000
speed_of_light = 299_792_458
print(population)
print(speed_of_light)
```

```text
8100000000
299792458
```

Three other bases are available with a prefix:

| Prefix | Base | Example | Value |
|---|---|---|---|
| (none) | decimal | `255` | 255 |
| `0x` | hexadecimal | `0xFF` | 255 |
| `0o` | octal | `0o377` | 255 |
| `0b` | binary | `0b1111_1111` | 255 |

```seto
print(255, 0xFF, 0o377, 0b1111_1111)
print(0xDEAD_BEEF)
```

```text
255 255 255 255
3735928559
```

Hexadecimal is convenient for colours and masks, binary for individual bits. A leading minus sign makes a
literal negative: `-7`. (Strictly it is the unary minus operator applied to `7`; the compiler treats the
result as a single literal when it checks that it fits.)

### A literal takes the type it is given

A bare literal is an `i64` *unless the context asks for something else*. If you annotate the variable, the
literal becomes that type. The same happens when a literal appears in an expression with a variable of
another type:

```seto
small: u8 = 200
print(small + 55)

level: i16 = 1_000
print(level * 3)
```

```text
255
3000
```

Here `55` is read as a `u8` because it is added to `small`, which is a `u8`. And the compiler checks that
the literal **fits** in its type; one that does not is rejected immediately:

```text
byte: u8 = 256
```

The compiler says:

```text
main.seto: error: line 0: the literal 256 does not fit in u8
```

```text
byte: u8 = -1
```

The compiler says:

```text
main.seto: error: line 1: the literal -1 does not fit in u8
     1 | byte: u8 = -1
       | ^^^^^^^^^^^^^
```

```text
too_big = 9223372036854775808
```

The compiler says:

```text
main.seto: error: line 0: the literal 9223372036854775808 does not fit in i64
```

The largest `i64` literal is 9,223,372,036,854,775,807. Larger values need a `u64` annotation, and the
largest `u64` is 18,446,744,073,709,551,615.

## Arithmetic

The arithmetic operators work on integers as you would expect, with the usual precedence (multiplication
and division before addition and subtraction, and parentheses to override):

| Operator | Meaning | Example | Result |
|---|---|---|---|
| `+` | addition | `7 + 2` | `9` |
| `-` | subtraction | `7 - 2` | `5` |
| `*` | multiplication | `7 * 2` | `14` |
| `//` | whole-number division | `7 // 2` | `3` |
| `%` | remainder | `7 % 2` | `1` |
| `**` | power | `7 ** 2` | `49` |
| `-x` | negation | `-7` | `-7` |

```seto
print(2 + 3 * 4)       # multiplication first
print((2 + 3) * 4)     # parentheses first
print(10 - 4 - 3)      # left to right: (10 - 4) - 3
print(2 ** 10)
print(2 ** 3 ** 2)     # power is right to left: 2 ** (3 ** 2)
print(-2 ** 2)         # power binds tighter than the minus: -(2 ** 2)
print(2 * 3 % 4)       # * and % share a level, left to right: (2 * 3) % 4
```

```text
14
20
3
1024
512
-4
2
```

### Division is `//`, and it truncates

The slash `/` is reserved for decimal numbers, and using it on integers is an error with a helpful
pointer to the right operator:

```text
print(7 / 2)
```

The compiler says:

```text
main.seto: error: line 1: '/' is for floats; use // for integer division
     1 | print(7 / 2)
       | ^^^^^^^^^^^^
```

For whole numbers, `//` divides and **discards the fraction, rounding toward zero**, and `%` gives the
remainder that goes with it, so that `(a // b) * b + a % b == a` always holds:

```seto
print(7 // 2, 7 % 2)
print(-7 // 2, -7 % 2)
print(7 // -2, 7 % -2)
print(-7 // -2, -7 % -2)
```

```text
3 1
-3 -1
-3 1
3 -1
```

Read the second line: `-7 // 2` is `-3` (not `-4`), because the fraction is simply thrown away, and the
remainder `-1` takes the sign of the dividend (`-7`). The identity checks out: `-3 * 2 + -1 == -7`.

If you want the exact quotient as a decimal number, convert first (see [casting](#converting-between-integer-types)
below, and the [floats page](ch02-03-floats-and-booleans.md)):

```seto
total = 17
people = 4
print(total // people, total % people)
print(f64(total) / f64(people))
```

```text
4 1
4.25
```

### Dividing by zero stops the program

Dividing an integer by zero has no sensible answer, so the program stops with an error and exit status 1.
The compiler cannot always know in advance (the divisor may come from a variable or from the user), so this
is a run-time error:

```text
numerator = 10
denominator = 0
print(numerator // denominator)
```

Running it stops with this message:

```text
seto: integer division or modulo by zero
```

`%` by zero stops the same way. Check the divisor before dividing when it can be zero.

## Overflow

Every integer type has a largest and smallest value, so arithmetic can produce a result that does not fit.
That is **overflow**. What should a program do when `200 + 100` is computed in a `u8` that tops out at 255?
One possible answer is to wrap around and produce `44`, after which the program carries on with a wrong
number and nobody is told. Seto's default is to **stop with an error**:

```text
small: u8 = 200
print(small + 100)
```

Running it stops with this message:

```text
seto: integer overflow
```

```text
count: i32 = 2147483647
print(count + 1)
```

Running it stops with this message:

```text
seto: integer overflow
```

The program stopped at the faulty addition, with a message, rather than computing nonsense. Overflow is
checked for `+`, `-`, `*`, `**`, for negation, and for the one division that can overflow (the smallest
`i64` divided by `-1`). It applies to subtraction on unsigned types too, where going below zero is the
usual way to overflow:

```text
x: u8 = 5
y: u8 = 10
print(x - y)
```

Running it stops with this message:

```text
seto: integer overflow
```

Shifts (`<<`, below) do not report overflow for bits that are shifted out, only for an out-of-range shift
amount.

### Release mode wraps instead

The checks cost a little speed. When you build with `--release` (`seto build --release`, `seto run --release`)
arithmetic **wraps around**, the way the hardware does: values past the maximum come back around from the
minimum. The same program with the same numbers now prints a result instead of stopping:

```text
small: u8 = 200
print(small + 100)
count: i32 = 2147483647
print(count + 1)
x: u8 = 5
print(x - 10)
```

Running it prints:

```text
44
-2147483648
251
```

(`300` wrapped to `44`, `2147483648` wrapped to `-2147483648`, and `-5` wrapped to `251`.) Wrapping is
exactly what you want for hashes and checksums, where overflow is part of the algorithm. It is a trap
for ordinary arithmetic, which is why the default is to stop. The practical rule: **develop and test with
the default build, and switch to `--release` only when you have measured that you need the speed and your
tests pass.** More on this in [Build Options](ch10-07-build-options.md).

## Comparison

The six comparison operators produce a `bool` (`True` or `False`): `==` (equal), `!=` (not equal), `<`, `<=`,
`>`, `>=`.

```seto
a = 5
b = 3
print(a == b, a != b)
print(a < b, a <= b)
print(a > b, a >= b)
```

```text
false true
false false
true true
```

Both sides must have the same type. Comparing an `i64` with a `u8` is an error until you convert one of
them. Comparisons of two integers of the same type are the foundation of `if` and `while`, which come in
[Control Flow](ch02-07-control-flow.md).

## Bitwise operators

An integer is a row of bits, and a family of operators works on the bits directly:

| Operator | Meaning | Example | Result |
|---|---|---|---|
| `&` | bitwise AND | `6 & 3` | `2` (`110 & 011 = 010`) |
| `\|` | bitwise OR | `6 \| 3` | `7` (`110 \| 011 = 111`) |
| `^` | bitwise XOR (exclusive or) | `6 ^ 3` | `5` (`110 ^ 011 = 101`) |
| `~` | bitwise NOT (flip every bit) | `~5` | `-6` |
| `<<` | shift left | `1 << 4` | `16` |
| `>>` | shift right | `16 >> 2` | `4` |

```seto
print(6 & 3, 6 | 3, 6 ^ 3, ~5)
print(1 << 10, 1024 >> 3)
print(-16 >> 2)

flags: u8 = 0b1111_0000
print(flags >> 4)
print(~flags)
print(flags & 0b0011_1100)
print(flags | 1)
```

```text
2 7 5 -6
1024 128
-4
15
15
48
241
```

A few points:

- `>>` on a negative number keeps the sign (it is an *arithmetic* shift): `-16 >> 2` is `-4`.
- `~` flips every bit of the type's width, so `~flags` on a `u8` is `15` (`0b0000_1111`), not a negative
  number, while `~5` on an `i64` is `-6`.
- Bits shifted out of the left end are simply dropped: `16 << 4` on a `u8` gives `0`, with no overflow
  error. But a shift **amount** that is negative or at least the width of the type is an error.
- To *see* a number's bits, use the binary format in an f-string: `f"{flags:08b}"` prints `11110000`
  ([Printing and Input](ch02-05-printing-and-input.md) has the details).

```seto
mask: u8 = 0b0000_0100
value: u8 = 0b0000_0101
print(f"{value:08b} has bit 2 set: {(value & mask) != 0}")
print(f"{value ^ mask:08b} with bit 2 toggled off")
```

```text
00000101 has bit 2 set: true
00000001 with bit 2 toggled off
```

## No implicit mixing

When two quantities have different integer types, choose the type in which the calculation
should happen. Convert before the operation if you need a wider range for the intermediate
result. Converting the final result happens after the arithmetic, which may already have
overflowed.

Seto never converts between integer types silently. Adding an `i64` and an `i32` is an error even though
both are whole numbers, because the answer would have to be one type or the other and the compiler will
not guess:

```text
a: i64 = 3
b: i32 = 4
print(a + b)
```

The compiler says:

```text
main.seto: error: line 3: '+' needs both sides to have the same type, found i64 and i32 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     3 | print(a + b)
       | ^^^^^^^^^^^^
```

The compiler suggests the fix: convert one side so that both have the same type.

### Converting between integer types

To convert, use the type name as a function, `i32(x)`, `u8(x)`, `i64(x)` and so on:

```seto
a: i64 = 3
b: i32 = 4
print(a + i64(b))
print(i32(a) + b)
```

```text
7
7
```

Conversion between integer types **wraps**: only the low bits that fit are kept, and the result is
reinterpreted in the new type. No error is raised, because you asked for it by name:

```seto
n = 300
print(u8(n), i8(n), u16(n))
print(u8(-1), u32(-1), u64(-1))

byte: u8 = 200
print(i8(byte))
```

```text
44 44 300
255 4294967295 18446744073709551615
-56
```

`300` does not fit in eight bits, so `u8(300)` keeps the low eight bits (`300 - 256 = 44`). `u8(-1)` is
`255` because `-1` is all ones in binary. Widening is always exact (a `u8` fits in an `i64`):

```seto
byte: u8 = 200
wide: u32 = u32(byte) * 2
print(wide)
```

```text
400
```

Because converting is explicit, a quick look at the program shows every place where information could be
lost.

### Converting from and to decimals

`f64(n)` turns an integer into a decimal number, exactly for numbers up to 2^53 and rounded beyond.
Going the other way, `i64(x)` (or any integer type) **truncates toward zero** and **saturates**: a decimal
number too big for the target becomes the largest value of the type, and `NaN` becomes `0`.

```seto
print(i64(3.99), i64(-3.99), i64(0.5))
print(u8(255.9), u8(256.0), u8(-5.5))
print(i8(-129.0), i32(1e20))
```

```text
3 -3 0
255 255 0
-128 2147483647
```

See [Floating-Point Numbers and Booleans](ch02-03-floats-and-booleans.md) for more.

### Converting from text

`int("42")` reads a whole number from text, allowing spaces around it and a leading `+` or `-`. If the text
is not a number the program stops:

```seto
n = int("-42")
print(n + 1)
print(int("  7  ") * 6)
```

```text
-41
42
```

```text
print(int("12abc"))
```

Running it stops with this message:

```text
seto: invalid literal for int()
```

Programs that read input from a user should not stop on a typo. The safe version, `parse_int`, returns a
`Result` that you can inspect (it is covered in [Result and the try_ Method](ch06-03-result-and-try.md)):

```seto
match parse_int("12abc"):
    case Ok(value):
        print("number:", value)
    case Err(message):
        print("problem:", message)

match parse_int("120"):
    case Ok(value):
        print("number:", value)
    case Err(message):
        print("problem:", message)
```

```text
problem: invalid integer: 12abc
number: 120
```

## Helpful functions

A few built-in functions work on integers:

```seto
print(abs(-12), abs(12))
print(min(3, 8), max(3, 8))
print(gcd(12, 18))
```

```text
12 12
3 8
6
```

`abs` gives the magnitude, `min` and `max` pick the smaller or larger of two values, and `gcd` is the
greatest common divisor. `min` and `max` take exactly two arguments of the same type:

```text
small: i32 = 3
print(max(small, 10))
```

The compiler says:

```text
main.seto: error: line 2: conflicting types for T: i32 and i64
     2 | print(max(small, 10))
       | ^^^^^^^^^^^^^^^^^^^^^
```

`abs` of the smallest value of a signed type overflows (there is no positive `-128` in an `i8`) and stops
with the overflow error, like any other arithmetic.

`**` raises to a power. The exponent must not be negative: `2 ** -1` stops with the message
`integer ** a negative exponent`. The result is checked for overflow like everything else:

```seto
print(2 ** 62)
print(7 ** 2, 2 ** 0, 0 ** 0)
```

```text
4611686018427387904
49 1 1
```

## Which integer type should I use?

- **Default to `i64`.** It is big enough for almost any count, index or sum, and it is what a bare literal
  gives you.
- Use **`u8`** for bytes and small codes, **`u32`** and **`u64`** when a value can never be negative and
  you need the extra range (identifiers, sizes), and **`i32`**, **`i16`**, **`i8`** when you are matching a
  format or saving memory in a large list.
- Avoid unsigned types for quantities that you subtract: `a - b` underflows below zero, which is an error,
  whereas a signed type simply goes negative.
- Convert at the boundaries and compute in one type inside.

## Check your understanding

Try an addition near the upper limit of an unsigned type. Predict whether it fits before
running it, then compare the default and release builds using the options described above.

## Summary

- There are eight integer types: `i8 i16 i32 i64` (signed) and `u8 u16 u32 u64` (unsigned). A bare whole
  number is an `i64`, also called `int`.
- Literals may use `_` separators and the prefixes `0x`, `0o`, `0b`; a literal takes the type it is
  combined with and must fit in it.
- `//` divides and truncates toward zero, `%` is the matching remainder, `/` is not for integers, and
  dividing by zero stops the program.
- Overflow stops the program in the default build and wraps in `--release`.
- `&`, `|`, `^`, `~`, `<<`, `>>` work on bits.
- Different integer types never mix implicitly: convert with `i32(x)` and the like. Integer-to-integer
  conversion wraps; float-to-integer truncates and saturates.
- `int(text)` stops on bad text; `parse_int(text)` returns a `Result`.

Next: numbers with fractions, and truth values. [Floating-Point Numbers and
Booleans](ch02-03-floats-and-booleans.md).
