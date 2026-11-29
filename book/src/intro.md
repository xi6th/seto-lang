# The Seto Programming Language

Welcome to *The Seto Programming Language*, the guide to Seto.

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

## How to read this book

The chapters build on each other:

* **Getting Started** installs Seto and runs your first program.
* **Common Programming Concepts** covers numbers, strings, functions, control flow and tuples.
* **Understanding Ownership** explains the idea that replaces garbage collection.
* The chapters on **classes**, **enums and `match`**, **generics and error handling** and **protocols**
  cover how programs are structured.
* **Concurrency** covers threads and channels, and **The Standard Library** the built-in types and functions.
* **Modules, Packages and Tools** shows how to split a program up and use the `seto` command.
* **Under the Hood** describes the runtime and the compiler, for readers who want to know how it works.

Every code example in this book is compiled and run by the test suite, so what you read is what works.

> "Seto" is a working name and `.seto` a working file extension. Both may change.
