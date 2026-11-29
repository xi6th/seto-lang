# Generics, Option and Result

Take a lookup that might return a position and a parser that might return an error. Both have
more than one outcome, but only the parser has a failure reason to carry. Let that difference
guide the return type.

Every program ends up asking two questions that have nothing to do with what the program is *for*:

1. **How do I write this once and use it with many types?** A function that finds the largest number in a
   list is the same function whether the list holds `i64` or `f64` values. A stack that stores integers is
   the same stack as one that stores strings.
2. **How do I say that something might not be there, or might have gone wrong?** Looking up a name in a
   list can fail to find it. Reading a number from text can fail because the text is not a number.

Seto answers the first question with **generics** and the second with two small generic types, `Option` and
`Result`. The two answers are related: `Option` and `Result` are themselves written in Seto, as generic
enums, in the library that is compiled in front of every program.

## A first look

Here is the whole chapter in one program. Read it now and do not worry about the details; each piece is
explained on its own page.

```seto
def largest[T](xs: ref[list[T]]) -> T:
    best = xs[0].clone()
    for x in xs:
        if x > best:
            best = x.clone()
    return best

def position(xs: ref[list[i64]], wanted: i64) -> Option[i64]:
    for i in range(len(xs)):
        if xs[i] == wanted:
            return Some(i)
    return None

def parse_pair(a: ref[str], b: ref[str]) -> Result[i64, str]:
    x = parse_int(a).try_()
    y = parse_int(b).try_()
    return Ok(x + y)

nums = [3, 9, 4]
print(largest(nums))
print(largest([1.5, 0.5]))
print(position(nums, 9))
print(position(nums, 7))
print(parse_pair("20", "22"))
print(parse_pair("20", "x"))
```

Output:

```text
9
1.5
Option[i64].Some(1)
Option[i64].Nothing
Result[i64, str].Ok(42)
Result[i64, str].Err('invalid integer: x')
```

`largest` is *generic*: the `[T]` after its name introduces a type parameter, and one definition works for
integers and floats alike. `position` returns an `Option[i64]`: either `Some(index)` or `None`, so a missing
element is part of the function's type instead of a magic number such as `-1`. `parse_pair` returns a
`Result[i64, str]`: either `Ok(value)` or `Err(message)`, and `try_()` hands an error straight back to the
caller.

## No exceptions

Seto has no exceptions. A function that can fail says so in its return type, and the caller has to deal
with the answer, either by looking inside it with `match` or by passing it on with `try_()`. Nothing
jumps out of a function behind the reader's back. Mistakes that cannot be recovered from (an array index
out of range, an integer that overflows, a `panic`) stop the program with a message instead; that is the
subject of the [last page of this chapter](ch06-04-panic-and-exit.md).

## Reading the types

The types in this chapter are small, and each one tells the caller something specific. It pays to read them
fluently:

| Type | Read it as | The caller must |
|---|---|---|
| `i64` | always an integer | nothing |
| `Option[i64]` | an integer, *or nothing* | decide what "nothing" means |
| `Result[i64, str]` | an integer, *or an error message* | decide what to do about the error |
| `Result[Option[i64], str]` | an error message, or (an integer or nothing) | handle both layers |
| `list[Option[str]]` | a list in which each element may be missing | check each element |
| `Box[i64]`, `Stack[str]` | a container for one particular element type | nothing, the element type is fixed |

A generic type is always written with its arguments: `Option[i64]`, never a bare `Option`. The arguments
are part of the type, so an `Option[i64]` and an `Option[str]` are as different as an `i64` and a `str`.

The three ideas combine freely. A generic `Stack[T]` whose `pop` returns an `Option[T]`, and a function
returning a `Result[Stack[i64], str]`, are both ordinary uses; the rest of the chapter shows how to write
and take apart each layer.

## What is in this chapter

* [Generic Functions and Classes](ch06-01-generic-functions-and-classes.md) shows how to write code that
  works for many types, and what the compiler does with it.
* [Option](ch06-02-option.md) is the type for "a value, or nothing".
* [Result and the try_ Method](ch06-03-result-and-try.md) is the type for "a value, or an error", and the
  method that makes passing errors on painless.
* [Panics and Exit Codes](ch06-04-panic-and-exit.md) covers the failures that stop the program, `assert`,
  and how a program reports success or failure to the shell.

## Check your understanding

For a lookup, choose a type that represents absence. For an operation that can fail for a
reason the caller needs, choose a type that carries that reason.
