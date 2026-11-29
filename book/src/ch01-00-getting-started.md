# Getting Started

Keep a terminal open as you read this chapter. Once you see your own greeting come back from
the terminal, you have a working setup and a small file you can keep experimenting with.

Welcome to Seto. This chapter takes you from nothing to a program you wrote, compiled and ran yourself.
There are four short steps:

1. [Installation](ch01-01-installation.md) puts the `seto` command on your machine.
2. [Hello, World!](ch01-02-hello-world.md) writes the smallest possible program and explains what happens
   when you run it.
3. [Your First Project](ch01-03-first-project.md) uses `seto` to create a real project with several
   files, a test and a command-line argument.
4. [Editor Support](ch01-04-editor-support.md) installs highlighting, snippets and error squiggles for
   Visual Studio Code.

You do not need to know anything about compilers to follow along. If you have written programs before,
most of what you see will look familiar; if you have not, every idea is introduced when it first appears.

## What kind of language is this?

Seto is a **compiled** language. A compiler reads your source file, checks it, and writes a complete
program in the machine code your processor understands. When you run that program there is nothing else
running underneath it: no interpreter reading your source line by line, no virtual machine, and no garbage
collector sweeping up memory in the background. The result is an ordinary executable file.

Seto is also **statically typed**. Every value has a type (a whole number, a decimal number, a piece of
text, a list of values), and the compiler knows the type of everything before the program runs. When you
make a mistake such as adding a number to a piece of text, you find out when you compile, with a message
that points at the line, not later when a customer runs the program.

Finally, Seto programs are written with **indentation**: the body of a function, a loop or a condition is
the block of lines indented below a line that ends with a colon.

```seto
def describe(n: i64) -> str:
    if n < 0:
        return "negative"
    if n == 0:
        return "zero"
    return "positive"

for value in [-5, 0, 12]:
    print(f"{value} is {describe(value)}")
```

```text
-5 is negative
0 is zero
12 is positive
```

If you cannot yet read every line of that program, that is fine. By the end of the next chapter you will.

## The tools

Seto comes with two programs, and one command that you use for almost everything.

| Program | What it is |
|---|---|
| `seto` | The command you type. It compiles and runs a single file, and it creates, builds, tests and publishes projects (called packages). |
| `setoc` | The compiler itself. `seto` calls it for you, so you rarely type its name. |

Behind them is the **runtime**, a small library of code that every program contains: the memory
allocator, the routines that print text and read files, the code that starts threads. The runtime is
written in Seto and built into the compiler, so there is nothing separate to install or keep in step.

```text
your_program.seto ──setoc──▶ assembly ──as──▶ object file ──ld──▶ executable
                                                  ▲
                                          the runtime, built in
```

The compiler turns your source into assembly language, a readable form of machine code. Two standard
Linux tools finish the job: `as` (the assembler) turns the assembly into machine code, and `ld` (the
linker) joins it with the runtime into one file. Both come with the GNU binutils package, which is the
only thing besides Seto itself that you need.

## What you need

- A computer running **Linux on an x86-64 processor** (almost every desktop, laptop and server). Seto
  generates machine code for that processor family, and the programs it builds use Linux system calls
  directly. On Windows, use Linux inside WSL2. macOS is not supported.
- The **GNU binutils** (`as` and `ld`). Most Linux systems already have them.
- A text editor. Any editor works; [Editor Support](ch01-04-editor-support.md) adds extras for Visual
  Studio Code.

## Conventions in this book

Examples are shown as code, followed by what the program prints:

```seto
print("Seto programs are plain text files ending in .seto")
```

```text
Seto programs are plain text files ending in .seto
```

Every example marked as Seto code in this book is compiled and run by an automated check before the book
is published, so what you read is what works. Output is real output, copied from a real run.

Some examples are *supposed* to be rejected. They are shown without highlighting, followed by the exact
message the compiler prints:

```text
x: i64 = "text"
```

The compiler says:

```text
main.seto: error: line 1: 'x' is declared i64, cannot assign str
     1 | x: i64 = "text"
       | ^^^^^^^^^^^^^^^
```

The compiler reports the file name, the line number, a description, and the offending line with a row of
`^` marks under it. Reading these messages carefully is the fastest way to learn the language, and the
book shows many of them.

Commands you type in a terminal are shown in blocks marked `sh`:

```sh
seto hello.seto
```

Lines starting with `#` inside those blocks are comments for you; you do not type them.

Ready? On to [installation](ch01-01-installation.md).

## Check your understanding

Use the installation page to check that the tools are available, then build the greeting as a
standalone executable. By the end of the chapter you should be able to tell a source file, an
executable and a package apart.
