# Result and the try_ Method

Follow the error path before following the success path. A failing call can return through
`try_` immediately, so later lines in that function may never run. The caller then receives
the reason and decides what to do with it.

`Option` says "there may be nothing". Often that is not enough: when something goes wrong, the caller wants
to know *what*. A file that does not exist is different from a file that cannot be read; text that is not a
number should say what it was. `Result[T, E]` carries that information.

A `Result[T, E]` is exactly one of two things:

* `Ok(value)`, a success holding a `T`, or
* `Err(error)`, a failure holding an `E`.

`T` and `E` are independent. The error type is often `str` (a message), and it can be any type, including a
class of your own.

## Producing a Result

```seto
def divide(a: i64, b: i64) -> Result[i64, str]:
    if b == 0:
        return Err("division by zero")
    return Ok(a // b)

print(divide(10, 2))
print(divide(1, 0))
```

Output:

```text
Result[i64, str].Ok(5)
Result[i64, str].Err('division by zero')
```

The function's return type, `Result[i64, str]`, tells every caller that it may fail and what a failure looks
like. As with `Option`, the full type is part of the printed form. Both type arguments must be known: the
`Ok(5)` below does not say what the error type is, so a variable needs an annotation.

```text
r = Ok(5)
print(r)
```

The compiler says:

```text
main.seto: error: line 1: cannot infer the type parameter E of Result; write Result[...] or give the value a type
     1 | r = Ok(5)
       | ^^^^^^^^^
```

```seto
r: Result[i64, str] = Ok(5)
e: Result[i64, str] = Err("failed")
print(r)
print(e)
```

Output:

```text
Result[i64, str].Ok(5)
Result[i64, str].Err('failed')
```

## The library already returns Results

Functions in the standard library that can fail return a `Result` and never raise anything. For example,
`parse_int` and `parse_float` turn text into numbers:

```seto
print(parse_int("42"))
print(parse_int("4x2"))
print(parse_float("3.5"))
print(parse_float("abc"))
print(parse_int("  17 ").unwrap())
```

Output:

```text
Result[i64, str].Ok(42)
Result[i64, str].Err('invalid integer: 4x2')
Result[f64, str].Ok(3.5)
Result[f64, str].Err('invalid number: abc')
17
```

Both ignore whitespace around the number, and both put the offending text into the error message.

## Taking a Result apart with match

As with `Option`, `match` has one case per possibility, and the compiler checks that both are covered:

```seto
def describe(r: ref[Result[i64, str]]) -> str:
    match r:
        case Ok(v):
            return "ok " + str(v)
        case Err(e):
            return "error: " + e

a: Result[i64, str] = Ok(1)
b: Result[i64, str] = Err("bad input")
print(describe(a))
print(describe(b))
print(describe(a))
```

Output:

```text
ok 1
error: bad input
ok 1
```

Taking the `ref[...]` form of the parameter means the caller still has the result afterwards, as with
options.

## The methods of Result

| Method | Returns | What it does |
|---|---|---|
| `is_ok()` / `is_err()` | `bool` | which case it is |
| `unwrap()` | `T` | the value; stops the program on `Err` |
| `unwrap_err()` | `E` | the error; stops the program on `Ok` |
| `expect(msg)` | `T` | the value; stops the program with `msg` on `Err` |
| `unwrap_or(default)` | `T` | the value, or `default` on `Err` |
| `unwrap_or_else(f)` | `T` | the value, or `f(error)` on `Err` |
| `map(f)` | `Result[U, E]` | applies `f` to an `Ok` value; an `Err` passes through |
| `map_err(f)` | `Result[T, F]` | applies `f` to an `Err` value; an `Ok` passes through |
| `and_then(f)` | `Result[U, E]` | like `map`, but `f` itself returns a `Result` |
| `or_else(f)` | `Result[T, F]` | on `Err`, calls `f(error)` to try something else |

