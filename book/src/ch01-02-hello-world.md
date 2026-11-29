# Hello, World!

Type the greeting yourself and make it say something you would actually say. When you run the
file, your text gives you a quick way to tell that the command found the file you just saved.

With Seto installed, it is time to write a program. The tradition is to start by printing a greeting, and
there is a good reason: it exercises the whole toolchain (writing, compiling, running) with the least
possible code.

## Writing the program

Make a folder for your experiments and create a file in it called `hello.seto`:

```sh
mkdir seto-projects
cd seto-projects
```

Open `hello.seto` in your editor and type this single line:

```seto
print("Hello, world!")
```

```text
Hello, world!
```

Seto source files are plain text and end in `.seto`. The file name has no special meaning to the language;
it is just how `seto` and your editor recognise a Seto program.

## Running it

Open a terminal in the same folder and type:

```sh
seto hello.seto
```

```text
Hello, world!
```

That is a complete Seto program, compiled and run. It took one command, and the compile took a few
milliseconds. You will use `seto file.seto` constantly: it compiles the file to a temporary executable,
runs it, passes along any extra words on the command line, and hands you the program's exit status.

## The anatomy of the program

The one line of the program does a surprising amount of work, so it is worth taking apart.

- **`print`** is a *built-in function*: a named piece of code that comes with the language. You use a
  function by writing its name followed by parentheses, with the values you give it between them. Those
  values are called *arguments*.
- **`"Hello, world!"`** is a *string literal*: text between double quotes. Single quotes work as well, so
  `'Hello, world!'` means the same thing. A string is a value; this one has the type `str`.
- **The parentheses** are required. `print "Hello"` is an error, as you will see below.
- **There is no semicolon** at the end of the line. A line ends where the line ends.
- **There is no `main` function.** The statements at the top of the file run, in order, from the first
  line to the last. When the last statement finishes, the program ends.
- `print` writes its arguments followed by a **newline**, which is why the shell prompt returns on a fresh
  line.

Several statements run one after the other:

```seto
print("Hello, world!")
print("This is my first Seto program.")
print(1 + 2)
print("The answer is", 6 * 7)
```

```text
Hello, world!
This is my first Seto program.
3
The answer is 42
```

Notice that `print(1 + 2)` printed `3`: Seto evaluated the arithmetic first and printed the result. And
`print("The answer is", 6 * 7)` was given two arguments, a string and a number. `print` accepts any number
of arguments of any type and puts a space between them. [Printing and Input](ch02-05-printing-and-input.md)
covers `print` in full.

## Comments

Everything from a `#` to the end of the line is a *comment*. The compiler ignores comments; they are
notes for human readers.

```seto
# A program that greets the world.
print("Hello, world!")   # a comment can follow code on the same line
# print("this line never runs")
```

```text
Hello, world!
```

## Building a standalone program

`seto hello.seto` compiles to a temporary file and throws it away. To keep the executable, ask for a
build:

```sh
seto build hello.seto -o hello
./hello
```

```text
Hello, world!
```

`hello` is now an ordinary program that you can run, copy to another machine, or put in a cron job.
Look at what the compiler produced:

```sh
ls -l hello
file hello
ldd hello
```

```text
-rwxr-xr-x 1 you you 204592 Nov 29 10:00 hello
hello: ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, not stripped
	not a dynamic executable
```

Three things stand out:

- It is about **200 KB**. That includes everything the program needs: the memory allocator, the code that
  prints, the code that starts and stops threads, and Seto's checks for things like integer overflow.
- It is **statically linked** and `ldd` says `not a dynamic executable`: the file depends on no shared
  libraries, so it runs on any x86-64 Linux machine as it is.
- It starts and stops at once, because there is no interpreter to load and no collector to initialise.

If you just want to know whether a file compiles, without producing or running anything, use `seto check`.
It reports errors and stays silent when there are none:

```sh
seto check hello.seto
```

## What the compiler did

You can watch the compiler work. `seto asm hello.seto` writes the assembly it generated to `hello.s`. The
file is a couple of thousand lines because it includes the runtime, but the part that is *your program* is
a short function called `main`:

```text
main:
    push rbp
    mov rbp, rsp
    lea rax, [rip + .LC0]
    mov rdi, rax
    call rt_print_str
.Lret_main:
    call rt_wait_all
    xor eax, eax
    leave
    ret
```

You do not need to read assembly to use Seto, but this one is easy to follow:

1. `push rbp` and `mov rbp, rsp` set up the function's workspace.
2. `lea rax, [rip + .LC0]` loads the address of the string `"Hello, world!"`, which the compiler placed in
   the file as a constant named `.LC0`.
