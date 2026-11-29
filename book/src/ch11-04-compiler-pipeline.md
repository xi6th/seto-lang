# The Compiler Pipeline

When you get a compiler diagnostic, ask what the compiler had to know to produce it. An
indentation problem can be spotted early. A move error depends on knowing how a value was used
along the path to that line.

`setoc` turns a text file into a machine-code executable in about sixteen milliseconds for a small program.
This page follows the file through every stage, in the order the compiler runs them: what each stage reads,
what it produces, and where the code lives. The next two pages go deeper into the optimizer and into reading
the output.

```text
 source text
     |  lexer.rs         characters -> tokens, indentation -> INDENT / DEDENT
     v
  tokens
     |  parser.rs        tokens -> syntax tree (Program: imports, types, funcs, main)
     v
  syntax tree
     |  modules.rs       find the imported files, merge everything into one program
     v
  one program
     |  generics.rs, closures.rs      templates become concrete copies, lambdas become objects
     |  codegen.rs       check types, ownership and match + write assembly  (one pass)
     |  ir/              functions of numbers: optimized IR instead of the stack machine
     v
  assembly text
     |  optimize.rs      the peephole optimizer on the stack-machine code
     |  regalloc.rs      keep hot variables in registers
     v
  assembly text
     |  as               assemble
     |  ld               link with the runtime
     v
  executable
```

## The driver

`compiler/src/main.rs` is a short program that reads the command line and runs the stages in order. The
options that matter to this chapter:

| Option | Effect |
|---|---|
| `--emit-asm` | stop after the optimizers and write the assembly (to `<file>.s` or `-o`) |
| `--emit-ir`, `--dump-types` | the same, with extra comments (page 6) |
| `--release`, `-O` | integer arithmetic wraps instead of stopping on overflow |
| `--no-opt`, `-O0` | skip every optimizer: the code generator's raw output |
| `--runtime` | compile a runtime-mode source (page 1) |
| `--emit-runtime` | write the assembly of the embedded runtime |
| `--package NAME=DIR` | declare a package so that `import NAME` works |

and four environment switches for experiments: `SETOC_OPT=0` (same as `--no-opt`), `SETOC_IR=0` (everything
except the IR back end), `SETOC_REGALLOC=0` (everything except register promotion) and `SETOC_AS_PAD=0`
(see the assembler, below).

With a warm runtime cache, building a one-line program takes about 16 milliseconds, of which about 6 are
the compiler's own work. A cold run also compiles the runtime: that takes about a quarter of a second, once.

## Stage 1: the lexer

`lexer.rs` (about 440 lines) cuts the source text into **tokens**: identifiers, numbers, strings, operators
and keywords (`Tok::Def`, `Tok::If`, `Tok::Arrow` for `->`, `Tok::PlusEq` for `+=`, and so on). Three things
make it more than a word splitter.

**Indentation becomes tokens.** A block in Seto is introduced by a colon and an indent. The lexer keeps a
stack of the indentation widths it has seen. When a line is indented more than the top of the stack it
emits one `Indent` token; when it is indented less, it pops the stack and emits one `Dedent` for each level
it leaves. A `Newline` token ends each logical line. The parser then sees blocks as ordinary bracketed
structure and never has to count spaces:

```text
def f(x):               def  f  (  x  )  :  Newline
    if x:                 Indent  if  x  :  Newline
        return 1            Indent  return  1  Newline
    return 0              Dedent  return  0  Newline
                        Dedent
```

**Lines are joined inside brackets.** Within `(` `)` and `[` `]` newlines and indentation mean nothing, so
a long call or list can span lines.

**f-strings are tokenized in pieces.** An f-string literal becomes a single `FStr` token holding a list of
parts: literal text, or an embedded expression with its format specification. The expression text is
parsed later by the same parser.

Every token carries its line number, which is how errors can say where they happened:

```text
syn.seto: error: line 2: expected ':', found Newline
     2 | if x > 3
       | ^^^^^^^^
```

## Stage 2: the parser

`parser.rs` (about 1,800 lines) is a hand-written **recursive-descent parser**: one function per construct,
each consuming tokens and returning a piece of tree. It produces a `Program`:

```text
Program {
    imports: [...]        import m / from m import x as y
    types:   [...]        classes, enums and protocols: TypeDef
    funcs:   [...]        every function, and every method as "Class.method": Func
    main:    [...]        the top-level statements, in order: Stmt
}
```

The tree is made of three kinds of node, all defined at the top of `parser.rs`:

* **`Expr`**: integer, float, string and bool literals, variables, unary and binary operators, calls
  (`Call` for a function, `Method` for `x.f(...)`), indexing and slicing, fields, tuples, lists, dicts,
  f-strings, `lambda`. Every node carries its line number.
* **`Stmt`**: assignment, `if`, `while`, `for` over a `range` (`ForRange`) or a collection (`ForIn`),
  `match`, `return`, `with`, nested `def`, `global`, `nonlocal`, `break`, `continue`.
* **`Ty`**: a type as written: the sized integers, `Float`, `Str`, `Bool`, `List`, `Dict`, `Tuple`, a
  named class, a generic parameter, an applied generic (`Box[i64]`), a function type (`Callable`), and the
  two borrowed forms `ref[T]` and `mut[T]`, which are only legal as parameter types.

The parser knows syntax and nothing else. It does not know whether a variable exists or whether a type
fits; those are the checker's questions. A syntax error ends the compile with a message like the one above.

## Stage 3: modules

An `import` is resolved **before** code generation, by turning every imported file into more of the same
program (`modules.rs`):

1. The importing file is searched for a sibling `m.seto`, then the directories in `SETO_PATH`, then declared
   packages (`--package NAME=DIR`, where `import NAME.a.b` reads `DIR/src/a/b.seto`). Each file is loaded
   once; a cycle is an error.
2. Each module is lexed and parsed like the entry file.
3. **Every top-level name of an imported module is renamed** to `<module>__name`. All references to it in
   that module, and every `m.name` or `from m import name` elsewhere, are rewritten to match. A name that
   starts with an underscore is private: other modules cannot reach it.
4. The module's top-level statements are placed before the importer's, in import order; the module's
   variables become globals under their new names.
5. Source positions are offset by `FILE_STRIDE` times the file number, so a line number inside the merged
   program can always be mapped back to the file it came from.

You can see the renaming in the output. With a file `utils.seto` defining `add` and `_secret`, and a
`main.seto` that does `import utils`:

```text
    call seto_utils__add            # in main: utils.add(2, 3)
...
seto_utils__add:                    # the function itself
...
seto_g_utils___secret:              # the module variable _secret, still private to utils
    .zero 8
```

After this stage there are no modules left: only one big program in which every name is unique. The
**prelude** (`library/core/prelude.seto`: `Option`, `Result`, `Task`, `Channel`, `Mutex`, `Atomic`) and the
**standard library** (`library/std/stdlib.seto`: `parse_int`, `read_file`, `assert`, ...) are parsed and
spliced in the same way, in front of your code. They are ordinary Seto source embedded in the compiler.

## Stage 4: generics and closures

Two features need the compiler to rewrite the program before it can emit code.

### Generics become copies

A generic class or function is a **template**: `codegen/generics.rs` keeps it aside until it is used. When
the program writes `first(a)` with a `list[i64]`, or `Box[i64]`, the compiler works out the type arguments
(from the arguments of the call, from the expected type, or from explicit brackets), substitutes them into a
copy of the template, and compiles that copy under a mangled name. The brackets of the type become `_L` and
`_R`, and the commas `_C`. For this program:

```seto
def first[T](xs: ref[list[T]]) -> T:
    return xs[0].clone()

a = [1, 2, 3]
b = ["x", "y"]
print(first(a))
print(first(b))
```

```text
1
x
```

the assembly contains two functions that came from the one definition:

```text
seto_first_Lstr_R:
seto_first_Li64_R:
```

Each is checked and compiled with `T` replaced by a concrete type, which is why generic code has no boxing
and no run-time dispatch: there is nothing generic left by the time machine code is written. A generic body
is checked when it is instantiated, not when it is defined, so an error in an unused generic is not
reported.