```seto
def divide(a: i64, b: i64) -> Result[i64, str]:
    if b == 0:
        return Err("division by zero")
    return Ok(a // b)

r = divide(7, 2)
print(r.is_ok())
print(r.is_err())

print(divide(9, 3).unwrap_or(0))
print(divide(9, 0).unwrap_or(0))
print(divide(1, 0).unwrap_err())

print(divide(8, 2).map(lambda v: v + 1))
print(divide(8, 0).map(lambda v: v + 1))

print(divide(8, 0).map_err(lambda e: "error: " + e))

print(divide(8, 2).and_then(lambda v: divide(v, 2)))
print(divide(8, 0).and_then(lambda v: divide(v, 2)))

print(divide(8, 0).or_else(lambda e: divide(1, 1)))
print(divide(8, 0).unwrap_or_else(lambda e: len(e)))
```

Output:

```text
true
false
3
0
division by zero
Result[i64, str].Ok(5)
Result[i64, str].Err('division by zero')
Result[i64, str].Err('error: division by zero')
Result[i64, str].Ok(2)
Result[i64, str].Err('division by zero')
Result[i64, str].Ok(1)
16
```

A few of these deserve a sentence each:

* `map` changes the success value and leaves an error alone; `map_err` is the mirror image, changing only
  the error. `map_err` is how you adapt an error to the type a caller expects.
* `and_then` chains operations that can each fail. The second step runs only if the first succeeded, and
  the first error stops the chain.
* `or_else` is the recovery counterpart: on an error it tries something else, and the something else can
  fail with a different error type.
* `unwrap_or_else` receives the error, so the fallback can depend on it.

As with `Option`, the methods that take the contents out consume the result; use `match` on a `ref` if you
need to look and keep it.

### unwrap and expect on a Result

These stop the program when the result is an `Err`, and the failure is named:

```text
r: Result[i64, str] = Err("boom")
print(r.unwrap())
```

Running it prints this and exits with status 1:

```text
seto: panic: called unwrap() on an Err value
```

```text
r: Result[i64, str] = Err("boom")
print(r.expect("could not load the configuration"))
```

Running it prints this and exits with status 1:

```text
seto: panic: could not load the configuration
```

Use them when failure cannot happen, or in small scripts where stopping *is* the right response. Elsewhere,
return the error to the caller.

## Passing errors up: try_

Programs spend much of their time calling things that can fail from functions that can fail. Written with
`match` alone, every call needs five lines to say "if it failed, fail too":

```seto
def parse_digit(s: ref[str]) -> Result[i64, str]:
    match s:
        case "1": return Ok(1)
        case "2": return Ok(2)
        case _: return Err("not a digit: " + s)

def add_verbose(a: ref[str], b: ref[str]) -> Result[i64, str]:
    x = 0
    match parse_digit(a):
        case Ok(v):
            x = v
        case Err(e):
            return Err(e)
    y = 0
    match parse_digit(b):
        case Ok(v):
            y = v
        case Err(e):
            return Err(e)
    return Ok(x + y)

print(add_verbose("1", "2"))
print(add_verbose("1", "x"))
```

Output:

```text
Result[i64, str].Ok(3)
Result[i64, str].Err('not a digit: x')
```

`try_()` says the same thing in one word. On `Ok(v)` it evaluates to `v`. On `Err(e)` it makes the
**enclosing function return `Err(e)` right away**:

```seto
def parse_digit(s: ref[str]) -> Result[i64, str]:
    match s:
        case "1": return Ok(1)
        case "2": return Ok(2)
        case _: return Err("not a digit: " + s)

def add(a: ref[str], b: ref[str]) -> Result[i64, str]:
    x = parse_digit(a).try_()
    y = parse_digit(b).try_()
    return Ok(x + y)

print(add("1", "2"))
print(add("1", "x"))
print(add("y", "2"))
```

Output:

```text
Result[i64, str].Ok(3)
Result[i64, str].Err('not a digit: x')
Result[i64, str].Err('not a digit: y')
```

Trace the last call: `parse_digit("y")` is an `Err`, so `try_()` returns that `Err` from `add`; the second
`parse_digit` is never called. The function reads like the case where everything works, and the error path
is handled for you.

Cleanup is not skipped: anything the function owns is released on the early return exactly as on a normal
one, and calls registered with `defer` still run (see [defer and with](ch08-04-defer-and-with.md)).

### The rules of try_

`try_()` returns early, so it only makes sense inside a function whose return type can hold the failure.
The compiler checks both requirements. First, the function must return a `Result` at all:

```text
def f() -> i64:
    r: Result[i64, str] = Ok(1)
    return r.try_()
```

