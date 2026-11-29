# String Methods

The `str` type holds text. This page is a complete reference to it: what a string *is*, the operators
that work on strings, every built-in method, and the mistakes people make most often. Strings also
appear in the earlier chapters ([Strings](ch02-04-strings.md) introduces literals and
[Printing and Input](ch02-05-printing-and-input.md) covers `print` and f-strings); here we go through
everything in order.

## What a `str` is

A `str` is a sequence of **bytes**, usually the UTF-8 encoding of some text. It is:

* **Read-only.** You can build a new string from an old one, but you cannot change a string in place.
  There is no `s[0] = "x"`.
* **Owned.** A string lives on the heap and has exactly one owner. Passing one to a function moves it;
  `ref[str]` borrows it; `.clone()` copies it. [Chapter 3](ch03-00-ownership.md) explains why.
* **Counted in bytes.** `len` returns the number of bytes, and every index and slice position is a
  byte position.

For plain ASCII text, bytes and characters are the same thing, and everything below behaves the way you
would expect. Text with accents or other non-ASCII characters is stored correctly and printed correctly,
but the methods treat each byte separately. [Bytes, not characters](#bytes-not-characters) covers this.

## Literals and escapes

A string literal is written between double quotes or single quotes. The two forms are the same; pick
whichever avoids escaping:

```seto
print("it's easy")
print('say "hello"')
print("tab:\there")
print("two\nlines")
print("a backslash: \\ and a quote: \"")
print("a nul byte has length " + str(len("\0")))
```

Output:

```text
it's easy
say "hello"
tab:	here
two
lines
a backslash: \ and a quote: "
a nul byte has length 1
```

The escapes are `\n` (newline), `\t` (tab), `\r` (carriage return), `\0` (the zero byte), `\\`,
`\"` and `\'`. Any other escape is a compile error:

```text
print("bell: \a")
```

The compiler stops with:

```text
main.seto: error: line 1: bad escape Some('a')
     1 | print("bell: \a")
       | ^^^^^^^^^^^^^^^^^
```

## Operators

### Length, indexing and slicing

`len(s)` is the number of bytes. `s[i]` is the one-byte string at position `i`, counting from 0; a
negative index counts from the end, so `s[-1]` is the last byte. `s[a:b]` is the part from `a` up to
(not including) `b`. Either bound may be left out, and slice bounds that are too large are clamped to
the string instead of being an error:

```seto
s = "Hello, World"
print(len(s))
print(s[0])
print(s[-1])
print(s[0:5])
print(s[7:])
print(s[:5])
print(s[1:-1])
print(s[3:100])
print("[" + s[5:2] + "]")
```

Output:

```text
12
H
d
Hello
World
Hello
ello, Worl
lo, World
[]
```

A single index, unlike a slice, must be in range. An index outside the string stops the program:

```text
s = "abc"
print(s[3])
```

The program stops with exit status 1 and:

```text
seto: line 2: string index out of range
```

There is no step in a slice: `s[::2]` is a compile error.

### Joining and repeating

`+` joins two strings and `*` repeats a string a whole number of times, in either order. A repeat count
of zero or less gives the empty string. `+=` appends to a variable:

```seto
greeting = "Hello" + ", " + "World"
print(greeting)
print("ab" * 3)
print(3 * "xy")
print("[" + "ab" * 0 + "]")

line = ""
for i in range(5):
    line += str(i) + " "
print(line)
```

Output:

```text
Hello, World
ababab
xyxyxy
[]
0 1 2 3 4
```

Both sides of `+` must be strings. Seto never converts a number to text on its own, so use `str(n)` or an
f-string:

```text
count = 3
print("items: " + count)
```

The compiler stops with:

```text
main.seto: error: line 2: '+' needs both sides to have the same type, found str and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     2 | print("items: " + count)
       | ^^^^^^^^^^^^^^^^^^^^^^^^
```

### Comparing

`==` and `!=` compare the contents of two strings. The ordering operators `<`, `>`, `<=` and `>=` do **not**
work on strings (comparing text raises questions about alphabets and languages that a byte comparison
would answer badly). To put strings in order, use `sorted`, `.sort()`, `min` or `max` on a list of
strings, which compare byte by byte (see [List Methods](ch09-02-lists.md)):

```seto
print("abc" == "abc")
print("abc" != "abd")

words = ["pear", "apple", "fig"]
print(sorted(words))
print(min(words), max(words))
```

Output:

```text
true
true
['apple', 'fig', 'pear']
apple pear
```

```text
print("apple" < "pear")
```

The compiler stops with:

```text
main.seto: error: line 1: '<' does not work on str values
     1 | print("apple" < "pear")
       | ^^^^^^^^^^^^^^^^^^^^^^^
```

### Membership and iteration

`needle in s` is true when `needle` occurs anywhere inside `s`. A `for` loop over a string visits it one
byte at a time, each as a one-byte string:

```seto
s = "Hello, World"
print("World" in s)
print("world" in s)
print("" in s)

vowels = 0
for ch in s:
    if ch in "aeiouAEIOU":
        vowels += 1
print(vowels)
```

Output:

```text
true
false
true
3
```

### Converting to and from numbers

`str(x)` turns an integer, float, bool, list or tuple into text. Going the other way, [`parse_int` and
`parse_float`](ch09-04-math.md) read numbers from text and report failure as a `Result` instead of
stopping the program. `ord(s)` gives the byte value of a one-byte string, and `chr(n)` makes the one-byte
string with value `n`, for `n` from 0 to 255:

```seto
print(str(42) + "|" + str(-7) + "|" + str(3.5) + "|" + str(True))
print(str([1, 2, 3]))
print(ord("A"), ord("a"), ord("0"))
print(chr(72) + chr(105))
```

Output:

```text
42|-7|3.5|true
[1, 2, 3]
65 97 48
Hi
```

`ord` of anything but exactly one byte, and `chr` of a number outside 0..255, stop the program:

```text
print(chr(300))
```

The program stops with exit status 1 and:

```text
seto: chr() needs a value from 0 to 255
```

## The methods

Every method returns a **new** string (or a list, number or bool); the string it was called on is never
changed. Method calls borrow the string, so the original stays usable afterwards.

| Method | Result | What it does |
|---|---|---|
| `s.upper()` | `str` | ASCII letters to upper case |
| `s.lower()` | `str` | ASCII letters to lower case |
| `s.capitalize()` | `str` | first byte upper case, the rest lower case |
| `s.strip()` | `str` | remove white space at both ends |
| `s.lstrip()` | `str` | remove white space at the start |
| `s.rstrip()` | `str` | remove white space at the end |
| `s.startswith(p)` | `bool` | does `s` begin with `p`? |
| `s.endswith(p)` | `bool` | does `s` end with `p`? |
| `s.find(sub)` | `i64` | position of the first `sub`, or -1 |
| `s.rfind(sub)` | `i64` | position of the last `sub`, or -1 |
| `s.count(sub)` | `i64` | number of non-overlapping occurrences |
| `s.replace(old, new)` | `str` | replace every `old` with `new` |
| `s.split()` | `list[str]` | split on runs of white space |
| `s.split(sep)` | `list[str]` | split on every `sep` |
| `s.splitlines()` | `list[str]` | split into lines |
| `sep.join(parts)` | `str` | join a list of strings with `sep` between them |
| `s.isdigit()` `isalpha()` `isalnum()` `isspace()` `isupper()` `islower()` | `bool` | what kind of text is it? |
| `s.ljust(n)` `s.rjust(n)` | `str` | pad with spaces to width `n` |
| `s.zfill(n)` | `str` | pad with zeros on the left to width `n` |

White space means space, tab, newline, carriage return, vertical tab and form feed.

### Changing case

```seto
t = "Hello, World"
print(t.upper())
print(t.lower())
print("hello world".capitalize())
print("HELLO".capitalize())
print(t)
```

Output:

```text
HELLO, WORLD
hello, world
Hello world
Hello
Hello, World
```

The last line shows that `t` itself is unchanged. `capitalize` makes only the first byte upper case: it
does not capitalise each word.

### Trimming white space

`strip`, `lstrip` and `rstrip` take no arguments; they remove white space only, never other characters.
They are the usual way to clean up a line read from a file or the user:

```seto
s = "  Hello, World  \n"
print("[" + s.strip() + "]")
print("[" + s.lstrip() + "]")
print("[" + s.rstrip() + "]")
```

Output:

```text
[Hello, World]
[Hello, World  
]
[  Hello, World]
```

### Searching

`find` and `rfind` return a byte position, or **-1** when the text is not there. (There is no exception
and no `Option`: -1 is the "not found" answer, so check for it before using the position.) Searching for
the empty string finds it at position 0. `count` counts occurrences that do not overlap, and counting the
empty string gives `len(s) + 1`:

```seto
t = "banana"
print(t.find("an"), t.rfind("an"), t.find("zz"))
print(t.count("an"), t.count("a"), t.count("aa"))
print("aaa".count("aa"))
print(t.startswith("ban"), t.endswith("na"), t.startswith("nan"))

pos = t.find("nan")
if pos >= 0:
    print("found at " + str(pos) + ": " + t[pos:])
```

Output:

```text
1 3 -1
2 3 0
1
true true false
found at 2: nana
```

### Replacing

`replace(old, new)` replaces every non-overlapping occurrence, scanning from the left; the text that was
just inserted is not scanned again. Replacing with the empty string deletes. The text to replace must not
be empty:

```seto
print("Hello, World".replace("World", "There"))
print("a.b.c".replace(".", ""))
print("abab".replace("ab", "ba"))
print("x".replace("x", "yy"))
```

Output:

```text
Hello, There
abc
baba
yy
```

```text
print("abc".replace("", "-"))
```

The program stops with exit status 1 and:

```text
seto: replace: the text to replace is empty
```

### Splitting and joining

`split()` with no argument splits on runs of white space and drops empty pieces, which is what you want
for words. `split(sep)` splits at every occurrence of `sep` and keeps empty pieces, so the number of
pieces is always one more than the number of separators. The separator must not be empty.
`splitlines()` splits at `\n` and `\r\n` and gives no empty piece for a final line break.

`join` is called on the *separator* and takes a list of strings, the opposite of `split`:

```seto
print("  many   words here ".split())
print("a,b,c".split(","))
print("a,,b".split(","))
print(",a,".split(","))
print("abc".split(","))
print("".split(","))
print("l1\nl2\r\nl3\n".splitlines())
print("".splitlines())

parts = "key=value=more".split("=")
print(parts)
print("=".join(parts[1:]))
print(", ".join(["x", "y", "z"]))
print("-".join(["only"]))
```

Output:

```text
['many', 'words', 'here']
['a', 'b', 'c']
['a', '', 'b']
['', 'a', '']
['abc']
['']
['l1', 'l2', 'l3']
[]
['key', 'value', 'more']
value=more
x, y, z
only
```

`join` borrows the list, so the list is still usable afterwards. Joining an empty list gives the empty
string.

### Testing what a string contains

The six `is...` methods return `true` only for a **non-empty** string in which every byte qualifies
(`isupper` and `islower` need at least one letter of that case and none of the other case; digits and
punctuation are ignored):

```seto
print("123".isdigit(), "12a".isdigit(), "".isdigit())
print("abc".isalpha(), "a b".isalpha())
print("ab1".isalnum(), "a-1".isalnum())
print("  \t".isspace(), " x".isspace())
print("ABC".isupper(), "AbC".isupper(), "AB1".isupper())
print("abc".islower(), "ab1".islower(), "1".islower())
```

Output:

```text
true false false
true false
true false
true false
true false true
true true false
```

### Padding

`ljust(n)` pads on the right and `rjust(n)` pads on the left with spaces, to a total width of `n` bytes. A
string already at least `n` long is returned as it is. `zfill(n)` pads on the left with zeros, keeping a
leading `+` or `-` in front of the zeros. (For anything more elaborate, an f-string with a format spec such
as `{x:>8}` or `{x:05d}` is usually clearer.)

```seto
print("[" + "ab".ljust(5) + "]")
print("[" + "ab".rjust(5) + "]")
print("[" + "abcdef".ljust(3) + "]")
print("42".zfill(5), "-42".zfill(5), "+5".zfill(4), "12345".zfill(3))

rows = [["apple", "3"], ["fig", "12"], ["banana", "7"]]
for row in rows:
    print(row[0].ljust(8) + row[1].rjust(3))
```

Output:

```text
[ab   ]
[   ab]
[abcdef]
00042 -0042 +005 12345
apple     3
fig      12
banana    7
```

## Bytes, not characters

Because a string is a sequence of bytes, the text `é` (two bytes in UTF-8) has length 2, and the methods
that depend on letters know only ASCII:

```seto
word = "héllo"
print(len(word))
print(word.upper())
print("é".isalpha())
print(word[1:3])
print(word.find("l"))
```

Output:

```text
6
HéLLO
false
é
3
```

Slicing in the middle of a multi-byte character produces bytes that are not valid text on their own,
and printing them writes those raw bytes. If your data may contain non-ASCII text, slice at positions you
found with `find`, or at the boundaries of ASCII separators, rather than at arbitrary numbers.

## Strings and ownership

Methods borrow a string, but indexing a list of strings gives a *borrowed* element, and a borrowed string
cannot be moved out of its owner. Copy it with `.clone()` when you need your own:

```seto
names = ["ada", "grace"]
first = names[0].clone()
names[0] = "edsger"
print(first)
print(names)
```

Output:

```text
ada
['edsger', 'grace']
```

```text
names = ["ada", "grace"]
first = names[0]
print(first)
```

The compiler stops with:

```text
main.seto: error: line 2: cannot move a borrowed str value out of its owner; use .clone() to copy it
     2 | first = names[0]
       | ^^^^^^^^^^^^^^^^
```

Assigning a string to a second variable *moves* it, and the first variable can no longer be used:

```text
a = "text"
b = a
print(a)
```

The compiler stops with:

```text
main.seto: error: line 3: use of moved value 'a' (moved at line 2)
     3 | print(a)
       | ^^^^^^^^
```

Chapter 3 covers moves and borrows in detail; for strings, the practical rule is to pass `ref[str]` to
functions that only read, and `.clone()` to keep a copy.

## Summary

* A `str` is read-only, owned text, measured and indexed in bytes.
* `+`, `*`, `==`, `!=`, `in`, `len`, indexing and slicing work on strings; `<` and its relatives do not.
* There are 24 methods: case (`upper`, `lower`, `capitalize`), trimming (`strip`, `lstrip`, `rstrip`),
  searching (`startswith`, `endswith`, `find`, `rfind`, `count`), `replace`, `split`, `splitlines`, `join`,
  six `is...` tests, and padding (`ljust`, `rjust`, `zfill`).
* Searches report "not found" as -1; invalid arguments (an empty separator, a bad index, `chr(300)`) stop
  the program with a message.
* Use `str(x)` and f-strings to build text from numbers, and `parse_int` / `parse_float` to read numbers.