### Closures become objects

A lambda, or a nested `def`, becomes **an instance of a small class the compiler invents**, plus an
ordinary function (`codegen/closures.rs`). The object holds a code pointer and the captured values:

```seto
def make_adder(n: i64) -> Callable[[i64], i64]:
    return lambda x: x + n

add5 = make_adder(5)
print(add5(10))
```

```text
15
```

This is `make_adder` as generated:

```text
seto_make_adder:
    push rbp
    mov rbp, rsp
    sub rsp, 16
    mov [rbp - 8], rdi              # n
    lea rax, [rip + seto__x24lambda61]
    push rax                        # field 0: the code pointer
    mov rax, [rbp - 8]
    push rax                        # field 1: the captured n, copied in
    lea rdi, [rip + .LD__x24cl61]   # the descriptor of the invented class
    mov rsi, 0
    mov rdx, 2                      # two fields
    mov rcx, rsp
    call rt_obj_from_rev            # build the object from the two words on the stack
    add rsp, 16
    leave
    ret
```

(`$` in a name is written `_x24`, which is why the lambda is `seto__x24lambda61`.) And this is the lambda
itself, which receives the closure object as a hidden first argument and finds `n` in field 1, at offset 40
(fields start at offset 32):

```text
seto__x24lambda61:
    mov [rbp - 8], rdi              # the closure object
    mov [rbp - 16], rsi             # x
    mov rax, [rbp - 8]
    mov rax, [rax + 40]             # n, from the closure
    mov rcx, rax
    mov rax, [rbp - 16]
    add rax, rcx
    jo .Lovf_seto__x24lambda61
```

Numbers are **copied** into the closure; strings, lists and objects are **moved** in; dropping the closure
drops what it captured. No special runtime support is needed: it is a class like any other.

## Stage 5: checking and code generation, in one pass

This is the heart of the compiler, in `codegen.rs` and the files in `codegen/` (about 7,500 lines together).
A structure called `Gen` walks the program **once** and does two jobs at the same time: it **checks** each
construct and it **writes the assembly** for it. There is no typed tree between the two; the checker's
conclusions go straight into instructions.

`Gen::compile` makes three passes over the declarations before it generates a body:

1. **Register the types.** Classes and enums are entered in a table; generic ones are set aside; bases are
   resolved and the class hierarchy is checked.
2. **Collect the signatures** of all functions, so a function can be called before it is defined.
3. **Generate code** for each function and for the top-level code, which is emitted as a function called
   `main`. Instantiations of generics are queued as they are discovered and compiled until none remain.

### The checks

While it emits code for an expression, `Gen` knows its type, and refuses programs that break the rules.
The same walk tracks **ownership**: it knows, at every point, which variables hold a live heap value. Using a
moved variable, moving out of a loop that may run again, or dropping something twice are all caught here:

```text
moved.seto: error: line 6: use of moved value 's' (moved at line 5)
     6 | print(take(s))
       | ^^^^^^^^^^^^^^
```

Other checks in the same pass include the types of operands and arguments, that a literal fits its type
(`the literal 300 does not fit in u8`), that every `match` covers every case (`non-exhaustive match: not
covered: Shape.B`), and that closures capture legally. A value moved inside a loop is reported at the move
itself, because the next iteration would use it again (`use of moved value 's' (moved at line 6)`). The
first error found ends the compile, and `report` prints the file, the line, the offending source line and a
row of carets.

### The stack machine

The code the generator writes for an expression is deliberately simple. **Every expression leaves its value
in `rax`.** To compute `a + b`, it evaluates `a` into `rax`, pushes it, evaluates `b` into `rax`, moves that
to `rcx`, pops `a` back into `rax`, and adds. Local variables live in the stack frame at fixed offsets from
`rbp`. This is what `def add(a: i64, b: i64) -> i64: return a + b` becomes with every optimizer off
(`--no-opt`):

