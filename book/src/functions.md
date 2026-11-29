# Functions and Closures

Functions have typed parameters, default values and keyword arguments, and control flow is `if`/`elif`/`else`,
`while`, and `for` over `range`, lists and strings, with `break` and `continue`.

```seto
def greet(name: str, punctuation: str = "!") -> str:
    return "Hello, " + name + punctuation

def fib(n: i64) -> i64:
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print(greet("Ada"))
print(greet(punctuation="?", name="Grace"))

for i in range(10):
    print(f"fib({i}) = {fib(i)}")

n = 27
while n != 1:
    if n % 2 == 0:
        n //= 2
    else:
        n = 3 * n + 1
print("reached 1")
```

## Functions as values and closures

A function can be passed, stored and returned. Its type is `Callable[[Args], Ret]`
(`Callable[[], None]` for no result). A `lambda` is an expression whose types come from
context, and a nested `def` is a closure over the enclosing function.

```seto
def double(x: i64) -> i64:
    return x * 2

def apply(f: Callable[[i64], i64], x: i64) -> i64:
    return f(x)

def make_adder(n: i64) -> Callable[[i64], i64]:
    return lambda x: x + n            # n is copied into the closure

def make_counter() -> Callable[[], i64]:
    count = 0
    def next() -> i64:
        nonlocal count                # the closure's own copy of count
        count += 1
        return count
    return next

print(apply(double, 4))
print(apply(lambda x: x * x, 7))
add5 = make_adder(5)
print(add5(10))
c = make_counter()
print(c())
print(c())
print(Some(4).map(lambda x: x * 10))
```

A closure is a single-owner heap object. Numbers and bools are copied in, heap values
(strings, lists, classes) are moved in, and a borrowed variable cannot be captured by value.
When a lambda is passed straight to a `ref[Callable[...]]` parameter, it borrows what it
uses instead, so the caller keeps the data. Assigning to a captured name needs `nonlocal`.
Generic helpers such as `map_list[T, U]` infer `U` from the lambda body, and `Option` and
`Result` have `map`, `and_then`, `unwrap_or_else`, `map_err` and `or_else`.