3. `mov rdi, rax` puts that address where the next function expects its first argument.
4. `call rt_print_str` calls the runtime's print routine. `rt_` is the prefix of every runtime function.
5. `call rt_wait_all` waits for any threads the program started (there are none here).
6. `xor eax, eax` sets the return value to 0, which becomes the program's exit status, and `leave`/`ret`
   return.

Your `print` line became *one call* to a function in the runtime. There is no hidden machinery between
your code and the machine. The [Reading the Generated Assembly](ch11-06-reading-assembly.md) page shows
how to explore this further.

## Exit status

When a program ends, it reports a number to the shell called its *exit status*. By convention `0` means
success and anything else means failure. The shell stores it in `$?`:

```sh
seto hello.seto
echo $?
```

```text
Hello, world!
0
```

A program can choose its exit status with the built-in function `exit`:

```text
print("about to stop")
exit(3)
print("never reached")
```

Running it prints:

```text
about to stop
```

```sh
echo $?
```

```text
3
```

The statement after `exit(3)` never runs. A program also stops with status `1` when it hits a runtime
error, such as dividing by zero, and prints a message on standard error that begins with `seto:`:

```text
numerator = 10
denominator = 0
print(numerator // denominator)
```

Running it stops with this message:

```text
seto: integer division or modulo by zero
```

You will meet more runtime errors in the chapters that follow. They are deliberate: Seto checks things
like division by zero and integer overflow and stops with a clear message, rather than carrying on with
a wrong answer.

## When it does not compile

Everyone makes typing mistakes, and the compiler is good at pointing them out. Try each of these. Every
one is rejected, and the message tells you what it expected.

A missing closing parenthesis:

```text
print("Hello, world!"
```

The compiler says:

```text
main.seto: error: line 1: missing ')' or ']'
     1 | print("Hello, world!"
       | ^^^^^^^^^^^^^^^^^^^^^
```

A string that is never closed:

```text
print("Hello, world!)
```

The compiler says:

```text
main.seto: error: line 1: unterminated string
     1 | print("Hello, world!)
       | ^^^^^^^^^^^^^^^^^^^^^
```

A misspelled (or wrongly capitalised) function name. Names are case sensitive:

```text
Print("Hello, world!")
```

The compiler says:

```text
main.seto: error: line 1: unknown function 'Print'
     1 | Print("Hello, world!")
       | ^^^^^^^^^^^^^^^^^^^^^^
```

`print` written without parentheses:

```text
print 'Hello, world!'
```

The compiler says:

```text
main.seto: error: line 1: expected end of line, found Str("Hello, world!")
     1 | print 'Hello, world!'
       | ^^^^^^^^^^^^^^^^^^^^^
```

A semicolon, which Seto does not use:

```text
print("a"); print("b")
```

The compiler says:

```text
main.seto: error: line 1: unexpected character ';'
     1 | print("a"); print("b")
       | ^^^^^^^^^^^^^^^^^^^^^^
```

Indentation where none belongs. Indentation is how Seto marks blocks, so an indented line must follow a
line that opens a block:

```text
print("a")
    print("b")
```

The compiler says:

```text
main.seto: error: line 2: unexpected indent
     2 |     print("b")
       |     ^^^^^^^^^^
```

A tab character. Seto indents with spaces only, because a tab can look like different widths in different
editors:

```text
if True:
	print("indented with a tab")
```

The compiler says:

```text
main.seto: error: line 2: tabs are not allowed, indent with spaces
     2 | 	print("indented with a tab")
       |  ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
```

In every case the compiler stopped before producing a program, so nothing ran. The first line of each
message names the file (here `main.seto`), the line number, and the problem. The next two lines repeat the
source line with `^` marks under it.

## Check your understanding

Change the greeting, rebuild the saved executable, and run it again. Then change the source a
second time and run the executable without rebuilding. Predict which greeting each invocation
prints.

## Summary

- A Seto program is a text file ending in `.seto`; its statements run from top to bottom, with no `main`
  function to write.
- `seto file.seto` compiles and runs it in one step; `seto build file.seto -o name` keeps a standalone,
  statically linked executable of about 200 KB; `seto check file.seto` only checks.
- `print` is a built-in function that takes any number of arguments, separates them with spaces, and ends
  with a newline.
- Comments start with `#`. Blocks are made by indentation with spaces, never tabs, and statements do not
  end with semicolons.
- A program's exit status is `0` on success; `exit(n)` chooses a status, and a runtime error stops the
  program with status `1`.
- Compile errors name the line, describe the problem and point at it, and nothing runs until they are fixed.

Next, a project with more than one file: [Your First Project](ch01-03-first-project.md).