The compiler says:

```text
main.seto: error: line 3: try_() needs the function to return a Result
     3 |     return r.try_()
       |     ^^^^^^^^^^^^^^^
```

Second, the error types must match, because the same error value is passed on. A `Result[i64, str]` cannot
be passed up as a `Result[i64, i64]`:

```text
def f() -> Result[i64, i64]:
    r: Result[i64, str] = Ok(1)
    x = r.try_()
    return Ok(x)
```

The compiler says:

```text
main.seto: error: line 3: try_() passes the error on, so the function must return an error of the same type (str vs i64)
     3 |     x = r.try_()
       |     ^^^^^^^^^^^^
```

When the types differ, convert the error first with `map_err`, which is exactly what it is for:

```seto
class ConfigError:
    key: str
    reason: str

def read_number(text: ref[str]) -> Result[i64, ConfigError]:
    n = parse_int(text).map_err(lambda e: ConfigError("port", e)).try_()
    return Ok(n)

def describe(r: ref[Result[i64, ConfigError]]):
    match r:
        case Ok(v):
            print("port is", v)
        case Err(e):
            print("bad", e.key + ":", e.reason)

describe(read_number("8080"))
describe(read_number("eighty"))
```

Output:

```text
port is 8080
bad port: invalid integer: eighty
```

`parse_int` fails with a `str`, the function must fail with a `ConfigError`, and `map_err` builds one from
the message. After that, `try_()` has nothing to complain about.

`try_()` works on an `Option` as well, inside a function that returns an `Option`; see
[Option](ch06-02-option.md). Applied to anything else it is an error:

```text
def f() -> Option[i64]:
    x = 5
    return Some(x.try_())
```

The compiler says:

```text
main.seto: error: line 3: try_() works on Option and Result values, not on a i64
     3 |     return Some(x.try_())
       |     ^^^^^^^^^^^^^^^^^^^^^
```

## Error types of your own

The error does not have to be a string. A class lets the caller see exactly what happened, without parsing
a message:

```seto
class ParseError:
    line: i64
    msg: str

def parse_line(n: i64, s: ref[str]) -> Result[i64, ParseError]:
    r = parse_int(s)
    match r:
        case Ok(v):
            return Ok(v)
        case Err(m):
            return Err(ParseError(n, m.clone()))

def total(lines: ref[list[str]]) -> Result[i64, ParseError]:
    t = 0
    for i in range(len(lines)):
        match parse_line(i + 1, lines[i]):
            case Ok(v):
                t += v
            case Err(e):
                return Err(e)
    return Ok(t)

good = ["1", "2", "3"]
bad = ["1", "two", "3"]

match total(good):
    case Ok(t):
        print("total", t)
    case Err(e):
        print("line", e.line, e.msg)

match total(bad):
    case Ok(t):
        print("total", t)
    case Err(e):
        print("line", e.line, e.msg)
```

Output:

```text
total 6
line 2 invalid integer: two
```

Because `total` returns the whole `ParseError`, the caller can report the line number as a number. Inside a
loop, the example uses `match` and `return Err(e)` to pass the error up.

## Choosing between Option and Result

Imagine handling the returned value in the caller. If all you need to decide is whether a
value is present, `Option` gives you that decision. If the next step depends on why a call
failed, put that reason in a `Result`.

* Use **`Option`** when "no answer" is the whole story: a search that found nothing, a lookup of a key that
  is not there.
* Use **`Result`** when the caller will want to know *why*: parsing, reading files, talking to a network.
* Use **`panic`** (next page) for mistakes in the program itself, where there is nothing sensible for a
  caller to do.

## Check your understanding

Trace a successful value and an error through the example using `try_`. Mark the first
statement skipped when the operation returns an error.

## Summary

* `Result[T, E]` is `Ok(value)` or `Err(error)`; the error can be any type, often `str` or a class.
* Library functions that can fail, such as `parse_int`, return a `Result`.
* `match`, or methods such as `unwrap_or`, `map`, `map_err`, `and_then` and `or_else`, take a result apart.
* `try_()` unwraps an `Ok` and returns the `Err` from the enclosing function; the function must return a
  `Result` with the same error type, and `map_err` converts between error types.
* `unwrap` and `expect` stop the program on `Err`.
