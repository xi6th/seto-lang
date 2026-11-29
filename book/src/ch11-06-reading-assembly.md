# Reading the Generated Assembly

At first, pick one question for each listing, such as where a result goes or where a function
call happens. Even a short listing has several jobs mixed together, and one question gives you
a way to find the instructions that matter.

The most direct way to understand what a program does is to read the machine code the compiler wrote for it.
It is less hard than it sounds: Seto's output follows a small number of patterns, labels and comments say what
each part is for, and the compiler has switches that add the information you would otherwise have to
guess. This page teaches you to read it, with real output from small programs, line by line.

Every listing here was produced by the compiler; the comments after `#` on a few lines are added to explain
them.

## The tools

```sh
seto asm prog.seto                          # writes prog.s
setoc prog.seto --emit-asm -o prog.s        # the same
setoc prog.seto --emit-ir -o prog.s         # ... plus a comment per register-allocation decision
setoc prog.seto --dump-types -o prog.s      # ... plus a comment per declared variable
setoc prog.seto --emit-asm --no-opt         # the code generator's raw output, no optimizer at all
SETOC_IR=0 setoc prog.seto --emit-ir ...    # everything except the IR back end
```

and, for the finished executable rather than the assembly text, `objdump -d -M intel prog`, which shows the
bytes the CPU will actually run.

A `.s` file is long even for a tiny program. The standard library and the prelude (`Option`, `Result`,
`Channel`, `parse_int`, ...) are compiled into every program, so the file for a one-line `print("hello")` is
2,727 lines. To find your own code, search for it:

```sh
grep -n '^seto_\|^main:' prog.s          # every function: yours are the ones you named
sed -n '/^seto_add:/,/^seto_Result/p' prog.s | head -30
```

## The shape of the file

The file is in Intel syntax (`mov destination, source`) and has these parts, in this order:

```text
.intel_syntax noprefix
.section .rodata              <- read-only data: string literals (.LC0, .LC1, ...)
.section .data.rel.ro         <- class and enum descriptors, method tables (.LD_..., .LV_...)
.text                         <- code
main:                         <- the top-level statements of your file
seto_name:                    <- one label per function
...
.bss                          <- the program's global variables (seto_g_...)
.section .note.GNU-stack      <- marks the stack as non-executable
```

and these naming rules, which are all you need to find your way:

