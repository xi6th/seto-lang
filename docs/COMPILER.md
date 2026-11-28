# The compiler

How a `.seto` file becomes a native executable, stage by stage, and where each stage lives.

```text
source -> lexer -> parser -> AST -> modules -> check + lower + emit -> assembly text
       -> peephole optimizer -> register promotion -> as -> ld/g++ (+ runtime) -> machine code
```

| # | Stage | Where | Notes |
|---|---|---|---|
| 1 | Source | `.seto` files | Python-style indentation |
| 2 | Lexer | `compiler/src/lexer.rs` | indentation becomes `Indent`/`Dedent` tokens |
| 3 | Parser | `compiler/src/parser.rs` | hand-written, produces the AST |
| 4 | AST and tree passes | `parser.rs` (`Expr`, `Stmt`, `Pattern`, `Ty`), `modules.rs`, `codegen/generics.rs`, `codegen/closures.rs` | imports are merged; generics are monomorphized on demand; closures get their captures |
| 5 | Semantic analysis | **inside** `codegen.rs` and `codegen/*` | types, ownership and moves, `match` exhaustiveness are checked while code is emitted |
| 6 | Intermediate representation | **none for the typed program**; the low-level IR (`lir.rs`) is the x86-64 instruction stream | see below |
| 7 | Optimizer | `compiler/src/optimize.rs` (peephole, on the assembly text), `compiler/src/regalloc.rs` (register promotion) | `--no-opt` / `-O0` / `SETOC_OPT=0` turn both off |
| 8 | Code generator | `compiler/src/codegen.rs` and `codegen/*` | stack machine: every expression leaves its value in `rax` |
| 9 | Machine code | `as` (GNU assembler), then `g++` or `ld` | the system tools encode and link |
| 10 | Execution | the CPU | no VM, no interpreter |

Stages 5 and 8 are one pass: `Gen` walks the AST once, checks it, tracks ownership, and writes
assembly. There is no typed tree between checking and emitting. Splitting them (a checker that
produces a typed program, and a backend that consumes it) is the larger refactoring that has not
been done; see "What is not here yet".

## The low-level IR (`compiler/src/lir.rs`)

The code generator writes x86-64 assembly (GNU `as`, Intel syntax, System V ABI). `lir.rs` parses
that text into a structured form so passes can reason about operands instead of matching strings:

* `Ins { mn, ops }`: a mnemonic (a `lock`/`rep` prefix stays part of it) and its operands.
* `Opnd`: `Reg(name)`, `Imm(n)`, `Mem { size, loc }`, or `Name(text)` for labels and anything else.
* `Loc` says where a memory operand points: `Slot(n)` is `[rbp - n]` (a frame slot of the function),
  `Global(sym)` is `[rip + sym]`, `GlobalPart(sym)` is a symbol accessed with an offset, `Frame` is
  any other use of `rbp` (not analysable), `Plain` is every other address.
* `functions(lines)` finds each function's line range: the text between a global label (`name:`,
  not `.L...`) and the next one or the next section directive.

Only the subset the generator and the runtime-mode intrinsics emit is understood. Anything else
parses as `Name` and passes treat it as a barrier.

## Passes after code generation

Run by `optimize::run` (`--no-opt` skips all of them; `SETOC_REGALLOC=0` skips only the last):

1. **Peephole optimizer** (`optimize.rs`, text based): push/pop pairs become moves, operands fold
   into instructions, compare/branch chains fuse, division by constants avoids `idiv`, dead code
   goes. See the header of the file for the rules; overflow traps are never reordered.
2. **Register promotion** (`regalloc.rs`, on the LIR): locals live in `rbx` and `r12`..`r15`
   instead of memory.
   * A *candidate* is a frame slot `[rbp - 8*(n+1)]`, or, inside `main`, a global (`seto_g_x`) that
     no other function, data table or `lea` mentions. Nobody else can observe such a global, so it
     is loaded once at entry and never stored back.
   * A candidate is *promotable* when every instruction that touches it is on a whitelist of forms
     that accept a 64-bit register in place of the memory operand (`mov`, two-operand ALU
     instructions, `imul`, `push`/`pop`, shifts, `movq` to or from xmm, `cvtsi2sd`, `cmov`), it is
     always accessed as a whole word, and its address is never taken. If a function takes the
     address of any slot (`lea`), none of its slots are touched. A function that uses `rbp` in any
     other way, or whose exits are not `leave; ret`, is skipped entirely.
   * The five highest-weight candidates win. Weight is the use count, each use scaled by `8^depth`
     where depth is the number of backward jumps that enclose it. A candidate needs weight 8 or
     more (one use in a loop) to be worth a save and restore.
   * The registers are callee-saved in the ABI, so calls (including into the runtime) preserve
     them, and the compiler and the runtime use them for nothing else. The function saves the ones
     it uses in new frame slots (the frame grows, staying 16-byte aligned) after the prologue and
     restores them before each `leave`.
   * A candidate that is only ever written is *dead*: its stores are deleted.
   * Every rewritten instruction keeps its mnemonic and so its flags, so overflow checks and
     conditional jumps behave exactly as before.

## Looking at the output

```text
setoc prog.seto --emit-asm -o prog.s       the assembly
setoc prog.seto --emit-ir  -o prog.s       the same, with `# regalloc:` comments naming which
                                           slot or global went into which register, and why
setoc prog.seto --dump-types -o prog.s     the assembly, with a `# types:` comment per declared variable:
                                           function, name, type, ownership kind (Owned, Ref, MutRef) and
                                           frame slot, plus the globals; `grep '^# types: main'` for yours
setoc prog.seto --emit-asm --no-opt        the code generator's own output, before the passes
SETOC_REGALLOC=0 setoc prog.seto ...       everything except register promotion
```

## How to add a pass

1. Put it in its own file in `compiler/src/` and call it from `optimize::run`, after the pass whose
   output it expects (the peephole optimizer matches `[rbp - N]` operands, so a pass that renames
   them goes after it).
2. Work on `lir::functions` ranges and `lir::parse_ins`; rewrite only the instructions you
   understand and copy every other line unchanged.
3. Be conservative: when an instruction is not on your whitelist, treat it as a barrier or skip the
   function. Add unit tests that feed assembly text in and compare the text that comes out.
4. The suite is the proof: `./x test` and `tests/run_modes.sh` (optimizer on and off must agree),
   `tests/asan.sh`, and the fuzzers in `tools/fuzz/`. `tests/runtime/` compiles the runtime with the
   same passes and is the first thing to break when a pass is wrong.

## What is not here yet

* **A checker that produces a typed program.** Types, ownership and `match` checks still run inside
  the code generator. Error messages and their line numbers depend on that traversal order, so a
  separate checker has to reproduce all of them.
* **A typed, three-address IR** between the checker and the backend, and IR-level optimizations on
  it (constant propagation, inlining, dead code across statements, removal of redundant drops).
* **A full register allocator.** Promotion gives each hot variable one register for the whole
  function; expression temporaries still flow through `rax`, `rcx` and the stack, and live ranges
  are not split.
