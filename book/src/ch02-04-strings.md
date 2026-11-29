# Strings

Picture a program reading a name from a file. The whole name is useful as text, but an index
into it identifies a byte. This distinction starts to matter as soon as the name contains a
letter encoded in more than one byte.

A **string** is a piece of text, and its type is `str`. Programs are full of text: names, messages, file
contents, the words a user types. This page covers writing strings, taking them apart, putting them
together, and how Seto treats them in memory, which is a little different from numbers.

## String literals

A string literal is text between quotes. Double quotes and single quotes are interchangeable, which is
handy when the text itself contains one of them:

```seto
greeting = "Hello, world"
other = 'Single quotes work too'
quote = 'She said "hi"'
apostrophe = "it's fine"

print(greeting)
print(other)
print(quote)
print(apostrophe)
```

```text
Hello, world
Single quotes work too
She said "hi"
it's fine
```

The empty string `""` has no characters and is a perfectly good string.

### Escape sequences

Some characters are awkward to type directly: a newline, a tab, a quote inside the same kind of quote. A
backslash inside a string starts an *escape sequence*:

| Escape | Meaning |
|---|---|
| `\n` | newline |
| `\t` | tab |
| `\r` | carriage return |
| `\0` | the zero byte |
| `\\` | a backslash |
| `\"` | a double quote |
| `\'` | a single quote |

```seto
print("first line\nsecond line")
print("name:\tAda")
print("a backslash: \\ and quotes: \" and \'")
print("length of \"\\n\" is", len("\n"))
```

```text
first line
second line
name:	Ada
a backslash: \ and quotes: " and '
length of "\n" is 1
```

Any other escape is an error, reported with the character that it did not understand:

```text
print("bell: \a")
```

The compiler says:

```text
main.seto: error: line 1: bad escape Some('a')
     1 | print("bell: \a")
       | ^^^^^^^^^^^^^^^^^
```

Seto strings do not span lines and have no triple-quoted form. To build text over several source lines,
put the pieces in parentheses and join them with `+`, or use `\n` inside one literal:

```seto
message = ("First line\n"
           + "second line\n"
           + "third line")
print(message)
```

```text
First line
second line
third line
```

