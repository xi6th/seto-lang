//! A typed three-address IR and its own back end, for numeric code.
//!
//! The code generator (`codegen.rs`) checks every function and emits stack-machine assembly. For a
//! function that only uses `i64`, `bool` and `f64` values, calls to other such functions, and the usual
//! control flow, this module builds a control-flow graph of three-address instructions from the
//! checked AST (inlining small callees), optimizes it, allocates registers with a linear scan and emits
//! x86-64 directly. The result replaces the stack-machine text of that function. A top-level `for` or
//! `while` loop of `main` over such variables gets the same treatment as a function of its own
//! (`compile_loop`). Anything outside the subset (heap values, other integer widths, `print`, classes,
//! ...) makes `compile` return `None` and the function keeps the code generator's output; the checker
//! has already accepted it either way, so every diagnostic is unchanged.
//!
//! * `lower.rs`: AST to IR, inlining, the eligibility test, and the semantics of each operator.
//! * `opt.rs`: propagation, folding, CSE, dead code, CFG simplification, loop rotation, loop-invariant
//!   code motion, block layout and the shrink-wrap plan.
//! * `alloc.rs`: liveness, live intervals and the linear-scan register allocator (general and SSE registers).
//! * `emit.rs`: x86-64 text with the same traps and messages as the stack-machine code.
//!
//! `SETOC_IR=0` turns the whole path off (to compare outputs); `--emit-ir` shows which functions
//! took it (`# seto-ir` marks them).

mod alloc;
mod emit;
mod lower;
mod mempromo;
mod opt;
mod range;
mod versioning;

use crate::parser::{Func, IntTy, Ty};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(true);

/// `--no-opt` / `SETOC_OPT=0` keep the stack-machine code of every function.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// The IR type of a Seto type, for the types the subset has.
pub fn to_t(t: &Ty) -> Option<T> {
    match t {
        Ty::Int(IntTy::I64) => Some(T::I64),
        Ty::Bool => Some(T::Bool),
        Ty::Float => Some(T::F64),
        _ => None,
    }
}

/// A virtual register. The parameters of the function are `0..nparams`.
pub type V = usize;

/// The two types the subset has. A `bool` is the integer 0 or 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum T {
    I64,
    Bool,
    /// An `f64`. Elsewhere in the compiler (calls, globals, the stack machine) it travels as its raw 64
    /// bits in an integer register; in the IR it lives in an SSE register (`xmm2`..`xmm15`) or a slot.
    F64,
}

/// `+ - * /` on `f64`: IEEE semantics, nothing traps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Val {
    V(V),
    Imm(i64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BinOp {
    /// `+`, `-`, `*`: trap on overflow in a checked build, wrap in a release build.
    Add,
    Sub,
    Mul,
    /// `+` that never traps (the counter of a `for` loop).
    AddW,
    /// `-` and `*` that cannot overflow (proved by `range.rs`) or are not checked: plain wrapping instructions.
    SubW,
    MulW,
    /// `//` and `%` of a value known to be non-negative by a positive constant (set by `range.rs`).
    UDiv,
    UMod,
    /// `//` and `%`: truncate toward zero; trap on a zero divisor.
    Div,
    Mod,
    And,
    Or,
    Xor,
    /// `<<` and arithmetic `>>`: a shift amount outside 0..64 traps (checked) or is masked (release).
    Shl,
    Shr,
}

impl BinOp {
    pub fn commutative(self) -> bool {
        matches!(self, BinOp::Add | BinOp::Mul | BinOp::AddW | BinOp::MulW | BinOp::And | BinOp::Or | BinOp::Xor)
    }
}

/// A signed comparison. Booleans are compared as the integers 0 and 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cc {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    /// Unsigned comparisons (`below`, `above`): the bounds check of an index.
    Ult,
    Ule,
    Ugt,
    Uge,
}

impl Cc {
    pub fn invert(self) -> Cc {
        match self {
            Cc::Eq => Cc::Ne,
            Cc::Ne => Cc::Eq,
            Cc::Lt => Cc::Ge,
            Cc::Ge => Cc::Lt,
            Cc::Gt => Cc::Le,
            Cc::Le => Cc::Gt,
            Cc::Ult => Cc::Uge,
            Cc::Uge => Cc::Ult,
            Cc::Ugt => Cc::Ule,
            Cc::Ule => Cc::Ugt,
        }
    }
    /// The comparison with its operands swapped: `a < b` is `b > a`.
    pub fn mirror(self) -> Cc {
        match self {
            Cc::Lt => Cc::Gt,
            Cc::Gt => Cc::Lt,
            Cc::Le => Cc::Ge,
            Cc::Ge => Cc::Le,
            Cc::Ult => Cc::Ugt,
            Cc::Ugt => Cc::Ult,
            Cc::Ule => Cc::Uge,
            Cc::Uge => Cc::Ule,
            c => c,
        }
    }
    pub fn holds(self, a: i64, b: i64) -> bool {
        match self {
            Cc::Eq => a == b,
            Cc::Ne => a != b,
            Cc::Lt => a < b,
            Cc::Gt => a > b,
            Cc::Le => a <= b,
            Cc::Ge => a >= b,
            Cc::Ult => (a as u64) < (b as u64),
            Cc::Ule => (a as u64) <= (b as u64),
            Cc::Ugt => (a as u64) > (b as u64),
            Cc::Uge => (a as u64) >= (b as u64),
        }
    }
    pub fn suffix(self) -> &'static str {
        match self {
            Cc::Eq => "e",
            Cc::Ne => "ne",
            Cc::Lt => "l",
            Cc::Gt => "g",
            Cc::Le => "le",
            Cc::Ge => "ge",
            Cc::Ult => "b",
            Cc::Ule => "be",
            Cc::Ugt => "a",
            Cc::Uge => "ae",
        }
    }
}

