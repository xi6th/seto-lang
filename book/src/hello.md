# Hello, World!

Create a file named `hello.seto`:

```seto
print("Hello, world!")
```

Run it:

```sh
seto hello.seto
```

```text
Hello, world!
```

`seto hello.seto` compiles the file to machine code and runs it straight away. To keep the compiled
program, build it:

```sh
seto build hello.seto -o hello
./hello
```

`hello` is a standalone native executable: copy it to another x86-64 Linux machine and it runs there
without Seto installed.

## Anatomy of a program

A Seto file is a list of statements. There is no `main` function to write: the statements at the top of
the file run in order, and a program ends when the last one finishes. Blocks (the body of a function, an
`if`, a loop or a class) are marked by indentation and a colon:

```seto
def greet(name: str) -> str:
    return "Hello, " + name + "!"

print(greet("Seto"))
```

Comments start with `#` and run to the end of the line.
