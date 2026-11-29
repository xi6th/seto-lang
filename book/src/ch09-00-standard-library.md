# The Standard Library

Seto's standard library is deliberately small, and almost all of it is available **without an import**.
Strings, lists and dictionaries have methods; there are numeric and I/O functions; and `Option` and
`Result` are ordinary types defined in Seto itself. The rest of the language, such as classes, threads and
channels, is covered in its own chapters.

This chapter is a reference. Each page lists every function of its area with what it takes, what it
returns and an example, so you can use it to look things up. If you are new to the language, read
[Common Programming Concepts](ch02-00-common-concepts.md) first.

## Where things live

| Page | Contents |
|---|---|
| [String Methods](ch09-01-strings.md) | `str`: indexing, slicing, `+` and `*`, the 24 methods, `ord`, `chr`, `str()` |
| [List Methods](ch09-02-lists.md) | `list[T]`: the 11 methods, `sorted`, `reversed`, `sum`, `min`, `max`, `enumerate`, `zip` |
| [Dictionaries](ch09-03-dicts.md) | `dict[K, V]`: indexing, `get`, `pop`, `update`, `keys`, `values`, `items` |
| [Math and Numbers](ch09-04-math.md) | `sqrt` and friends, `abs`, `gcd`, `parse_int`, `parse_float`, formatting numbers |
| [Files and the Console](ch09-05-files-and-console.md) | `print`, `input`, `read_line`, `read_file`, `write_file`, `args`, `env_var` |
| [Networking](ch09-06-networking.md) | `tcp_open` and the resolver behind it |
| [The Process, Time and Random Numbers](ch09-07-process-and-time.md) | `exit`, `panic`, `assert`, `time_ms`, `sleep_ms`, `rand_seed`, `rand_int` |

The types `Option[T]` and `Result[T, E]` and their methods (`unwrap`, `unwrap_or`, `map`, `and_then`, and so
on) are in [Generics, Option and Result](ch06-00-generics-option-result.md). `spawn`, `Channel`, `Mutex`
and `Atomic` are in [Concurrency](ch08-00-concurrency.md).

## Every built-in name

For quick lookup, here is every name that the language provides without an import, grouped by purpose:

| Group | Names |
|---|---|
| Conversion and length | `len`, `str`, `int`, `float`, `i8` `i16` `i32` `i64` `u8` `u16` `u32` `u64`, `f64`, `ord`, `chr` |
| Numbers | `abs`, `min`, `max`, `sum`, `gcd`, `sqrt`, `floor`, `ceil`, `round`, `trunc`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log`, `log2`, `log10`, `pow`, `hypot`, `PI`, `E` |
| Collections | `sorted`, `reversed`, `enumerate`, `zip`, `range` |
| Input and output | `print`, `input`, `read_line`, `read_file`, `write_file`, `args`, `env_var` |
| Parsing | `parse_int`, `parse_float` |
| Process and time | `exit`, `panic`, `assert`, `assert_eq`, `time_ms`, `sleep_ms`, `rand_seed`, `rand_int` |
| Network | `tcp_open` |
| Types | `Option`, `Result`, `Some`, `Ok`, `Err`, `None`, `Task`, `Channel`, `Mutex`, `Atomic`, `list`, `dict`, `tuple`, `ref`, `mut` |
| Concurrency | `spawn`, `defer` |

Names that start with an underscore are the library's own internals; do not use them.

## Conventions you will see everywhere

The library is consistent about a few things, and knowing them makes the pages quicker to read.

**No exceptions.** A function that can fail does not raise; it says so in its return type.

* `Option[T]` is "a value or nothing": `read_line()`, `env_var(name)` and `d.get(key)` use it.
* `Result[T, E]` is "a value or an error message": `parse_int`, `parse_float`, `read_file` and `write_file`
  use it.
* A search that has an obvious "not found" number returns -1: `s.find(x)`, `xs.index(x)`.
* `xs.remove(x)` returns a `bool` saying whether it removed anything.

**Errors that are mistakes stop the program.** An index out of range, a missing dictionary key read with
`d[k]`, an empty separator, integer overflow and division by zero are bugs, not conditions to handle. They
end the program with a message on standard error and exit status 1.

**Methods borrow, functions that consume say so.** Calling `s.upper()` or `xs.count(1)` leaves `s` and `xs`
usable afterwards. Passing a string or list *by value* to your own function moves it; take `ref[...]` when
a function only needs to read.

**Mutating methods return nothing.** `xs.sort()`, `xs.append(x)` and `d.clear()` change the value and
return nothing, so they cannot be mistaken for functions that return a changed copy. When you want a changed
copy, use `sorted(xs)`, `reversed(xs)` or `xs.copy()`.

```seto
xs = [3, 1, 2]
print(sorted(xs))
print(xs)
xs.sort()
print(xs)

words = "the quick brown fox".split()
print(words)
print(", ".join(words))
print(parse_int("42").unwrap_or(0) + 1)

counts: dict[str, i64] = {}
for w in ["a", "b", "a"]:
    counts[w] = counts.get(w, 0) + 1
print(counts)
```

Output:

```text
[1, 2, 3]
[3, 1, 2]
[1, 2, 3]
['the', 'quick', 'brown', 'fox']
the, quick, brown, fox
43
{'a': 2, 'b': 1}
```

## What is not in the standard library

Seto does not ship with, and does not yet provide: a regular-expression engine, JSON or other data
formats, date and time formatting, directory listing or file deletion, sockets beyond `tcp_open`, HTTP,
or a command-line argument parser. Some of this can be written in Seto and shared as a package; see
[Creating Packages](ch10-03-packages.md) and [Registries and Publishing](ch10-05-registries-and-publishing.md).

## Summary

* The standard library is always available; there is nothing to import.
* This chapter is a reference with one page per area: strings, lists, dictionaries, math, files and the
  console, networking, and the process.
* Failures are values (`Option`, `Result`, `-1`, `bool`) when a caller can reasonably handle them, and
  stop the program when they are bugs.
