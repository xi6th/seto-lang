# Printing and Input

When you type a number in a terminal, the program first receives text. A good way to follow an
interactive example is to write down the line the user types, the value the program parses
from it, and the text it ultimately prints.

A program that cannot show its results or read what a user types is hard to use. This page covers both
directions: **output** with `print` and f-strings, and **input** from the keyboard, from files piped into
the program, from command-line arguments and from the environment.

## print

You have used `print` since the first page. Here is everything it can do.

```seto
print("Hello")
print(42)
print(3.5)
print(True)
print()
print("after an empty line")
```

```text
Hello
42
3.5
true

after an empty line
```

`print` writes its arguments and then a newline. Called with no arguments it writes only the newline,
which is how you print a blank line. Given several arguments of any types, it separates them with a space:

```seto
name = "Ada"
age = 36
print("name:", name, "age:", age)
print(1, 2.5, True, "text")
```

```text
name: Ada age: 36
1 2.5 true text
```

Every kind of value can be printed: integers, decimals, booleans, strings, and the collections and objects
you will meet later. Their printed forms are chosen to be readable and unambiguous:

```seto
print([1, 2, 3])
print(["red", "green"])
print([1.5, 2.5])
print([[1, 2], [3]])
print((1, "x", 2.5))
print({"a": 1, "b": 2})
print([True, False])
```

```text
[1, 2, 3]
['red', 'green']
[1.5, 2.5]
[[1, 2], [3]]
(1, 'x', 2.5)
{'a': 1, 'b': 2}
[true, false]
```

Strings inside a collection are shown with single quotes so you can tell `['1', '2']` (strings) from
`[1, 2]` (numbers). A plain string is printed bare. Booleans always print in lower case. Printing never
uses up what it prints, so you can print a list as often as you like.

### Changing the separator and the ending

Two keyword arguments change how `print` joins and ends its output. `sep` is the text placed between
arguments, and `end` is the text written after the last one (a newline by default):

```seto
print("a", "b", "c", sep="-")
print("a", "b", "c", sep="")
print(1, 2, 3, sep=", ", end=".\n")
print("tab", "separated", sep="\t")
print("one", "two", sep="\n")
```

```text
a-b-c
abc
1, 2, 3.
tab	separated
one
two
```

Setting `end=""` keeps the cursor on the same line, so that several calls can build up a line:

```seto
for i in range(5):
    print(i, end=" ")
print()

print("Loading", end="")
for i in range(3):
    print(".", end="")
print(" done")
```

```text
0 1 2 3 4 
Loading... done
```

### Printing your own types

Printing an object of a class you defined shows its name and fields. If you define a `__str__` method that
returns a string, `print`, `str()` and f-strings use that instead ([Classes](ch04-00-classes.md) covers
methods):

```seto
class Point:
    def __init__(self, x: i64, y: i64):
        self.x = x
        self.y = y

class Named:
    def __init__(self, label: str):
        self.label = label

    def __str__(self) -> str:
        return "<" + self.label + ">"

print(Point(3, 4))
print(Named("home"))
print(f"{Named('work')}")
```

```text
Point(x=3, y=4)
<home>
<work>
```

## Formatted strings

Joining strings with `+` and `str()` gets clumsy. An **f-string** is a string literal with an `f` in front;
anything in braces `{ }` is evaluated and its value is inserted:

```seto
name = "Ada"
age = 36
print(f"{name} is {age} years old")
print(f"next year she will be {age + 1}")
print(f"{name.upper()} has {len(name)} letters")
print(f"{[1, 2, 3]} has {len([1, 2, 3])} items")
```

```text
Ada is 36 years old
next year she will be 37
ADA has 3 letters
[1, 2, 3] has 3 items
```

The braces can hold any expression: arithmetic, a function call, an index, a method call. The values are
only read, never moved. To include a literal brace, double it:

```seto
n = 5
print(f"{{n}} is written {n} here")
print(f"{{{n}}}")
```

```text
{n} is written 5 here
{5}
```

Both kinds of quote may be used inside the braces, as long as you pick the one that is not delimiting the
f-string, or the other kind:

```seto
fruit = {"apple": 3}
print(f"{'single'} and {"double"}")
print(f"apples: {fruit['apple']}")
```

```text
single and double
apples: 3
```

### Format specifications

After the expression you may write a colon and a **format specification** that controls the width,
alignment and notation of the value:

```text
{ expression : [[fill]align] [sign] [0] [width] [,] [.precision] [type] }
```

Every part is optional. Here they are one at a time.

**Width and alignment.** A number is the *minimum width*; shorter values are padded. `<` aligns left, `>`
right, `^` centre. Numbers align right by default and text left:

```seto
n = 42
word = "seto"
print(f"[{n:6}] [{n:<6}] [{n:>6}] [{n:^6}]")
print(f"[{word:8}] [{word:>8}] [{word:^8}]")
```

```text
[    42] [42    ] [    42] [  42  ]
[seto    ] [    seto] [  seto  ]
```

**Fill character.** A character before the alignment symbol is used for padding instead of spaces:

```seto
n = 42
print(f"[{n:*^10}]")
print(f"[{n:->10}]")
print(f"[{'seto':.<10}]")
```

```text
[****42****]
[--------42]
[seto......]
```

**Sign and zero padding.** `+` always shows the sign. A leading `0` before the width pads with zeros
after the sign:

```seto
a = 42
b = -42
print(f"{a:+} {b:+}")
print(f"{a:05} {b:05}")
print(f"{a:+06}")
```

```text
+42 -42
00042 -0042
+00042
```

**Thousands separator.** A comma groups digits in threes:

```seto
population = 8100000000
print(f"{population:,}")
print(f"{-1234567:,}")
print(f"{population:>16,}")
```

```text
8,100,000,000
-1,234,567
   8,100,000,000
```

**Precision and the `f` type.** For decimals, `.N` followed by `f` prints `N` digits after the point, rounding
as needed. For strings, `.N` cuts the string to at most `N` bytes:

```seto
x = 3.14159265
print(f"{x}")
print(f"{x:.2f}")
print(f"{x:.0f}")
print(f"{x:10.3f}|")
print(f"{x:<10.3f}|")
print(f"{x:010.3f}")
print(f"{x:+.1f}")
print(f"{1234567.891:,.2f}")
print(f"{'seto':.2}")
print(f"{5:.2f}")
```

```text
3.14159265
3.14
3
     3.142|
3.142     |
000003.142
+3.1
1,234,567.89
se
5.00
```

The last line shows that an integer may be printed with `f`: it becomes a decimal for printing.

**Other types.** The letter at the end selects the notation:

| Type | Meaning | Applies to | Example | Result |
|---|---|---|---|---|
| `d` | decimal integer | integers | `f"{255:d}"` | `255` |
| `x` | hexadecimal, lower case | integers | `f"{255:x}"` | `ff` |
| `X` | hexadecimal, upper case | integers | `f"{255:X}"` | `FF` |
| `o` | octal | integers | `f"{255:o}"` | `377` |
| `b` | binary | integers | `f"{255:b}"` | `11111111` |
| `f` | fixed-point decimal | decimals and integers | `f"{3.5:f}"` | `3.500000` |
| `e` / `E` | scientific notation | decimals | `f"{12345.678:.2e}"` | `1.23e+04` |
| `s` | text | strings | `f"{'hi':s}"` | `hi` |

```seto
n = 255
print(f"{n:d} {n:x} {n:X} {n:o} {n:b}")
print(f"{n:08b}")
print(f"{n:>8x}|{n:#>8x}")
print(f"{12345.678:e}")
print(f"{12345.678:.2e} {12345.678:.2E}")
print(f"{3.5:f}")
```

```text
255 ff FF 377 11111111
11111111
      ff|######ff
1.234568e+04
1.23e+04 1.23E+04
3.500000
```

Combining them gives aligned tables:

```seto
items = ["apple", "melon", "fig"]
prices = [1.2, 3.75, 0.5]
print(f"{'item':<8}{'price':>8}")
total = 0.0
for i in range(len(items)):
    print(f"{items[i]:<8}{prices[i]:>8.2f}")
    total += prices[i]
print(f"{'total':<8}{total:>8.2f}")
```

```text
item       price
apple       1.20
melon       3.75
fig         0.50
total       5.45
```

A type letter must suit the value, and the compiler checks it:

```text
print(f"{3.14:d}")
```

The compiler says:

```text
main.seto: error: line 1: the format type 'd' does not work for a f64
     1 | print(f"{3.14:d}")
       | ^^^^^^^^^^^^^^^^^^
```

```text
n = 5
print(f"{n:s}")
```

The compiler says:

```text
main.seto: error: line 2: the format type 's' does not work for a i64
     2 | print(f"{n:s}")
       | ^^^^^^^^^^^^^^^
```

A malformed specification is also reported:

```text
n = 255
print(f"{n:#x}")
```

The compiler says:

```text
main.seto: error: line 2: invalid format spec '#x' (expected [[fill]align][+][0][width][,][.precision][type])
     2 | print(f"{n:#x}")
       | ^^^^^^^^^^^^^^^^
```

Extras such as `{x=}`, `{x!r}` and a nested width `{x:{w}}` are not supported, and the compiler rejects
them. Compute the pieces first and format them with the forms above.

