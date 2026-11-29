# Common Programming Concepts

When a program feels hard to read, pick one expression and ask what value it produces. Then
ask where that value goes. You can use those two questions to follow everything from a line of
arithmetic to a loop that fills a list.

This chapter covers the ideas that nearly every program uses: values, variables, numbers, text, decisions,
repetition and functions. They are the vocabulary of programming, and almost everything later in the book
is built from them. Each page introduces a few ideas, shows them in small runnable programs, and explains
the compiler's messages when you get them wrong.

The pages build on one another, so read them in order the first time:

1. [Variables and Types](ch02-01-variables.md): naming a value, and what a type is.
2. [Integer Types](ch02-02-integers.md): whole numbers of different sizes, arithmetic, and what happens when
   a result does not fit.
3. [Floating-Point Numbers and Booleans](ch02-03-floats-and-booleans.md): decimals, true and false, and
   making decisions with comparisons.
4. [Strings](ch02-04-strings.md): text.
5. [Printing and Input](ch02-05-printing-and-input.md): showing values and reading what a user types.
6. [Functions](ch02-06-functions.md): naming and reusing a piece of code.
7. [Control Flow](ch02-07-control-flow.md): `if`, `while`, `for`.
8. [Closures and Functions as Values](ch02-08-closures.md): passing code around.
9. [Tuples and Unpacking](ch02-09-tuples.md): grouping a few values.
10. [Lists and Dictionaries](ch02-10-lists-and-dicts.md): collections of values.

## A first look

Here is a complete program that uses most of what this chapter teaches. Do not worry about understanding
every detail; the point is to see how the pieces fit together and to have something to refer back to.

```seto
# Average of some measurements, with a verdict.

def average(values: ref[list[f64]]) -> f64:
    total = 0.0
    for v in values:
        total += v
    return total / f64(len(values))

readings = [21.5, 22.0, 19.5, 23.0]
mean = average(readings)
limit: f64 = 22.0

print(f"{len(readings)} readings, mean {mean:.2f}")
if mean > limit:
    print("too warm")
else:
    print("within the limit")
```

```text
4 readings, mean 21.50
within the limit
```

Read it from the top:

- A line starting with `#` is a **comment**.
- `def average(...)` defines a **function**. The words after the colon, indented, are its **body**.
- `readings` and `mean` are **variables**: names that stand for values. `readings` holds a **list** of
  decimal numbers; `mean` holds one decimal number.
- `limit: f64 = 22.0` creates a variable and states its **type** (`f64`, a decimal number) explicitly.
- `for v in values:` repeats its body once for each element.
- `f"..."` is a **formatted string**: the parts in braces are replaced by values, and `:.2f` asks for two
  digits after the decimal point.
- `if mean > limit:` chooses between two blocks depending on a **comparison**.

## Statements and expressions

Two terms will recur. An **expression** is a piece of code that produces a value: `2 + 3`, `len(readings)`,
`mean > limit`. A **statement** is a complete instruction that does something: `limit = 22.0`,
`print("hello")`, an `if` with its block. Statements are made of expressions. In Seto each statement
sits on its own line, and a block of statements is written by indenting them under a header line that ends
with a colon.

```seto
x = 3 + 4        # a statement; 3 + 4 is an expression with the value 7
print(x * 2)     # a statement; x * 2 is an expression with the value 14
```

```text
14
```

When a statement is too long for one line, you can continue it inside parentheses, brackets or braces:

```seto
total = (1 + 2 +
         3 + 4)
print(total)
```

```text
10
```

## Everything has a type

The thread through this whole chapter is that **every value has a type, and the compiler checks it**.
`3` is a whole number, `3.0` is a decimal number, `"3"` is text, and these are three different things.
Seto never quietly turns one into another: if you want to add a whole number to a decimal one, you say
how, and the compiler refuses until you do. That can feel strict at first. It pays off because a whole
class of mistakes, using a number where text was meant, or mixing units, shows up as a compile error
with a line number instead of a wrong answer at run time.

```text
count = 3
price = 0.5
print(count * price)
```

The compiler says:

```text
main.seto: error: line 3: '*' needs both sides to have the same type, found i64 and f64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     3 | print(count * price)
       | ^^^^^^^^^^^^^^^^^^^^
```

The message reads "there are no implicit conversions: convert one side", and the fix is to say what you
mean, `f64(count) * price`. You will see this message again and know exactly what it asks for.

## Check your understanding

Read one example from top to bottom and label each line as a definition, an assignment or a
call. Identify the values each expression produces before running it.

## Summary

- A program is a list of statements; statements are built from expressions; blocks are made by indentation.
- Variables name values, and every value has a type that the compiler checks.
- There are no implicit conversions between types; you convert on purpose.
- The rest of this chapter takes the pieces one at a time, starting with [Variables and
  Types](ch02-01-variables.md).
