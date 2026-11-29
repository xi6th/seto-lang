# Files and the Console

A program talks to the outside world in a few ways: it prints text, reads lines typed by the user (or piped
in from another program), reads and writes whole files, looks at its command-line arguments and its
environment, and ends with an exit status. This page covers the built-in functions for all of them except
the exit status, which is on [The Process, Time and Random Numbers](ch09-07-process-and-time.md).

| Function | Result | What it does |
|---|---|---|
| `print(...)` | nothing | write values to standard output |
| `input(prompt)` | `str` | print a prompt and read one line; stops the program at end of input |
| `read_line()` | `Option[str]` | read one line from standard input, `Nothing` at end of input |
| `read_file(path)` | `Result[str, str]` | the whole contents of a file |
| `write_file(path, text)` | `Result[i64, str]` | create or replace a file; the number of bytes written |
| `args()` | `list[str]` | the command-line arguments |
| `env_var(name)` | `Option[str]` | the value of an environment variable |

None of these needs an `import`.

## Writing to the console

`print` writes its arguments to standard output separated by single spaces and ends the line. Integers,
floats, bools, strings, lists, tuples and objects with a `__str__` method can all be printed. Two keyword
arguments control the layout: `sep` is the text between arguments, and `end` is the text at the end
(default a newline):

```seto
print("a", 1, 2.5, True)
print("a", "b", "c", sep="-")
print("loading", end="")
print("...", end="")
print(" done")
print(1, 2, 3, sep=", ", end="!\n")
print()
print([1, 2, 3], (1, "x"))
```

Output:

```text
a 1 2.5 true
a-b-c
loading... done
1, 2, 3!

[1, 2, 3] (1, 'x')
```

