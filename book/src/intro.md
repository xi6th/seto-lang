# The Seto Programming Language

Seto is a statically typed, general-purpose language that compiles straight to x86-64 machine code. There
is no virtual machine, no interpreter and no garbage collector. Every value has one owner and is freed
when that owner goes out of scope, so a program is a small static executable with no runtime
dependencies.

```seto
class Counter:
    def __init__(self, name: str):
        self.name = name
        self.count = 0

    def bump(self: mut[Counter], by: i64 = 1):
        self.count += by

c = Counter("clicks")
c.bump()
c.bump(by=5)
print(f"{c.name}: {c.count}")
```

This program prints `clicks: 6`. The first call to `bump` uses its default increment of one.
The second passes five by name. The `mut[Counter]` annotation gives the method a mutable borrow
of the counter while it updates the count.

## Who this book is for

Start here if you know the basics of programming and want to write command-line tools or learn
how a native language manages memory. The early chapters assume you can create a file and run a
command in a terminal. They introduce Seto's types and memory model from the beginning.

You can follow the setup and run the examples on x86-64 Linux. Start with
[Installation](ch01-01-installation.md), then run [Hello, World!](ch01-02-hello-world.md).

## How to read this book

As you read, keep one small program of your own nearby. A greeting that takes a name is enough
to start. Give it a new job when you learn a new concept, such as reading a file or reporting
a bad argument. That gives you somewhere to try each idea while it is fresh.


The chapters build on each other:

* **Getting Started** installs Seto and runs your first program.
* **Common Programming Concepts** covers numbers, strings, functions, control flow and tuples.
* **Understanding Ownership** explains the idea that replaces garbage collection.
* The chapters on **classes**, **enums and `match`**, **generics and error handling** and **protocols**
  cover how programs are structured.
* **Concurrency** covers threads and channels, and **The Standard Library** the built-in types and functions.
* **Modules, Packages and Tools** shows how to split a program up and use the `seto` command.
* **Under the Hood** describes the runtime and the compiler, for readers who want to know how it works.

Code blocks marked `seto` are standalone programs that the documentation test suite compiles and runs.
Shell blocks show commands to enter from a terminal, and output blocks show what to expect.
When the book shows an intentionally rejected example, the surrounding text explains which rule it breaks.

> "Seto" is a working name and `.seto` a working file extension. Both may change.