```text
seto_add:
    push rbp
    mov rbp, rsp
    sub rsp, 16
    mov [rbp - 8], rdi        # spill both parameters to the frame
    mov [rbp - 16], rsi
    mov rax, [rbp - 8]        # a -> rax
    push rax                  # keep it while b is computed
    mov rax, [rbp - 16]       # b -> rax
    mov rcx, rax
    pop rax                   # a back
    add rax, rcx
    jo .Lovf_seto_add         # overflow checked: jump to the stop
    jmp .Lret_seto_add
.Lret_seto_add:
    leave
    ret
```

It is slow code, and that is the point: every construct has one obvious translation that is easy to check
and to get right. Speed comes afterwards, from passes that clean it up (next page) and from the IR back end
that replaces it for numeric functions.

The `jo` is how integer overflow stops a program: each function that can overflow has one stub,
`.Lovf_seto_add`, which aligns the stack and calls `rt_die` with the message `integer overflow`.

### Why check and emit in the same pass?

A separate checker that produced a typed tree, followed by a code generator that consumed it, is the
textbook design, and it is the more flexible one. Seto does not have it, for a practical reason: the
checker's messages and their line numbers depend on the order in which the code walks the program, and a
separate checker would have to reproduce every one of them. The single pass kept the language growing fast.
Its cost is that the back end cannot be swapped out cleanly, which is why the optimizing IR (page 5) is
attached **after** the checker has accepted a function, as a replacement for its emitted text, rather than
as a new stage in front of the code generator.

## Stage 6: after code generation

The generator returns the assembly as text. Two things may still change it:

* **The IR back end.** After the checker has accepted a function, the code generator offers the checked
  tree to `ir::compile`. If the function only uses numbers (and, for borrowed values, objects and lists),
  `ir::compile` returns replacement assembly marked `# seto-ir`; otherwise the stack-machine text stays.
* **The text passes.** `optimize::run` rewrites the stack-machine functions (the functions marked `# seto-ir`
  are set aside and not touched), then `regalloc::promote` moves the hottest local variables from the
  frame into registers.

Both are the subject of the next page.

## Stage 7: assembling and linking

The last two stages are done by the system's tools, driven from `main.rs`:

```text
as [-mbranches-within-32B-boundaries] prog.s -o prog.o
ld -static -nostdlib -z noexecstack -o prog prog.o rtseto.o start.o thread.o
```

* **`as`**, the GNU assembler, encodes the instructions into an object file. It is given
  `-mbranches-within-32B-boundaries` when it supports the option (`SETOC_AS_PAD=0` turns it off). On the
  Intel Skylake family, a jump that crosses a 32-byte boundary is slow because of a processor erratum, and a
  hot loop ran three times slower for no reason except where its jump landed. The option makes the assembler
  pad instructions so that never happens, and timings stop depending on the position of every loop.
* **`ld`** links your object with the three runtime objects. `-static -nostdlib` means no C library and no
  dynamic loader, and `-z noexecstack` marks the stack non-executable.

The runtime objects come from the cache described on page 1. For `setoc run`, the linked program goes into
a temporary file, runs with the arguments you gave, and is deleted; the exit status passes through.

## Extending the compiler

Adding a feature touches the same stages in order: the lexer and parser (every walker over the tree needs
a case for a new node: `modules.rs`, `generics.rs` and `closures.rs` among them); the checker and code
generator; a runtime function if the feature needs one; tests; and a section of this book. The checklist in
`CONTRIBUTING.md` lists them.

## Check your understanding

Choose one diagnostic, such as an unexpected token or a move error. Identify which stage has
enough information to detect it and where to start reading the compiler.

## Summary

* The lexer makes tokens and turns indentation into `Indent` and `Dedent`; the parser, a hand-written
  recursive-descent parser, builds a `Program` of types, functions and top-level statements.
* The module pass merges every imported file into one program, renaming each name to `module__name`.
* Generics are compiled once per use under mangled names; closures become objects of invented classes.
* Checking, ownership tracking and code generation are **one pass** over the tree. The output is a simple
  stack machine: every value passes through `rax`.
* An optional IR back end replaces the code of numeric functions; text passes then clean up the rest.
* `as` assembles and `ld` links the program with a cached runtime into one static executable.