With no arguments, `print()` writes just a newline. An f-string builds a line from several values; the
format specs are described under [Printing numbers](ch09-04-math.md#printing-numbers). Output from
`print` is written straight away: it is not held back in a buffer you have to flush.

There is no separate function for standard error. The only text a program writes there is the message
of a `panic` or a run-time error such as an integer overflow, and that always ends the program (see
[Panics and Exit Codes](ch06-04-panic-and-exit.md)).

## Reading lines

`read_line()` reads the next line from standard input and returns it **without** its line ending, as
`Some(line)`. When the input is exhausted it returns `Nothing`, and it keeps returning `Nothing` if you call
it again. A final line that has no newline is still returned. A line ending in `\r\n` loses both characters, so
files written on other systems read the same way (one `\r` before the `\n` is removed, not two).

The standard pattern is a loop that stops on `Nothing`:

```seto
count = 0
total = 0
while True:
    match read_line():
        case Some(line):
            match parse_int(line):
                case Ok(n):
                    total += n
                    count += 1
                case Err(message):
                    print("skipping: " + message)
        case None:
            break
print(str(count) + " numbers, total " + str(total))
```

Output:

```text
0 numbers, total 0
```

When this program runs inside the book there is no input, so it reports zero numbers. Run it as a command
with some lines piped in and it does its job:

```sh
$ printf '10\n20\nx\n30\n' | seto sum.seto
skipping: invalid integer: x
3 numbers, total 60
```

`input(prompt)` prints the prompt (without a newline), then reads a line the same way. It returns a plain
`str`, because it is meant for interactive programs where a missing answer is a mistake: at the end of input
it stops the program with `panic: input: end of input`. Use `read_line()` whenever the input might run out.

```text
name = input("Your name? ")
print("Hello, " + name + "!")
```

```sh
$ printf 'Ada\n' | seto greet.seto
Your name? Hello, Ada!
$ seto greet.seto < /dev/null
Your name? seto: panic: input: end of input
```

A user typing at a terminal sees their own typing echoed after the prompt; with piped input the prompt and
the answer are not separated by a newline.

## Whole files

`read_file(path)` returns the entire contents of a file as a `str`. `write_file(path, text)` creates the file
or **replaces** an existing one, and returns how many bytes it wrote. Both return a `Result`, with a message
from the operating system when something goes wrong, so failure is a value you can handle:

```seto
path = "/tmp/seto_book_notes.txt"

match write_file(path, "first line\nsecond line\n"):
    case Ok(n):
        print("wrote " + str(n) + " bytes")
    case Err(message):
        print(message)

match read_file(path):
    case Ok(text):
        print(len(text))
        for line in text.splitlines():
            print("> " + line)
    case Err(message):
        print(message)
```

Output:

```text
wrote 23 bytes
23
> first line
> second line
```

A file that cannot be opened gives an `Err` that names the file and the reason:

```seto
print(read_file("/nonexistent/notes.txt"))
print(write_file("/nonexistent/notes.txt", "x"))
```

Output:

```text
Result[str, str].Err('cannot open /nonexistent/notes.txt: No such file or directory')
Result[i64, str].Err('cannot write /nonexistent/notes.txt: No such file or directory')
```

Some things to know:

* The whole file is read into memory in one go. That is the right tool for configuration files, source
  files and data of moderate size. There is no function to read part of a file or to append to one.
* A string can hold any bytes, including zero bytes, so binary data round-trips unchanged.
* `write_file` replaces the old contents completely: writing a shorter text leaves no leftovers.
* Reading an empty file gives the empty string.

```seto
path = "/tmp/seto_book_replace.txt"
write_file(path, "a long first version of the text")
write_file(path, "short")
print(read_file(path).unwrap())
write_file(path, "")
print(len(read_file(path).unwrap()))
```

Output:

```text
short
0
```

(Calling `write_file` and ignoring its result, as above, is allowed; do check the result when losing the
write would matter.)

### Reading a file line by line

Combine `read_file` with `splitlines()` (or `split("\n")`). A small program that counts the lines and the
words of a file:

```seto
path = "/tmp/seto_book_words.txt"
write_file(path, "the quick brown fox\njumps over\n\nthe lazy dog\n")

match read_file(path):
    case Ok(text):
        lines = text.splitlines()
        words = 0
        for line in lines:
            words += len(line.split())
        print(str(len(lines)) + " lines, " + str(words) + " words")
    case Err(message):
        print("cannot read " + path + ": " + message)
```

Output:

```text
4 lines, 9 words
```

## Command-line arguments

`args()` returns the arguments the program was started with, as a list of strings. The program's own name
is **not** included, so an empty list means "no arguments":

```seto
a = args()
print(len(a))
for x in a:
    print("arg: " + x)
```

Output:

```text
0
```

Run as a command, with arguments after the file name:

```sh
$ seto show_args.seto one "two words" 3
3
arg: one
arg: two words
arg: 3
```

All arguments are strings. Convert numbers yourself with `parse_int` or `parse_float`, and decide what to do
with a bad one. A typical shape is to check the count first:

```seto
def greet(name: ref[str], times: ref[str]):
    match parse_int(times):
        case Ok(n):
            for i in range(n):
                print("Hello, " + name + "!")
        case Err(message):
            print(message)

a = args()
if len(a) == 2:
    greet(a[0], a[1])
else:
    print("usage: greet NAME TIMES")
```

Output:

```text
usage: greet NAME TIMES
```

```sh
$ seto greet.seto Ada 2
Hello, Ada!
Hello, Ada!
$ seto greet.seto Ada two
invalid integer: two
$ seto greet.seto
usage: greet NAME TIMES
```

## Environment variables

`env_var(name)` returns `Some(value)` when the variable is set and `Nothing` when it is not. The name must
match exactly, including case; a variable that is set but empty gives `Some("")`:

```seto
match env_var("HOME"):
    case Some(home):
        print("home is set, " + str(len(home)) + " bytes")
    case None:
        print("no HOME")

print(env_var("SETO_SURELY_UNSET_VARIABLE"))
print(env_var("SETO_SURELY_UNSET_VARIABLE").unwrap_or("default"))
```

Output:

```text
home is set, 11 bytes
Option[str].Nothing
default
```

There is no function to *set* a variable or to list all of them. The common patterns are reading a setting
with a default, or letting an environment variable choose a mode:

```seto
level = env_var("LOG_LEVEL").unwrap_or("info")
print("log level: " + level)
```

Output:

```text
log level: info
```

## Summary

* `print(..., sep=..., end=...)` writes to standard output; there is no standard-error function.
* `read_line()` returns `Some(line)` or `Nothing` at the end of input; `input(prompt)` is the same but stops
  the program at the end of input.
* `read_file` and `write_file` move whole files and return a `Result` carrying the system's message on
  failure; `write_file` replaces its target.
* `args()` is a list of strings without the program name; `env_var(name)` is an `Option`.