/// Which kind of memory a load or store touches. Accesses of different kinds never overlap (an object, a list's
/// header and the words of a list are separate allocations), which lets the optimizer keep a header or field word
/// in a register through a loop that only stores words of lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mem {
    /// The words of a class instance or an enum value (the variant number is at 24, fields from 32).
    Obj,
    /// The header of a list: length at 16, capacity at 24, address of the words at 40.
    ListHdr,
    /// The words of a list.
    ListData,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inst {
    Mov(V, Val),
    Bin(V, BinOp, Val, Val),
    /// `-x`: traps on `i64::MIN` in a checked build.
    Neg(V, Val),
    /// `~x`
    Compl(V, Val),
    /// `not x` on a bool.
    NotB(V, Val),
    Cmp(V, Cc, Val, Val),
    /// A call of a function with integer parameters (System V: rdi, rsi, rdx, rcx, r8, r9).
    Call(Option<V>, String, Vec<Val>),
    /// `d = a op b` on `f64` values.
    FBin(V, FOp, Val, Val),
    /// `-x` on an `f64` (flips the sign bit).
    FNeg(V, Val),
    /// `d = (a cc b)` on `f64` values as 0 or 1: every comparison with a NaN is false except `!=`.
    FCmp(V, Cc, Val, Val),
    /// `f64(x)` for an `i64` or a `bool`.
    CvtIF(V, Val),
    /// `d = (a % c == 0)` as 0 or 1, for a constant `c` that is not 0 or 1 (a multiply by the inverse of `c` and a
    /// compare, instead of a division).
    DivTest(V, Val, i64),
    /// `d = [base + idx*8 + off]`: a 64-bit word of an object, a string or a list (an `f64` destination is
    /// read with `movsd`). The pointer has been checked, so this cannot fault.
    Load(V, Val, Option<Val>, i64, Mem),
    /// `[base + idx*8 + off] = v`.
    Store(Val, Option<Val>, i64, Val, Mem),
    /// Read the 8-byte global `seto_g_<name>` (a top-level variable of `main`; only in outlined loops).
    GLoad(V, String),
    /// Write it.
    GStore(String, Val),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    Jmp(usize),
    /// Compare, then go to the first block when it holds and to the second when it does not.
    Br(Cc, Val, Val, usize, usize),
    /// The same on `f64` values, with the NaN rules of `FCmp`.
    FBr(Cc, Val, Val, usize, usize),
    Ret(Val),
    /// Stop the program with this message (an index into `IrFunc::msgs`), like `rt_die`.
    Trap(usize),
}

