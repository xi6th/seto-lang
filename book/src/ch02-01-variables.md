# Variables and Types

Imagine you're writing a program that keeps track of how many tickets are left for a show. It
starts with 12 tickets. When someone buys three, the program needs to remember that nine are
left so it can answer the next person who asks.

A **variable** is how your program keeps track of a value it will need again. You give it a name
that describes what it holds. In this example, `tickets_left` holds the current count. The number
`12` is the initial value, and `tickets_left` is the name the program uses to read or update that
count.

```seto
tickets_left = 12
print(tickets_left)

tickets_left = tickets_left - 3
print(tickets_left)
```

Output:

```text
12
9
```

## Reading and updating a variable

When Seto reaches `tickets_left = 12`, it creates the variable and gives it its first value. This
first assignment is called *initialization*. The next line reads that value and passes it to
`print`.

The update uses `tickets_left` on both sides of `=`. Read the right side first. Seto looks up the
current value, `12`, and subtracts `3`. Then it assigns the result, `9`, to the variable on the
left. When the last line reads `tickets_left`, it gets `9`. The update is called *reassignment*
because the variable already exists.

In a Seto program, `=` assigns a value. To ask whether two values are equal, use `==`.
For example, `tickets_left == 0` answers whether the show is sold out. You'll use that kind of
test in [conditions and loops](ch02-07-control-flow.md).

## Assign a value before reading it

The order of the lines matters. If you put `print(tickets_left)` above the first assignment, Seto
has no variable to read there:

```text
print(tickets_left)
tickets_left = 12
```

The compiler reports an unknown variable on the first line. To fix it, put the assignment
before the read. Later in this chapter you'll see how *scope* also determines where a read
can find a variable.

## Types

A **type** tells Seto how to treat a value. A ticket count is a whole number, so you can subtract
the number of tickets sold from it. A customer name is text, so you can join it with other text.
The compiler checks these uses before your program runs.

For `tickets_left`, Seto infers the whole-number type `i64` from the initial value `12`. That
type stays with the variable as its count changes. If you need text such as `"Sold out"`, give
that message its own variable. Keeping the count numeric lets you continue calculating with it.

Here are the types you'll use most often:

| Type | What it holds | Examples |
|---|---|---|
| `i64` (also written `int`) | a whole number | `0`, `42`, `-7`, `1_000_000` |
| `f64` (also written `float`) | a decimal number | `3.14`, `-0.5`, `2.0`, `1e9` |
| `bool` | a truth value | `True`, `False` |
| `str` | text | `"hello"`, `'it works'`, `""` |

There are more whole-number types (`i8`, `i16`, `i32`, `u8`, `u16`, `u32`, `u64`) that differ in size
and in whether they can be negative; the [next page](ch02-02-integers.md) covers them. And there are
**collection types** that hold several values, such as `list[i64]`, covered in [Lists and
Dictionaries](ch02-10-lists-and-dicts.md).

### The compiler infers types

You did not have to write any of those type names above. When you assign a value to a new variable, the
compiler looks at the value and **infers** the variable's type: `30` is a whole number, so `age` is an
`i64`; `9.99` is a decimal number, so `price` is an `f64`.

```seto
age = 30
price = 9.99
name = "Ada"
is_admin = False
scores = [90, 85, 77]

print(age, price, name, is_admin, scores)
```

```text
30 9.99 Ada false [90, 85, 77]
```

If you want to see what the compiler decided, ask it. The flag `--dump-types` writes the generated
assembly with a comment for every variable, and the lines starting `# types: global` are the variables of
your program (plus many lines for the standard library, which you can ignore):

```sh
setoc build types.seto --dump-types -o types.s
grep "# types: global" types.s
```

```text
# types: global age: i64
# types: global is_admin: bool
# types: global name: str
# types: global price: f64
# types: global scores: list[i64]
```

### Writing the type yourself

You may also state the type with a colon after the name. This is called an **annotation**:

```seto
age: i64 = 30
price: f64 = 9.99
name: str = "Ada"
is_admin: bool = False

print(age, price, name, is_admin)
```

```text
30 9.99 Ada false
```

The program means exactly what it did before, but now the type is written down for the reader, and the
compiler checks that the value agrees with it. Annotations are not needed when the value makes the type
obvious, but they are valuable in three situations.

**1. When you want a different type than the default.** A bare `200` is an `i64`. To get a one-byte
unsigned number, say so:

```seto
level: u8 = 200
print(level)
```

```text
200
```

**2. When the value alone cannot tell the type.** An empty list could hold anything, so you must say what it
will hold:

```text
items = []
```

The compiler says:

```text
main.seto: error: line 1: cannot tell what an empty list holds; write e.g. xs: list[int] = []
     1 | items = []
       | ^^^^^^^^^^
```

```seto
items: list[str] = []
items.append("first")
print(items)
```

```text
['first']
```

**3. To document intent.** `timeout_seconds: f64 = 2.5` tells a reader more than `timeout_seconds = 2.5`.

A declaration needs a value. There is no such thing as a variable that exists but holds nothing yet, which
is a deliberate choice: it means a variable can never be read before it has been given a real value.

```text
count: i64
```

The compiler says:

```text
main.seto: error: line 1: expected '=' (a declaration needs a value), found Newline
     1 | count: i64
       | ^^^^^^^^^^
```

### A variable keeps its type

The type is fixed when the variable is created. You may change the *value* as often as you like, but only
to another value of the *same type*:

```seto
count = 1
count = 2
count = count + 10
print(count)
```

```text
12
```

Trying to store a different kind of value is a compile error, and the message tells you both types:

```text
count = 1
count = "one"
```

The compiler says:

```text
main.seto: error: line 2: 'count' is i64, cannot assign str
     2 | count = "one"
       | ^^^^^^^^^^^^^
```

```text
price = 9.5
price = 10
```

The compiler says:

```text
main.seto: error: line 2: 'price' is f64, cannot assign i64
     2 | price = 10
       | ^^^^^^^^^^
```

The second one surprises many people: `10` is a whole number and `price` is a decimal number, so the
assignment is refused. Write `price = 10.0`. Seto never converts between types behind your back (a
rule that gets its own page, because it is central).

## Names

A variable name is made of letters, digits and underscores, and cannot start with a digit. Names are case
sensitive: `score`, `Score` and `SCORE` are three different variables. The language does not restrict
names beyond that, but a few conventions make programs easier to read:

- Use `lowercase_with_underscores` for variables and functions: `total_price`, `max_retries`.
- Use `CapitalizedWords` for classes, such as `BankAccount`.
- Use `ALL_CAPITALS` for values that you intend never to change: `MAX_USERS = 100`. Seto does not enforce
  this (there is no constant keyword), but your readers will understand it.
- Choose names that say what the value *means*, not what type it is: `retry_count` rather than `n2`.

```seto
my_var2 = 1
_hidden = 2
MAX_USERS = 100
print(my_var2 + _hidden + MAX_USERS)
```

```text
103
```

The words that the language itself uses (`if`, `for`, `def`, `class`, `return` and so on) cannot be used as
names, and a name cannot begin with a digit:

```text
2fast = 1
```

The compiler says:

```text
main.seto: error: line 1: expected end of line, found Ident("fast")
     1 | 2fast = 1
       | ^^^^^^^^^
```

## Changing a variable

Updating a variable based on its current value is so common that there are short forms. `x += 1` means
`x = x + 1`, and the same pattern works for the other arithmetic operators:

```seto
x = 10
x += 5     # 15
x -= 3     # 12
x *= 2     # 24
x //= 5    # 4  (whole-number division)
x %= 3     # 1  (the remainder)
print(x)
```

```text
1
```

The bit-operation versions `&=`, `|=`, `^=`, `<<=` and `>>=` exist too, and `+=` and `*=` work on
strings (joining and repeating) as well as on numbers:

```seto
message = "ab"
message += "cd"
message *= 2
print(message)
```

```text
abcdabcd
```

## Several variables at once

You can assign several variables in one statement. The right-hand side is evaluated completely before
anything is stored, which makes swapping two variables easy and safe:

```seto
low = 1
high = 99
low, high = high, low
print(low, high)

name, age, height = "Ada", 36, 1.65
print(name, age, height)
```

```text
99 1
Ada 36 1.65
```

The number of names on the left must match the number of values on the right. (This is called *tuple
unpacking*, and [Tuples and Unpacking](ch02-09-tuples.md) explains the idea fully.)

```text
a, b = 1, 2, 3
```

The compiler says:

```text
main.seto: error: line 1: cannot unpack 3 value(s) into 2 name(s)
     1 | a, b = 1, 2, 3
       | ^^^^^^^^^^^^^^
```

Chained assignment, `a = b = 0`, is not part of the language; write two statements.

## Scope: where a variable exists

Where in the program can a variable be used? That region is its **scope**. Seto's rules are simple and are
enforced by the compiler.

### Variables at the top of the file

A variable created at the top level of a file (outside any function) is a *global*: it exists from the
line where it is assigned until the end of the program, and functions can read it.

```seto
limit = 10

def check(n: i64) -> bool:
    return n < limit

print(check(3), check(30))
```

