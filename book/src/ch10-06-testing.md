# Testing

Testing in Seto is deliberately plain. A **test is a program**. It lives in the `tests/` directory of a
package, it imports the code under test like any other user of the package, and it passes if it exits with
status 0. `seto test` compiles and runs every such program and reports which passed. The two built-in
helpers, `assert` and `assert_eq`, are just ways to end the program with a clear message when a check fails.

## A first test

Create a library package and give it some functions:

```sh
$ seto new calc --lib
     Created library package `calc`
```

```text
# calc/src/lib.seto
def add(a: i64, b: i64) -> i64:
    return a + b

def divide(a: i64, b: i64) -> Option[i64]:
    if b == 0:
        return None
    return Some(a // b)
```

Tests go in `tests/`, one program per file. Replace the sample test with two of our own:

```text
# calc/tests/add.seto
from calc import add

assert_eq(add(2, 3), 5)
assert_eq(add(-1, 1), 0)
```

```text
# calc/tests/divide.seto
from calc import divide

assert_eq(divide(10, 2).unwrap(), 5)
assert(divide(1, 0).is_none())
```

Run them:

```sh
$ seto test
test tests/add.seto ... ok
test tests/divide.seto ... ok

test result: ok. 2 passed; 0 failed
```

Each test is built against the package's library, which is why `from calc import add` works: the library is
imported by the package's own name. `seto test` exits with status 0 when all tests pass and 1 when any fail,
so it plugs directly into scripts and automated builds.

`seto test` runs the tests in parallel, one per CPU core. Each test is compiled and run on its own, its
output is captured, and the lines appear in test order, so the report is the same whatever the number of cores.
A test gets an empty standard input. Use `seto test -j1` (or `SETO_JOBS=1`) to run one test at a time, which
you need if two tests write to the same file.

If there is no `tests` directory, or it is empty, `seto test` says so:

```text
no tests found (put programs in tests/*.seto)
```

## `assert` and `assert_eq`

`assert(condition)` stops the program with `assertion failed` if the condition is false.
`assert_eq(a, b)` compares two values of the same type and, if they differ, stops with both values shown.
It works for any type that can be compared with `==` and printed: numbers, strings, lists, and so on.

```seto
assert(1 + 1 == 2)
assert_eq(2 * 3, 6)
assert_eq("seto".upper(), "SETO")
assert_eq([3, 1, 2].copy(), [3, 1, 2])
assert_eq(parse_int("42").unwrap(), 42)
print("every check passed")
```

Output:

```text
every check passed
```

When a check fails, the message goes to standard error and the exit status is 1:

```text
assert_eq(2 + 2, 5)
```

The program stops with exit status 1 and:

```text
seto: panic: assertion failed: left != right
  left: 4
 right: 5
```

```text
assert(2 + 2 == 5)
```

The program stops with exit status 1 and:

```text
seto: panic: assertion failed
```

`assert_eq` is the better choice when you compare values, because the failure shows what the values were.
Use `assert` for conditions: `assert(x > 0)`, `assert(items.pop().is_none())`.

## When a test fails

`seto test` shows the failing test's message, marks it `FAILED`, runs the rest, and lists the failures at
the end:

```sh
$ seto test
test tests/add.seto ... ok
seto: panic: assertion failed: left != right
  left: 4
 right: 5
test tests/broken.seto ... FAILED (exit status 1)
test tests/divide.seto ... ok

test result: FAILED. 2 passed; 1 failed
failures:
    tests/broken.seto
$ echo $?
1
```

A plain `assert` gives a shorter message:

```sh
$ seto test broken
seto: panic: assertion failed
test tests/broken.seto ... FAILED (exit status 1)

test result: FAILED. 0 passed; 1 failed
failures:
    tests/broken.seto
```

A test that does not compile fails too, with the compiler's error first:

```sh
$ seto test typo
/home/me/demo/calc/tests/typo.seto: error: line 2: add expects i64, got str
     2 | print(add(1, "x"))
       | ^^^^^^^^^^^^^^^^^^
test tests/typo.seto ... FAILED (does not compile)

test result: FAILED. 0 passed; 1 failed
failures:
    tests/typo.seto
```

## Choosing which tests run

An argument to `seto test` is a **filter**: only the files whose name contains it are run.

```sh
$ seto test add
test tests/add.seto ... ok

test result: ok. 1 passed; 0 failed
```

## What counts as a pass

The rule is simply **exit status 0**. Anything the test prints is shown, passing or not, so a test can
print as it goes; it only fails if it ends with a non-zero status. These all fail a test:

* a failed `assert` or `assert_eq`;
* any `panic`, integer overflow, division by zero, out-of-range index and the like;
* `exit(1)` (or any non-zero code) called by the test itself.

That last one is how you write a check by hand, for example in the sample test that `seto new --lib`
creates:

```text
from geometry import add

if add(2, 3) != 5:
    print("add(2, 3) should be 5")
    exit(1)
```

## Testing a package's own program

A test imports the package's **library** (`src/lib.seto` and its submodules) by the package name. The program
in `src/main.seto` is the entry point, not part of that library. If you want to test logic that lives in a
program, move it into the library and have `main.seto` call it; this also makes it reusable.

## Dev-dependencies

Packages used only by tests are declared under `[dev-dependencies]`, so people who use your package do
not have to build them. Tests can import them like any dependency:

```sh
$ seto add utils@1 --dev
      Adding utils 1 to dev-dependencies
$ cat tests/uses_utils.seto
import utils

if utils.triple(2) != 6:
    exit(1)
$ seto test
test tests/uses_utils.seto ... ok

test result: ok. 1 passed; 0 failed
```

## Where the files go

Each test is compiled to `target/test/<name>` and run from there:

```sh
$ ls tests
add.seto  divide.seto
$ ls target
debug  test
$ ls target/test
add  broken  divide
```

## Testing a single file without a package

You do not need a package to check a program. A single file can contain its own checks, and running it is
the test:

```seto
def is_palindrome(s: ref[str]) -> bool:
    n = len(s)
    for i in range(n // 2):
        if s[i] != s[n - 1 - i]:
            return False
    return True

assert(is_palindrome("level"))
assert(is_palindrome(""))
assert(not is_palindrome("seto"))
assert_eq(is_palindrome("abba"), True)
print("all palindrome checks passed")
```

Output:

```text
all palindrome checks passed
```

Because the checks stop the program on failure, `seto file.seto && echo ok` in a shell script is a complete
test run.

## Leak checking

A program can be run with the allocator's leak check turned on (`SETO_DEBUG_LEAKS=1`, see
[Build Options](ch10-07-build-options.md)), which reports any heap value it failed to free. Seto's ownership
rules make leaks rare, but the check is cheap, so it is a good habit for your tests:
`SETO_DEBUG_LEAKS=1 target/test/add` prints nothing when all is well.

## Summary

* A test is a program in `tests/` that exits with status 0 when it passes; `seto test` runs them all and
  `seto test NAME` runs those whose file name contains `NAME`.
* Tests import the package's library by name and can use `[dev-dependencies]`.
* `assert(cond)` and `assert_eq(a, b)` stop the program with a message when a check fails; `assert_eq`
  shows both values.
* Failures are listed at the end and make `seto test` exit with status 1; compile errors in a test count
  as failures.