You can type non-English letters and symbols directly in a string, since source files are UTF-8. How those
characters count is explained [below](#strings-are-bytes).

## Length, indexing and slicing

`len(s)` is the number of **bytes** in the string (for plain English text, the number of characters). An
index in square brackets picks out one character, counting from `0`:

```seto
word = "seto"
print(len(word))
print(word[0], word[1], word[3])
print(word[-1], word[-4])
```

```text
4
s e o
o s
```

A negative index counts from the end: `word[-1]` is the last character. The result of indexing is itself a
one-character `str`.

Asking for a position that does not exist stops the program with a message that names the line:

```text
word = "seto"
print(word[10])
```

Running it stops with this message:

```text
seto: line 2: string index out of range
```

A **slice** `s[start:stop]` gives the part from `start` up to, but not including, `stop`. Either end may be
left out, and negative positions count from the end. Slices never fail: positions beyond the ends are
clamped, and an empty range gives the empty string.

```seto
s = "abcdef"
print(s[2:4])      # cd
print(s[:3])       # abc
print(s[3:])       # def
print(s[-2:])      # ef
print(s[:-2])      # abcd
print(s[2:100])    # cdef: stop is clamped
print(s[4:2] == "")
```

```text
cd
abc
def
ef
abcd
cdef
true
```

(A third "step" value, as in `s[::2]`, is not supported.)

### Strings cannot be changed in place

You can read a character but not assign to one. To "change" a string you build a new one:

```text
word = "seto"
word[0] = "S"
```

The compiler says:

```text
main.seto: error: line 2: only list items can be assigned to; str values are read-only
     2 | word[0] = "S"
       | ^^^^^^^^^^^^^
```

```seto
word = "seto"
word = word[0].upper() + word[1:]
print(word)
```

```text
Seto
```

(The `upper` method used here is introduced below.)

## Joining and repeating

`+` joins two strings. `*` repeats a string a number of times (zero or negative gives the empty
string). `+=` and `*=` update a variable:

```seto
first = "Ada"
last = "Lovelace"
full = first + " " + last
print(full)
print(first, last)     # joining only reads them, so they are still usable

print("ha" * 3)
print("-" * 20)

line = "ab"
line += "cd"
line *= 2
print(line)
```

```text
Ada Lovelace
Ada Lovelace
hahaha
--------------------
abcdabcd
```

Only strings can be joined to strings. Gluing a number onto text is an error:

```text
count = 3
print("count: " + count)
```

The compiler says:

```text
main.seto: error: line 2: '+' needs both sides to have the same type, found str and i64 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))
     2 | print("count: " + count)
       | ^^^^^^^^^^^^^^^^^^^^^^^^
```

Convert the number to text with `str(...)`:

```seto
count = 3
ratio = 0.25
print("count: " + str(count))
print("ratio: " + str(ratio))
print("ready: " + str(True))
```

```text
count: 3
ratio: 0.25
ready: true
```

`str` works on any number or boolean and gives the same text `print` would show. For anything beyond
simple joining, **f-strings** are clearer. A string prefixed with `f` evaluates the expressions in its
braces and inserts them:

```seto
name = "Ada"
age = 36
print(f"{name} is {age} years old")
print(f"next year: {age + 1}")
print(f"{name.upper()} has {len(name)} letters")
```

```text
Ada is 36 years old
next year: 37
ADA has 3 letters
```

F-strings can also control width, alignment and number formatting; [Printing and
Input](ch02-05-printing-and-input.md) shows how.

### Building a string in a loop

Repeated `+=` is the simple way to build a result piece by piece:

```seto
digits = ""
for i in range(5):
    digits += str(i) + ","
print(digits)

reversed_word = ""
word = "stressed"
i = len(word) - 1
while i >= 0:
    reversed_word += word[i]
    i -= 1
print(reversed_word)
```

```text
0,1,2,3,4,
desserts
```

For joining a list of strings with a separator, the `join` method is neater:

```seto
parts = ["red", "green", "blue"]
print(", ".join(parts))
print("".join(parts))
```

```text
red, green, blue
redgreenblue
```

## Looking inside a string

The `in` operator asks whether one string appears inside another, and `==` and `!=` compare whole
strings:

```seto
sentence = "the quick brown fox"
print("quick" in sentence)
print("slow" in sentence)
print("slow" not in sentence)

print("abc" == "abc", "abc" != "abd")
print("abc" == "ABC")
```

```text
true
false
true
true true
false
```

Equality is exact: it is case sensitive and compares every byte. Strings do not support `<` and `>`;
the compiler says so:

```text
print("apple" < "banana")
```

The compiler says:

```text
main.seto: error: line 1: '<' does not work on str values
     1 | print("apple" < "banana")
       | ^^^^^^^^^^^^^^^^^^^^^^^^^
```

To put strings in alphabetical order, sort a list of them with its `sort` method (it orders by byte value):

```seto
fruits = ["pear", "apple", "fig"]
fruits.sort()
print(fruits)
```

```text
['apple', 'fig', 'pear']
```

You can walk through a string with `for`; each step gives one character:

```seto
vowels = 0
for letter in "education":
    if letter in "aeiou":
        vowels += 1
print(vowels)
```

```text
5
```

## String methods

A **method** is a function attached to a value, called with a dot: `text.upper()`. Strings have many.
Here are the ones used most; [String Methods](ch09-01-strings.md) lists them all with details.

```seto
s = "Hello, World"
print(s.upper())                  # HELLO, WORLD
print(s.lower())                  # hello, world
print(s.replace("World", "Seto")) # Hello, Seto
print(s.find("World"))            # 7
print(s.find("xyz"))              # -1 when not found
print(s.count("l"))               # 3
print(s.startswith("Hello"), s.endswith("d"))
print("  padded  ".strip() + "|")
print("a b  c".split())
print("a,b,,c".split(","))
```

```text
HELLO, WORLD
hello, world
Hello, Seto
7
-1
3
true true
padded|
['a', 'b', 'c']
['a', 'b', '', 'c']
```

| Method | Result |
|---|---|
| `s.upper()`, `s.lower()`, `s.capitalize()` | a new string with the case changed |
| `s.strip()`, `s.lstrip()`, `s.rstrip()` | a new string without surrounding white space |
| `s.find(t)`, `s.rfind(t)`, `s.count(t)` | position of the first or last match (`-1` if none); how many matches |
| `s.startswith(t)`, `s.endswith(t)` | `True` or `False` |
| `s.replace(a, b)` | every `a` replaced by `b` |
| `s.split()`, `s.split(sep)`, `s.splitlines()` | a list of pieces |
| `sep.join(list)` | the list's strings joined with `sep` between them |
| `s.isdigit()`, `s.isalpha()`, `s.isalnum()`, `s.isspace()`, `s.isupper()`, `s.islower()` | a `bool` about the whole string |
| `s.ljust(n)`, `s.rjust(n)`, `s.zfill(n)` | padded to width `n` |

Methods never change the string they are called on (strings cannot change); they return a new one.

## Strings are bytes

Seto strings hold text encoded as UTF-8, and **`len`, indexing and slicing work on bytes**, not on
"letters". For English text a byte is a letter, so everything above behaves intuitively. For other
alphabets a single visible character can take two, three or four bytes:

```seto
plain = "hello"
accented = "héllo"
print(len(plain), len(accented))

for part in accented:
    print(len(part), end=" ")
print()
```

```text
5 6
1 1 1 1 1 1 
```

`é` is two bytes, so `héllo` has length 6, and walking over it with `for` visits six one-byte pieces.
Printing the whole string always shows it correctly, and joining, comparing and searching work fine, since
they compare bytes. What you must not do is cut through the middle of a multi-byte character with an
index or slice. Also, `upper`, `lower` and the `is...` tests understand only plain ASCII letters.

Single bytes can be converted to and from numbers with `ord` and `chr`:

```seto
print(ord("A"), ord("a"))
print(chr(72) + chr(105))
print(ord("a") - ord("A"))
```

```text
65 97
Hi
32
```

`ord` needs a string of exactly one byte and stops the program otherwise.

## Strings and ownership

When a function only needs to read a name, a read-only borrow lets you keep using the same
string in the caller. If the function needs to keep the name in an object, think about which
part of the program should own it after the call.

Strings are the first values in this book that can be *large*, and Seto does not copy them behind your
back. Instead every string has exactly **one owner**: one variable that is responsible for it. Assigning a
string to another variable, or passing it to a function, **moves** it. The old name can no longer be used:

```text
a = "abc"
b = a
print(a)
```

The compiler says:

```text
main.seto: error: line 3: use of moved value 'a' (moved at line 2)
     3 | print(a)
       | ^^^^^^^^
```

If you want two independent strings, copy explicitly with `.clone()`:

```seto
a = "abc"
b = a.clone()
b += "def"
print(a, b)
```

```text
abc abcdef
```

Functions that only need to *look at* a string should borrow it. A parameter of type `ref[str]` promises
not to keep or change the string, and the caller keeps ownership:

```seto
def shout(text: ref[str]) -> str:
    return text.upper() + "!"

word = "hey"
print(shout(word))
print(shout(word))
print(word)
```

```text
HEY!
HEY!
hey
```

Had the parameter been plain `str`, the first call would have *moved* `word` into the function, and the
second call (and the final `print`) would be errors. String literals can be passed anywhere without
trouble, as in `shout("hi")`. The [next chapter](ch03-00-ownership.md) is devoted to this idea; the short
version is that it lets Seto free memory automatically at exactly the right moment, with no garbage
collector and no manual `free`.

## Reading text into numbers

Text from files and users arrives as strings. To get numbers out of it, use `int(...)` and `float(...)`,
or the safer `parse_int` and `parse_float` that return a `Result` ([Integer
Types](ch02-02-integers.md) shows both):

```seto
a = int("40")
b = float("2.5")
print(a + 2, b * 2.0)
```

```text
42 5.0
```

## Check your understanding

Use the slicing examples to extract a prefix of an ASCII string. Repeat with a non-ASCII
string and compare what the byte length tells you about where character boundaries fall.

## Summary

- A `str` is text in single or double quotes; escapes are `\n \t \r \0 \\ \" \'`. There is no
  triple-quoted or multi-line literal.
- `len`, indexing (`s[i]`, negative from the end) and slicing (`s[a:b]`) work on bytes; indexing out of range
  stops the program, slicing is clamped.
- Strings are immutable. `+`, `*`, `+=` and `join` build new strings; `str(x)` turns numbers and booleans
  into text, and f-strings insert values.
- `==`, `!=` and `in` work on strings; `<` and `>` do not (sort a list instead).
- Methods like `upper`, `strip`, `split`, `replace`, `find` return new values; non-ASCII text counts in
  bytes.
- A string has one owner: assigning or passing it by value moves it; use `.clone()` to copy and `ref[str]`
  to borrow.

Next: showing values and reading input. [Printing and Input](ch02-05-printing-and-input.md).