```text
true false
```

### Variables inside functions

A variable created inside a function is *local*: it exists only while that function runs, and is invisible
outside. Two functions can each have their own variable called `total` without interfering.

```text
def make_total(n: i64) -> i64:
    result = n * 2
    return result

print(make_total(4))
print(result)
```

The compiler says:

```text
main.seto: error: line 6: unknown variable 'result'
     6 | print(result)
       | ^^^^^^^^^^^^^
```

A function's parameters are local variables too. Assigning to a name inside a function, even one that is
also a global, creates a *new local variable* and leaves the global alone:

```seto
count = 0

def reset():
    count = 99
    print("inside:", count)

reset()
print("outside:", count)
```

```text
inside: 99
outside: 0
```

To assign to the global variable itself, say so with the `global` keyword at the top of the function. The
variable must already exist at the top level:

```seto
total = 0

def add(n: i64):
    global total
    total += n

add(5)
add(7)
print(total)
```

```text
12
```

Forgetting the `global` line is a classic mistake. `count += 1` means `count = count + 1`, which would create
a new local variable from the global's value and leave the global unchanged, so the compiler rejects it:

```text
def bump():
    count += 1
    print("inside:", count)
```

```text
main.seto: error: line 4: 'count' is a global variable, so this would make a new local 'count' from its value and leave the global unchanged; declare `global count` to assign the global, or use another name
     4 |     count += 1
       |     ^^^^^^^^^^
```

Add `global count` as the first line of the function to update the global, or choose another name for a
local.

Most of the time the better design is to avoid assigning globals from functions at all: give the function
the values it needs as parameters and let it return the result.

### Variables inside blocks

The body of an `if`, `while` or `for` is a *block*, and a variable that is **first created inside a block
exists only in that block**. The loop variable of a `for` is no exception:

```text
for i in range(3):
    last = i
print(last)
```

The compiler says:

```text
main.seto: error: line 3: unknown variable 'last'
     3 | print(last)
       | ^^^^^^^^^^^
```

The compiler is telling you that `last` does not exist after the loop. If you need a value after the
loop, create the variable *before* it and update it inside:

```seto
last = -1
for i in range(3):
    last = i
print(last)
```

```text
2
```

The same applies to `if` and `else`: create the variable first, then assign it in the branches.

```seto
temperature = 31
label = ""
if temperature > 30:
    label = "hot"
else:
    label = "mild"
print(label)
```

```text
hot
```

Variables that already exist can be freely assigned inside blocks, because they were created in an outer
scope. The rule only concerns *creating* a variable.

## Variables and copies

Giving a number to a second variable copies it: afterwards the two are independent.

```seto
a = 5
b = a
a = 6
print(a, b)
```

```text
6 5
```

Strings and lists are different. They can be large, so Seto does not silently duplicate them. Assigning
one to another variable **moves** it: the new variable takes over and the old one can no longer be used.

```text
name = "Ada"
other = name
print(name)
```

The compiler says:

```text
main.seto: error: line 3: use of moved value 'name' (moved at line 2)
     3 | print(name)
       | ^^^^^^^^^^^
```

If you do want two copies, ask for one with `.clone()`:

```seto
name = "Ada"
other = name.clone()
print(name, other)
```

```text
Ada Ada
```

This is the first glimpse of *ownership*, the idea that every string and list has exactly one owner at any
time. It is how Seto manages memory without a garbage collector and is the subject of the whole of
[Chapter 3](ch03-00-ownership.md). For now, remember: numbers and booleans are copied; strings and lists
are moved.

## Check your understanding

Extend the ticket example with a second sale. Store the size of that sale in a variable called
`tickets_sold` and subtract it from `tickets_left`. Predict the final count before you run the
program. Then try assigning `"Sold out"` to `tickets_left` and read the compiler's type error.
Keep the message in a separate variable to see how the count and the text can coexist.

## Summary

- The first assignment gives a variable its initial value. Later assignments can update that value.
- `name: type = value` states the type explicitly. It is required when the value cannot say (an empty list)
  or when you want a non-default type (`u8`).
- A variable always has a value, and keeps its type for life: only same-type values can be assigned.
- `+=`, `-=`, `*=`, `//=`, `%=` and friends update in place; `a, b = b, a` swaps.
- Globals are readable in functions; plain assignment to a global's name inside a function makes a new local,
  and `+=` on it is an error, unless you declare `global`.
- A variable first created in a block (`if`, `while`, `for`) exists only inside that block.
- Numbers are copied on assignment; strings and lists are moved.

Next, the whole-number types in detail: [Integer Types](ch02-02-integers.md).