/// The two targets of a conditional branch.
pub fn br_targets(t: &Term) -> Option<(usize, usize)> {
    match t {
        Term::Br(_, _, _, a, b) | Term::FBr(_, _, _, a, b) => Some((*a, *b)),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub insts: Vec<Inst>,
    pub term: Term,
}

#[derive(Clone, Debug)]
pub struct IrFunc {
    pub sym: String,
    pub nparams: usize,
    pub blocks: Vec<Block>,
    pub nvregs: usize,
    /// The type of each virtual register (its register class: `F64` is an SSE register).
    pub vt: Vec<T>,
    /// Shrink-wrapping: the block at which the callee-saved registers are saved (everything reachable
    /// from it restores them before returning); `None` saves them in the prologue.
    pub wrap: Option<usize>,
    pub checked: bool,
    /// The texts of the `Term::Trap` messages.
    pub msgs: Vec<String>,
    /// Registers that always hold the address of a live object (never null): a load through one cannot fault,
    /// so it may be moved out of a loop.
    pub nonnull: std::collections::HashSet<V>,
}

/// What the program declares that the heap part of the IR needs to know (see `lower.rs`).
#[derive(Default)]
pub struct World {
    /// Class name -> fields; field `i` is the word at byte offset `32 + 8*i` of the object.
    pub structs: HashMap<String, Vec<(String, Ty)>>,
    /// Enum name -> variants and their payload types; the variant number is the word at offset 24 and
    /// payload `i` the word at `32 + 8*i`.
    pub enums: HashMap<String, Vec<(String, Vec<Ty>)>>,
    /// (class, method name) -> the key of the method in `Env::calls`; only methods called directly
    /// (no subclass can override them).
    pub methods: HashMap<(String, String), String>,
    /// (class, name): reading it runs a `@property`, so it is not a field.
    pub props: std::collections::HashSet<(String, String)>,
    /// For an outlined loop: the heap-typed top-level variables of `main` (read through their globals).
    pub hglobals: HashMap<String, Ty>,
    /// Those of them known to be assigned when the loop starts (so no check for "used before assignment").
    pub assigned: std::collections::HashSet<String>,
}

/// Can the IR hold a pointer to a value of this (borrowed) type?
pub fn heap_ok(t: &Ty, w: &World) -> bool {
    match t {
        Ty::Named(n) => w.structs.contains_key(n) || w.enums.contains_key(n),
        // a list of words, or of objects (whose items can be borrowed but not replaced)
        Ty::List(e) => to_t(e).is_some() || matches!(&**e, Ty::Named(n) if w.structs.contains_key(n) || w.enums.contains_key(n)),
        _ => false,
    }
}

/// The register class of a parameter and, for a borrowed heap value, the type it points to.
pub fn param_t(t: &Ty, w: &World) -> Option<(T, Option<Ty>)> {
    match t {
        Ty::Ref(inner) | Ty::MutRef(inner) if heap_ok(inner, w) => Some((T::I64, Some((**inner).clone()))),
        _ => to_t(t).map(|t| (t, None)),
    }
}

/// What a callable function looks like to the IR.
#[derive(Clone, Debug)]
pub struct CallSig {
    pub sym: String,
    pub params: Vec<T>,
    /// For a borrowed heap parameter, the type it points to.
    pub ptys: Vec<Option<Ty>>,
    /// A method (called as `recv.name(...)`, never as a plain function).
    pub method: bool,
    pub ret: Option<T>,
    /// The checked body of the function, when the IR may inline it at a call site.
    pub body: Option<std::rc::Rc<Func>>,
}

pub struct Env<'a> {
    pub checked: bool,
    pub sym: &'a str,
    pub calls: &'a HashMap<String, CallSig>,
    /// For an outlined top-level loop: the top-level variables of `main` of IR type that the loop
    /// may read and write (as globals). Empty for an ordinary function.
    pub outer: &'a HashMap<String, T>,
    /// For an outlined loop: top-level variables of `main` that are known to hold this integer when the loop starts.
    pub init: &'a HashMap<String, i64>,
    pub world: &'a World,
}

pub struct Compiled {
    pub text: String,
    /// The messages of the `Trap` terminators: the text refers to them as `.LCMSG_<k>_`.
    pub msgs: Vec<String>,
    pub needs_ovf: bool,
    pub needs_div0: bool,
}

/// The assembly text of `f` when it is in the subset, else `None`. The text contains the
/// placeholders `.LCOVF` and `.LCDIV0`, the string literals of the two trap messages, which the
/// caller replaces (the flags say which ones the text uses).
pub fn compile(f: &Func, env: &Env) -> Option<Compiled> {
    if !ENABLED.load(Ordering::Relaxed) || std::env::var("SETOC_IR").is_ok_and(|v| v == "0") {
        return None;
    }
    let mut ir = lower::lower(f, env)?;
    opt::optimize(&mut ir, env.init);
    if std::env::var("SETOC_IR_DUMP").is_ok() {
        eprintln!("== {} after\n{}nonnull {:?}", env.sym, dump(&ir), ir.nonnull);
    }
    let alloc = alloc::allocate(&ir);
    Some(emit::emit(&ir, &alloc))
}

/// The text of a top-level `for`/`while` statement of `main` as a function of its own (no parameters,
/// no result), or `None` when the loop is outside the subset. The loop reads and writes the
/// top-level variables listed in `env.outer` through their globals: each is loaded once on entry and
/// stored once on exit, and lives in a register in between. Also returns the names of the globals
/// it touches.
pub fn compile_loop(s: &crate::parser::Stmt, env: &Env) -> Option<(Compiled, Vec<String>)> {
    if !ENABLED.load(Ordering::Relaxed) || std::env::var("SETOC_IR").is_ok_and(|v| v == "0") {
        return None;
    }
    let (mut ir, touched) = lower::lower_loop(s, env)?;
    if std::env::var("SETOC_IR_DUMP").is_ok() {
        eprintln!("== {} before\n{}nonnull {:?}", env.sym, dump(&ir), ir.nonnull);
    }
    opt::optimize(&mut ir, env.init);
    if std::env::var("SETOC_IR_DUMP").is_ok() {
        eprintln!("== {} after\n{}nonnull {:?}", env.sym, dump(&ir), ir.nonnull);
    }
    let alloc = alloc::allocate(&ir);
    Some((emit::emit(&ir, &alloc), touched))
}

/// A readable dump of the IR (for tests and debugging).
pub fn dump(f: &IrFunc) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for (i, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(s, "b{i}:");
        for x in &b.insts {
            let _ = writeln!(s, "    {x:?}");
        }
        let _ = writeln!(s, "    {:?}", b.term);
    }
    s
}