| Label | Meaning |
|---|---|
| `main` | your top-level code, wrapped as a function (the runtime's `rt_start` calls it) |
| `seto_name` | the function `name`; a method is `seto_Class__method`; a module function `seto_module__name` |
| `seto_first_Li64_R` | a generic function instantiated with `i64` (`_L`, `_C`, `_R` stand for `[`, `,`, `]`) |
| `seto_g_name` | the global variable `name` (a top-level variable) |
| `.LC17` | a constant string: a complete string object in the read-only data |
| `.LD_Point`, `.LV_Point` | the descriptor and the method table of the class `Point` |
| `.Lret_f` | the epilogue of the function `f`: every `return` jumps here |
| `.Lovf_f` | the stub that stops `f` on integer overflow |
| `.Lboundnn` | a guard that a heap variable holds a value (`variable 'x' used before assignment`) |
| `.Ltopnn`, `.Lcontnn`, `.Lendnn` | the top, the `continue` point and the exit of a loop |
| `.Lmnextnn_k` | the test for the next arm of a `match` |
| `.Lir_f_k` | block `k` of a function the IR back end produced |

## Walkthrough 1: the smallest program

```seto
print("hello")
```

The part of the file that is this program:

```text
.LC0:
    .quad -1, 1, 5
    .ascii "hello"
    .byte 0
```

The string `"hello"` is a complete string object, laid out as in page 1: `-1` marks it immortal (it is not
on the heap, and `rt_drop` will skip it), `1` says it is a string, `5` is its length, and the characters
follow with a zero byte. And the top-level code:

```text
main:
    push rbp
    mov rbp, rsp
    lea rax, [rip + .LC0]       # rax = the address of the string object
    mov rdi, rax                # first argument (rdi) = the string
    call rt_print_str           # print it
.Lret_main:
    call rt_wait_all            # wait for any threads (there are none)
    xor eax, eax                # result 0: the exit status
    leave                       # undo the frame
    ret
```

Four ideas are in these ten lines, and they recur in everything below.

* **The frame.** `push rbp; mov rbp, rsp` at the start and `leave; ret` at the end make the stack frame:
  `rbp` points at a fixed place in the function's stack area, and its variables live at fixed negative offsets
  from it, `[rbp - 8]`, `[rbp - 16]`, and so on.
* **The calling convention.** Arguments go in `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`, in that order; the
  result comes back in `rax`. Here there is one argument, so `rdi`.
* **A call into the runtime.** Names beginning `rt_` are runtime functions (page 1). This program calls two.
* **`lea rax, [rip + .LC0]`** is how a constant's address is taken: relative to the instruction pointer, so the
  program works wherever the loader puts it.

`xor eax, eax` is the usual way to write "set `eax` to zero", and since writing `eax` clears the upper half
of `rax`, the whole register is zero.

## Walkthrough 2: a function, three ways, and the machine code

```seto
def add(a: i64, b: i64) -> i64:
    return a + b

print(add(2, 3))
```

The code generator's output (`--no-opt`), line by line:

```text
seto_add:
    push rbp
    mov rbp, rsp
    sub rsp, 16               # room for two 8-byte local slots
    mov [rbp - 8], rdi        # a, from the first argument register, into slot [rbp - 8]
    mov [rbp - 16], rsi       # b, from the second, into slot [rbp - 16]
    mov rax, [rbp - 8]        # evaluate a + b: first a into rax
    push rax                  # save it while the right side is computed
    mov rax, [rbp - 16]       # b into rax
    mov rcx, rax              # move b aside
    pop rax                   # get a back
    add rax, rcx              # rax = a + b, and the CPU sets its overflow flag
    jo .Lovf_seto_add         # jump if overflow: the program must stop
    jmp .Lret_seto_add
.Lret_seto_add:
    leave
    ret
```

and the default output, after the IR back end:

```text
seto_add:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_add_0:
    add rdi, rsi              # a and b are still in rdi and rsi: add in place
    jo .Lovf_seto_add
    mov rax, rdi              # the result goes in rax
    leave
    ret
.Lovf_seto_add:
    and rsp, -16              # align the stack for a call
    lea rdi, [rip + .LC43]    # the message "integer overflow"
    call rt_die               # print it and exit with status 1
```

The comment `# seto-ir` is the compiler's marker: a function with it came from the IR back end. Notice that
the overflow stub appears **once per function**, at the end, off the main path. Each checked operation jumps
to it with a `jo`.

And the call site in `main`:

```text
main:
    push rbp
    mov rbp, rsp
    mov rax, 2
    push rax                  # the first argument is pushed while the second is computed
    mov rax, 3
    mov rsi, rax              # second argument -> rsi
    pop rdi                   # first argument -> rdi
    call seto_add
    mov rdi, rax              # the result becomes the argument of print_int
    call rt_print_int
```

### The bytes behind the text

The assembler turns these lines into bytes. In the finished executable, `objdump -d -M intel prog` shows both:

```text
00000000004017e9 <seto_add>:
  4017e9:	55                   	push   rbp
  4017ea:	48 89 e5             	mov    rbp,rsp
  4017ed:	48 01 f7             	add    rdi,rsi
  4017f0:	70 05                	jo     4017f7 <seto_add+0xe>
  4017f2:	48 89 f8             	mov    rax,rdi
  4017f5:	c9                   	leave
  4017f6:	c3                   	ret
  4017f7:	48 83 e4 f0          	and    rsp,0xfffffffffffffff0
  4017fb:	48 8d 3d 36 f2 01 00 	lea    rdi,[rip+0x1f236]        # 420a38 <rt_tls_store+0xfc1>
  401802:	e8 2e 21 00 00       	call   403935 <rt_die>
```

The function proper is 14 bytes (the overflow stub after it adds 16 more): `add rdi, rsi` is the three
bytes `48 01 f7`, and `jo` is two bytes, `70 05`, a jump forward by five bytes, which is over the
`mov rax, rdi`, `leave` and `ret` to the overflow stub at `4017f7`. This is all the CPU runs; there is
nothing else.

## Walkthrough 3: ownership in the instructions

This program makes a string, borrows it for a call and prints the result:

```seto
def shout(s: ref[str]) -> str:
    return s + "!"

def main_work():
    name = "seto"
    loud = shout(name)
    print(loud)

main_work()
```

`--dump-types` adds one comment per variable at the top of the file: its function, name, type, ownership
kind and frame slot.

```text
# types: seto_shout: s: str (Ref, slot 0)
# types: seto_main_work: name: str (Owned, slot 0)
# types: seto_main_work: loud: str (Owned, slot 1)
```

`s` is a **borrowed** parameter (`Ref`): `shout` will not drop it. `name` and `loud` are **owned** variables.
Slot 0 of a function is `[rbp - 8]`, slot 1 is `[rbp - 16]`, and so on, so `name` is at `[rbp - 8]` and
`loud` at `[rbp - 16]`. Here is `shout`:

```text
seto_shout:
    push rbp
    mov rbp, rsp
    sub rsp, 16
    mov [rbp - 8], rdi            # s, the borrowed string
    mov rax, [rbp - 8]
    test rax, rax                 # does s hold a value?
    jnz .Lbound53
    lea rdi, [rip + .LC43]        # "variable 's' used before assignment"
    call rt_die
.Lbound53:
    lea rcx, [rip + .LC44]        # the literal "!"
    mov rdi, rax                  # first argument: s
    mov rsi, rcx                  # second argument: "!"
    call rt_str_concat            # a fresh string, owned by the caller; the result is in rax
.Lret_seto_shout:
    leave
    ret
```

There is no `rt_drop` for `s`, because it is borrowed. The result of `rt_str_concat` is a new heap string,
passed straight out in `rax`: ownership moves to the caller. Now `main_work`, which owns two strings:

```text
seto_main_work:
    push rbp
    mov rbp, rsp
    sub rsp, 32
    mov qword ptr [rbp - 8], 0    # name starts empty
    mov qword ptr [rbp - 16], 0   # loud starts empty
    lea rax, [rip + .LC45]        # "seto"
    push rax
    mov rdi, [rbp - 8]
    sub rsp, 8
    call rt_drop                  # assigning to name drops its old value (nothing)
    add rsp, 8
    pop rax
    mov [rbp - 8], rax            # name = "seto"
    test rax, rax
    jnz .Lbound54
    lea rdi, [rip + .LC46]
    call rt_die
.Lbound54:
    mov rdi, rax                  # pass name by borrow (just the pointer): no move
    call seto_shout
    push rax
    mov rdi, [rbp - 16]
    sub rsp, 8
    call rt_drop                  # assigning to loud drops its old value (nothing)
    add rsp, 8
    pop rax
    mov [rbp - 16], rax           # loud = the new string
    test rax, rax
    jnz .Lbound55
    lea rdi, [rip + .LC47]
    call rt_die
.Lbound55:
    mov rdi, rax
    call rt_print_str             # print(loud): borrows it
.Lret_seto_main_work:
    mov [rbp - 24], rax           # save the result across the drops
    mov rdi, [rbp - 16]
    call rt_drop                  # drop loud first ...
    mov rdi, [rbp - 8]
    call rt_drop                  # ... then name: reverse order of declaration
    mov rax, [rbp - 24]
    leave
    ret
```

Read it as a story. The two slots are zeroed. Each assignment first drops the previous value of the variable
(there is none yet) and stores the new one. Passing `name` to `shout` is a bare `mov rdi, rax`: borrowing is
just passing the pointer, and nothing is zeroed. At the end the function drops what it owns, last variable
first. Note `sub rsp, 8` ... `add rsp, 8` around the `rt_drop` calls in the middle: the value being kept
(`push rax`) leaves the stack misaligned by 8, and the call needs a 16-byte aligned stack, so the compiler
pads.

Compare the same function when the argument is **moved**, with `def take(s: str)`: the line
`mov qword ptr [rbp - 8], 0` appears just before the call, which is what a move looks like in assembly
(page 2).

## Walkthrough 4: a loop, and what `--emit-ir` tells you

```seto
def sum_small() -> i64:
    total = 0
    for i in range(1000):
        total += i % 7
    return total

print(sum_small())
```

With the IR back end switched **off** (`SETOC_IR=0`), the function is the stack machine's code after the
text passes, and `--emit-ir` adds a comment that records what register promotion did:

```text
seto_sum_small:
    push rbp
    mov rbp, rsp
    # regalloc: [rbp - 8] -> rbx (weight 18); [rbp - 16] -> r12 (weight 17); [rbp - 24] -> r13 (weight 9)
    sub rsp, 64
    mov [rbp - 40], rbx           # save the callee-saved registers we are about to use
    mov [rbp - 48], r12
    mov [rbp - 56], r13
    mov rbx, 0                    # total, now a register instead of [rbp - 8]
    mov r12, 0                    # the loop counter
    mov r13, 1000                 # the loop limit
.Ltop53:
```

The comment says three variables of the function moved from the frame into registers, with their weights (use
counts, loop uses counted eight times more). Then the loop, with its labels `.Ltop53`, `.Lcont53` and
`.Lend53`:

```text
.Ltop53:
    mov rax, r12
    cmp rax, r13                  # i < 1000 ?
    jge .Lend53                   # no: leave the loop
    mov rcx, rax
    mov rax, 5270498306774157605  # the magic number for dividing by 7
    imul rcx
    sar rdx, 1
    mov rax, rdx
    shr rax, 63
    add rdx, rax
    imul rdx, rdx, 7              # (i / 7) * 7
    mov rax, rcx
    sub rax, rdx                  # i - (i / 7) * 7  =  i % 7
    mov rcx, rax
    mov rax, rbx
    add rax, rcx                  # total + (i % 7)
    jo .Lovf_seto_sum_small       # still checked: this path does not know the range
    mov rbx, rax
.Lcont53:
    add r12, 1                    # i += 1
    jmp .Ltop53
.Lend53:
    mov rax, rbx                  # return total
```

With the IR back end **on** (the default), the same function becomes the much shorter version seen on
page 5, with no `jo`:

```text
seto_sum_small:
    push rbp
    mov rbp, rsp
    # seto-ir
    mov r11, -7905747460161236406      # the magic number, loaded once, before the loop
.Lir_seto_sum_small_0:
    mov rsi, 0                         # total
    mov rdi, 0                         # i
    cmp rdi, 1000
    jge .Lir_seto_sum_small_2
.Lir_seto_sum_small_1:                 # the loop body is one block, ending in one branch
    mov rcx, rdi
    mov rax, r11
    mul rcx
    shr rdx, 2
    imul rdx, rdx, 7
    mov rax, rcx
    sub rax, rdx
    mov r8, rax
    add rsi, r8                        # no jo: the range analysis proved it cannot overflow
    add rdi, 1
    cmp rdi, 1000
    jl .Lir_seto_sum_small_1
.Lir_seto_sum_small_2:
    mov rax, rsi
    leave
    ret
```

Comparing the two is the best way to see what the IR back end buys: the test moves to the bottom of the loop
(one branch per iteration instead of a test and a jump), the check is gone, the magic number is loaded once,
and every value lives in a register.

## Walkthrough 5: objects and `match`

A class instance is a block of words: a header, then the fields from offset 32. This method adds two fields:

```text
seto_Point__norm1:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_Point__norm1_0:
    mov rsi, qword ptr [rdi + 32]       # self.x: the first field
    add rsi, qword ptr [rdi + 40]       # + self.y: the second
    jo .Lovf_seto_Point__norm1
    mov rax, rsi
    leave
    ret
```

`self` arrives in `rdi`. The class's descriptor, in the data section, is a table of words that the runtime
reads (for drop, copy, equality and printing):

```text
.LD_Point:
    .quad .LC146+24, 3, 1, .LV_Point, 0, 0, 0, 0, 0, .LVT_Point, .LIL_Point, 0, seto_Point____init__
.LVT_Point:
    .quad seto_Point__norm1
```

The first word points at the class name (a string constant, `+24` to skip its header), the second says it is
a class (3), the next two give the number of variants (1) and their table, and the last gives the
constructor. `.LVT_Point` is the method table: the addresses of the class's methods, which is what a virtual
call goes through.

An **enum** with a `match`:

```seto
class Shape(Enum):
    Circle: i64
    Rect: tuple[i64, i64]
    Empty: None

def area(s: ref[Shape]) -> i64:
    match s:
        case Shape.Circle(r):
            return 3 * r * r
        case Shape.Rect(w, h):
            return w * h
        case Shape.Empty:
            return 0

print(area(Shape.Circle(2)))
```

```text
12
```

```text
seto_area:
    push rbp
    mov rbp, rsp
    # seto-ir
.Lir_seto_area_0:
    mov rsi, qword ptr [rdi + 24]       # the variant number is the word at offset 24
    cmp rsi, 0                          # variant 0: Circle
    je .Lir_seto_area_4
.Lir_seto_area_1:
    cmp rsi, 1                          # variant 1: Rect
    je .Lir_seto_area_3
.Lir_seto_area_2:
    mov rax, 0                          # variant 2: Empty
    leave
    ret
.Lir_seto_area_3:                       # Rect(w, h): the payload words are at 32 and 40
    mov rsi, qword ptr [rdi + 32]
    imul rsi, qword ptr [rdi + 40]      # w * h, straight from memory
    jo .Lovf_seto_area
    mov rax, rsi
    leave
    ret
.Lir_seto_area_4:                       # Circle(r): 3 * r * r
    mov rsi, qword ptr [rdi + 32]
    mov rdi, rsi
    imul rdi, 3
    jo .Lovf_seto_area
    imul rdi, rsi
    jo .Lovf_seto_area
    mov rax, rdi
    leave
    ret
```

A `match` on an enum is a chain of comparisons of the **variant number** against each arm's, with each arm
reading its payload from the words after offset 32. There is no table and no search; the last arm needs no
test because the checker has proved the match covers every case.

## Cheat sheet

### Registers

| Register | Role in Seto's code |
|---|---|
| `rdi rsi rdx rcx r8 r9` | the first six arguments of a call (also scratch, in the optimized code) |
| `rax` | the result of a call; in the stack machine, the value of the current expression |
| `rbp`, `rsp` | the frame pointer and the stack pointer |
| `rbx`, `r12`-`r15` | callee-saved: kept by every function; hot variables live here |
| `rcx`, `rdx` | scratch for the second operand of an operation, and for division and `mul` |
| `xmm0`-`xmm15` | floating-point values (optimized functions only; elsewhere floats travel as bits in integer registers) |

### Instruction patterns you will see again and again

| Pattern | Meaning |
|---|---|
| `add rax, rcx` then `jo .Lovf_f` | a checked addition: stop the program on overflow |
| `test rax, rax` then `jnz .Lbound` then a call to `rt_die` | the guard that a heap variable holds a value |
| `mov qword ptr [rbp - N], 0` | initialize a slot, or the end of a move |
| `mov rdi, [rbp - N]` then `call rt_drop` | drop an owned variable |
| `sub rsp, 8` ... `add rsp, 8` around a call | align the stack to 16 bytes |
| `and rsp, -16` then `call rt_die` | an error stop (only reached on error) |
| `lea rax, [rip + .LCn]` | take the address of a string constant |
| `mov rax, [rdi + 32]` | read the first field of an object (the second is `+40`) |
| `cmp rsi, k` then `je` after loading `[rdi + 24]` | a `match` arm test on an enum's variant number |
| `cmp r13, r14` then `jae slow` | a list bounds check: one unsigned comparison |

### The runtime calls you will meet

| Call | What it does |
|---|---|
| `rt_print_int`, `rt_print_str`, `rt_print_bool` | print and add a newline |
| `rt_str_concat` | `a + b` on strings: a new string |
| `rt_list_from_rev`, `rt_obj_from_rev`, `rt_obj_new` | build a list, an object or an enum value |
| `rt_list_get_slow`, `rt_list_grow` | the unusual cases of indexing and `append` |
| `rt_drop` | free a heap value and everything it owns |
| `rt_die` | stop the program with the message in `rdi` |
| `rt_spawn`, `rt_task_join`, `rt_wait_all` | threads |
| `rt_wait_all` at the end of `main` | wait for threads nobody joined |

## Try it yourself

* Write a two-line function and run `seto asm` on it, then `--no-opt`, then `SETOC_IR=0`, and compare the three.
* Change `range(1000)` in `sum_small` to `range(n)` for a parameter `n` and watch the `jo` come back.
* Add a `Point.scale` method that multiplies a field and find its `imul` and the `mov [rdi + 32], ...` store.
* Build with `seto build prog.seto --release` and look for the `jo`: none of them remain.
* Run `SETO_DEBUG_LEAKS=1` on a program of yours; a clean program prints nothing.

## Check your understanding

Choose one small function and emit assembly before and after changing its body. Find the
corresponding instructions and explain the difference in terms of the source change.

## Summary

* `seto asm` writes the assembly; `--emit-ir` and `--dump-types` add comments about registers and variables;
  `objdump -d` shows the bytes.
* Names follow rules: `seto_f` for a function, `main` for the top-level code, `.Lret_`, `.Lovf_`, `.Lbound`
  and `.Lir_` for the parts of a function, `rt_` for the runtime.
* Arguments go in `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`; results come back in `rax`; locals live at
  `[rbp - 8]`, `[rbp - 16]`, ... or in `rbx`, `r12`-`r15`.
* Ownership is visible: a slot zeroed before a call is a move; `rt_drop` calls in reverse order at the end
  are the scope exit.
* An object is a header and then its fields from offset 32; an enum has its variant number at offset 24; a
  `match` is a chain of compares.