## Reading input

### One line: input

`input()` reads a line typed by the user and returns it **without** the final newline. Give it a prompt and
it prints the prompt (with no newline) first:

```text
print("What is your name?")
name = input()
print(f"Hello, {name}!")
```

Running it prints:

```text
What is your name?
Hello, Ada!
```

(Here and below the program was given the line `Ada` as input. When you run it in a terminal you type the
line and press Enter.) The prompt form puts the question and the answer on one line:

```text
name = input("Name: ")
print("Hello, " + name)
```

`input` always returns a `str`. To get a number, convert it:

```text
print("Enter two numbers:")
a = int(input())
b = int(input())
print(f"{a} + {b} = {a + b}")
```

Running it prints:

```text
Enter two numbers:
20 + 22 = 42
```

`int(...)` stops the program with `invalid literal for int()` if the user types something else. To handle
that gracefully, use `parse_int`, which returns a `Result` to examine:

```text
print("How many?")
match parse_int(input()):
    case Ok(count):
        print(f"{count} it is")
    case Err(message):
        print("please type a whole number:", message)
```

Running it prints:

```text
How many?
please type a whole number: invalid integer: twelve
```

`input()` stops the program if there is no more input (the user pressed Ctrl-D, or the data ran out):

```text
line = input()
print("never reached")
```

Running it stops with this message:

```text
seto: panic: input: end of input
```

### Many lines: read_line

`read_line()` is the careful form. It returns an `Option[str]`: `Some(line)` for a line and `None` at the
end of input. That is exactly what a loop that reads *all* the input needs:

```text
total = 0
count = 0
while True:
    match read_line():
        case Some(line):
            total += int(line)
            count += 1
        case None:
            break
print(f"{count} numbers, total {total}")
```

Running it prints:

```text
3 numbers, total 60
```

The same program works with typed input (finish with Ctrl-D) and with a file fed in from the shell:

```sh
seto sum.seto < numbers.txt
cat numbers.txt | seto sum.seto
```

([Option](ch06-02-option.md) and `match` are explained later; for now, read the pattern as "if there is a line,
use it; if there is none, stop".)

### Command-line arguments

Words typed after the program name arrive in a list returned by `args()`:

```text
words = args()
print(f"{len(words)} arguments")
for word in words:
    print("-", word)
```

Running it prints:

```text
3 arguments
- alpha
- beta
- gamma
```

With `seto`, give the arguments after the file name (`seto args.seto alpha beta gamma`) or, inside a
package, after `--` (`seto run -- alpha beta gamma`). The program name itself is not included.

### Environment variables

`env_var(name)` looks up an environment variable and returns an `Option[str]`, because it might not be
set:

```seto
match env_var("SETO_SURELY_UNSET_VARIABLE"):
    case Some(value):
        print("set to", value)
    case None:
        print("not set")
```

```text
not set
```

### Files

Reading and writing whole files is covered in [Files and the Console](ch09-05-files-and-console.md); the
functions `read_file(path)` and `write_file(path, text)` return a `Result` just like `parse_int` does.

## Where output goes

`print` writes to **standard output**. Runtime errors and panics, such as `seto: integer overflow`, go to
**standard error**, a separate stream, so the shell can keep them apart:

```sh
seto report.seto > output.txt        # only standard output goes to the file
seto report.seto 2> errors.txt       # only the error messages
seto report.seto | sort              # standard output into another program
```

There is no separate function for writing to standard error; the runtime's own error messages are the
only things that use it.

## Check your understanding

Use a custom separator in a call to `print`, then change only its line ending. Look at where
the second call's output begins.

## Summary

- `print(a, b, ...)` writes its arguments separated by spaces and ends with a newline; `sep=` and `end=`
  change those. It prints every type; strings in collections show in quotes, booleans in lower case.
- An object prints as `Name(field=value, ...)` unless its class defines `__str__`.
- f-strings (`f"... {expression:spec} ..."`) insert values. A spec is
  `[[fill]align][sign][0][width][,][.precision][type]` with types `d x X o b f e E s`. Use `{{` and `}}` for
  literal braces.
- `input(prompt)` reads a line as a `str` and stops the program at the end of input; `read_line()` returns
  an `Option` and is the tool for reading everything.
- `int(text)` and `float(text)` stop on bad text; `parse_int` and `parse_float` return a `Result`.
- `args()` gives the command-line arguments and `env_var(name)` an environment variable as an `Option`.
- `print` goes to standard output; run-time errors go to standard error.

You now know the types and how to show and read them. Next, packaging code for reuse:
[Functions](ch02-06-functions.md).
