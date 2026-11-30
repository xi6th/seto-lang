//! Type-checks, checks ownership, and emits x86-64 assembly (GNU as, Intel syntax, System V ABI).
//!
//! Every expression leaves its result in rax. Each function has its own locals at
//! [rbp - 8*(slot+1)]; arguments arrive in rdi, rsi, rdx, rcx, r8, r9.
//!
//! Ownership (a small Rust-like model):
//! * `str` and `list[T]` are heap values with exactly one owner. Using a variable by value (assigning
//!   it, passing it to a by-value parameter, returning it, putting it in a list) *moves* it: the slot
//!   is nulled and the compiler rejects any later use. A moved-from slot is null, so dropping it is a
//!   no-op, which makes conditional moves safe without drop flags.
//! * Everything else (calls like `len(x)`, `print(x)`, `x == y`, `x[i]`, `ref[T]` arguments) only
//!   borrows. Borrows are second-class: they exist as `ref[T]` / `mut[T]` parameters and as `for`
//!   loop variables, never stored or returned, so no lifetime analysis is needed.
//! * Blocks are scopes: owned variables are dropped when their block ends, temporaries at the end of
//!   the statement, everything left at function exit.

mod concurrency;
mod closures;
mod dict;
mod fstring;
mod generics;
mod intrinsics;
mod numeric;
mod parallel;
mod parcheck;
mod rtglobals;
mod spawncheck;
mod stdlib;
mod tuples;
mod types;

use crate::parser::{Expr, Func, IntTy, Op, Program, Stmt, Ty, TypeDef, TypeKind};
use numeric::{is_literal_expr, op_symbol};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

/// `__name` (but not a dunder like `__init__`): internal to the file that defines it.
pub(crate) fn is_private_name(n: &str) -> bool {
    n.starts_with("__") && !n.ends_with("__")
}

#[derive(Clone)]
struct Sig {
    sym: String,
    params: Vec<Ty>, // may contain Ty::Ref / Ty::MutRef
    names: Vec<String>,
    defaults: Vec<Option<Expr>>,
    ret: Option<Ty>,
    vslot: Option<usize>, // call through this vtable slot instead of directly
    islot: Option<(String, usize)>, // call through a protocol's method table: (protocol, slot)
    init_call: bool, // call the object's own __init__ through its descriptor (cls(...) in a classmethod)
}

struct Builtin {
    name: &'static str,
    sym: &'static str,
    params: &'static [Ty],
    refs: &'static [bool], // which parameters are borrowed rather than moved in
    ret: Option<Ty>,
}

const BUILTINS: &[Builtin] = &[
    Builtin { name: "tcp_open", sym: "rt_tcp_open", params: &[Ty::Str, Ty::INT], refs: &[true, false], ret: Some(Ty::Bool) },
    Builtin { name: "sleep_ms", sym: "rt_sleep_ms", params: &[Ty::INT], refs: &[false], ret: None },
    Builtin { name: "panic", sym: "rt_panic", params: &[Ty::Str], refs: &[true], ret: None },
];

/// Built-ins that accept several argument types; handled in `convert`.
const CONVERSIONS: [&str; 4] = ["float", "f64", "str", "len"];

/// `len`, `str`, `f64(x)` and the integer casts `i32(x)`, `u8(x)`, `int(x)` and so on.
fn is_conversion(name: &str) -> bool {
    CONVERSIONS.contains(&name) || IntTy::from_name(name).is_some()
}

const ARG_REGS: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];

/// How a variable holds its value.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Owned,
    Ref,    // shared borrow: reading only
    MutRef, // exclusive borrow: may be modified in place, not replaced
}

#[derive(Clone)]
struct Var {
    slot: usize,
    ty: Ty,
    kind: Kind,
    /// A variable captured by the closure being compiled: its value lives in the closure's
    /// environment object (held in `slot`) at this byte offset.
    env: Option<usize>,
    /// May the closure assign it (declared `nonlocal`)?
    assignable: bool,
}

/// What a lowered expression's result is, ownership-wise.
enum Own {
    /// A plain word (integers, floats, bools): copying it is free.
    Value,
    /// A heap value nobody owns yet: a fresh result, or an immortal literal.
    Owned,
    /// A pointer into something that stays alive elsewhere (a borrowed parameter, a list item).
    Borrowed,
    /// The current value of an owned variable; using it by value moves it out.
    Place { name: String, loc: String },
}

/// The function currently being generated.
struct Cur {
    sym: String,
    ret: Option<Ty>,
    is_main: bool,
    cls: Option<String>, // inside a @classmethod: the class that `cls` stands for
    owner: Option<String>, // the class a method belongs to (for super())
    closure: bool,         // compiling the body of a lambda or nested def
}

/// A top-level loop of `main` compiled by the IR back end. The stack-machine text stays in `main`
/// (behind a marker) until the whole program is known: the loop keeps its variables in registers
/// between a load and a store of their globals, which is only invisible when no other function
/// mentions them.
struct Outline {
    orig: String,
    call: String,
    func: String,
    globals: Vec<String>,
    /// Heap-typed variables the loop only reads (the pointer): another loop may read them too.
    read_only: Vec<String>,
}

/// Does `text` mention the symbol `sym` (and not a longer name that starts with it)?
fn mentions_symbol(text: &str, sym: &str) -> bool {
    let mut from = 0;
    while let Some(i) = text[from..].find(sym) {
        let end = from + i + sym.len();
        if !text[end..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            return true;
        }
        from = end;
    }
    false
}

pub struct Gen {
    body: String,
    strings: Vec<String>,
    vars: HashMap<String, Var>,        // variables visible right now
    scopes: Vec<Vec<String>>,          // names declared per open block (scopes[0] = function level)
    globals: BTreeMap<String, Ty>,     // top-level variables of main, stored in .bss
    global_order: Vec<String>,         // ... in the order they were first assigned (dropped in reverse)
    global_decl: HashSet<String>,      // names declared `global` in the current function
    library_call: bool,                // the compiler itself is calling a library constructor (spawn making a Task)
    loops: Vec<(String, String, usize)>, // (continue label, break label, scope depth of the body) of enclosing loops
    loop_borrows: Vec<String>,         // variables a running `for` loop is iterating over
    sigs: HashMap<String, Sig>,
    ir_bodies: HashMap<String, std::rc::Rc<Func>>, // plain functions the IR back end may inline
    main_consts: HashMap<String, i64>, // top-level variables of main that hold a known integer right now (see `stmt`)
    main_assigned: HashSet<String>,    // top-level variables of main that have certainly been assigned by now (see `stmt`)
    outlines: Vec<Outline>,            // top-level loops of main that the IR back end compiled as functions of their own
    types: HashMap<String, TypeDef>,   // classes and enums
    prop_getters: HashSet<String>,     // "Type.name" of every @property
    prop_setters: HashSet<String>,     // "Type.name" of every @name.setter
    vt_layout: HashMap<String, Vec<String>>, // virtual methods of each class, by slot (parent's first)
    has_children: HashSet<String>,     // classes that some other class inherits from
    topo: Vec<String>,                 // classes with parents before children
    generic_types: HashMap<String, TypeDef>,   // templates: class Box[T], enum Option[T]
    generic_funcs: HashMap<String, Func>,      // templates: def first[T](...)
    generic_methods: HashMap<String, Vec<Func>>, // the methods of each generic class
    pending: Vec<Func>,                // instantiated functions still to compile
    required: HashSet<String>,         // "Proto.method" of protocol methods without a body
    closure_info: HashMap<String, closures::ClosureInfo>, // what each lambda / nested def captures
    fn_values: std::collections::BTreeSet<String>, // functions used as values (they need a thunk and a static object)
    closure_borrow: bool,              // the lambda being lowered is a ref[Callable] argument: borrow, do not move
    cls_builders: HashSet<String>,     // "Owner.method" of classmethods that build instances with cls(...)
    generic_parents: HashSet<String>,  // names that some class (possibly generic) inherits from
    prepared: HashSet<String>,         // classes whose fields and constructor are settled
    defers: Vec<concurrency::Deferred>, // `defer`s of the current function, run in its epilogue
    zero_slots: Vec<usize>,            // non-owned slots that must start out as 0 (defer flags)
    checked: bool,                     // overflow checks on (debug, the default) or wrapping (--release)
    ovf_used: bool,                    // the current function jumps to its overflow stub
    ovf_msg: Option<usize>,
    /// Compiling a runtime source: the low-level layer is on, `main` is not emitted, integer types
    /// mix freely and `@export` / `@extern` name machine-code symbols (docs/RUNTIME.md).
    runtime: bool,
    externs: HashSet<String>, // functions declared `@extern`: another object provides them
    exports: Vec<String>,     // symbols of `@export` functions, made global
    rt_data: String,          // initialized data of a runtime source's constant globals and tables
    cur: Cur,
    var_log: Vec<String>, // `--dump-types`: one line per declared variable
    labels: usize,
    depth: usize, // 8-byte temporaries currently pushed (for 16-byte call alignment)
    nslots: usize,
    owned_slots: Vec<usize>, // slots that may hold an owned heap value (dropped at function exit)
    moved: HashMap<String, usize>, // variables moved out so far (flow-sensitive), with the line
    diverged: bool,                // the current block ended in return/break/continue
    temps: Vec<usize>,             // slots holding temporaries to drop at the end of the statement
    back: HashMap<String, usize>,  // moved-sets seen at `continue` in the loop being compiled
    brk: HashMap<String, usize>,   // moved-sets seen at `break`
}

type R<T> = Result<T, String>;

static DUMP_TYPES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--dump-types`: have the code generator report the type and ownership kind of every variable it
/// declares, as `# types:` comment lines at the top of the assembly.
pub fn set_dump_types(on: bool) {
    DUMP_TYPES.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn always_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return(..)) => true,
        Some(Stmt::If(_, t, e, _)) => !e.is_empty() && always_returns(t) && always_returns(e),
        Some(Stmt::Match(_, arms, _)) => !arms.is_empty() && arms.iter().all(|a| always_returns(&a.body)),
        Some(Stmt::Expr(Expr::Call(name, _, _))) => name == "panic" || name == "exit",
        _ => false,
    }
}

fn expr_line(e: &Expr) -> usize {
    match e {
        Expr::Var(_, l)
        | Expr::Not(_, l)
        | Expr::Neg(_, l)
        | Expr::Compl(_, l)
        | Expr::Logic(_, _, _, l)
        | Expr::Bin(_, _, _, l)
        | Expr::Call(_, _, l)
        | Expr::Slice(_, _, _, l)
        | Expr::Index(_, _, l)
        | Expr::Field(_, _, l)
        | Expr::Tuple(_, l)
        | Expr::FString(_, l)
        | Expr::Kw(_, _, l)
        | Expr::Lambda(_, _, l)
        | Expr::CallValue(_, _, l)
        | Expr::List(_, l)
        | Expr::Dict(_, l)
        | Expr::Method(_, _, _, l) => *l,
        _ => 0,
    }
}

/// The variable at the root of `x`, `x[i]`, `x[i][j]`.
fn root_var(e: &Expr) -> Option<&str> {
    match e {
        Expr::Var(n, _) => Some(n),
        Expr::Index(obj, _, _) | Expr::Field(obj, _, _) => root_var(obj),
        _ => None,
    }
}

fn split_ref(t: &Ty) -> (Kind, Ty) {
    match t {
        Ty::Ref(i) => (Kind::Ref, (**i).clone()),
        Ty::MutRef(i) => (Kind::MutRef, (**i).clone()),
        t => (Kind::Owned, t.clone()),
    }
}

struct Snapshot {
    len: usize,
    depth: usize,
    moved: HashMap<String, usize>,
    temps: Vec<usize>,
    diverged: bool,
    loops: Vec<(String, String, usize)>,
    loop_borrows: Vec<String>,
    scopes: Vec<Vec<String>>,
    back: HashMap<String, usize>,
    brk: HashMap<String, usize>,
}

impl Gen {
    pub fn new(checked: bool) -> Self {
        Gen {
            checked,
            ovf_used: false,
            ovf_msg: None,
            body: String::new(),
            strings: Vec::new(),
            vars: HashMap::new(),
            scopes: Vec::new(),
            globals: BTreeMap::new(),
            global_order: Vec::new(),
            global_decl: HashSet::new(),
            library_call: false,
            loops: Vec::new(),
            loop_borrows: Vec::new(),
            sigs: HashMap::new(),
            ir_bodies: HashMap::new(),
            main_consts: HashMap::new(),
            main_assigned: HashSet::new(),
            outlines: Vec::new(),
            types: HashMap::new(),
            prop_getters: HashSet::new(),
            prop_setters: HashSet::new(),
            vt_layout: HashMap::new(),
            has_children: HashSet::new(),
            topo: Vec::new(),
            generic_types: HashMap::new(),
            generic_funcs: HashMap::new(),
            generic_methods: HashMap::new(),
            pending: Vec::new(),
            required: HashSet::new(),
            closure_info: HashMap::new(),
            fn_values: std::collections::BTreeSet::new(),
            closure_borrow: false,
            cls_builders: HashSet::new(),
            generic_parents: HashSet::new(),
            prepared: HashSet::new(),
            defers: Vec::new(),
            zero_slots: Vec::new(),
            runtime: false,
            externs: HashSet::new(),
            exports: Vec::new(),
            rt_data: String::new(),
            cur: Cur { sym: String::new(), ret: None, is_main: true, cls: None, owner: None, closure: false },
            var_log: Vec::new(),
            labels: 0,
            depth: 0,
            nslots: 0,
            owned_slots: Vec::new(),
            moved: HashMap::new(),
            diverged: false,
            temps: Vec::new(),
            back: HashMap::new(),
            brk: HashMap::new(),
        }
    }

    /// Compile a runtime source instead of a program: wrapping arithmetic, the low-level layer,
    /// no `main`, symbols named by `@export` / `@extern`.
    pub fn runtime(mut self) -> Self {
        self.runtime = true;
        self.checked = false;
        self
    }

    pub fn compile(mut self, prog: &Program) -> R<String> {
        if !self.runtime {
            spawncheck::check(prog)?;
            parcheck::check(prog)?;
        }
        // Pass 1a: register the classes and enums. Generic ones are templates, set aside until used.
        let mut concrete: Vec<TypeDef> = Vec::new();
        for td in &prog.types {
            let reserved = ["print", "list", "str", "bool", "float", "ref", "mut", "tuple", "Enum", "None"];
            if reserved.contains(&td.name.as_str()) || is_conversion(&td.name) || BUILTINS.iter().any(|b| b.name == td.name) {
                return Err(format!("line {}: '{}' is a built-in name and cannot be used for a class", td.line, td.name));
            }
            if self.types.contains_key(&td.name) || self.generic_types.contains_key(&td.name) {
                return Err(format!("line {}: '{}' is already defined", td.line, td.name));
            }
            if td.generics.is_empty() {
                self.types.insert(td.name.clone(), td.clone());
                concrete.push(td.clone());
            } else {
                self.generic_types.insert(td.name.clone(), td.clone());
            }
        }
        let mut plain: Vec<Func> = Vec::new();
        for td in &prog.types {
            for b in &td.bases {
                self.generic_parents.insert(b.split('[').next().unwrap_or(b).to_string());
            }
        }
        for n in self.generic_parents.clone() {
            // Calls on a class that has subclasses must be virtual, even when a generic subclass is
            // only instantiated later.
            if matches!(self.types.get(&n).map(|t| &t.kind), Some(crate::parser::TypeKind::Struct(_))) {
                self.has_children.insert(n);
            }
        }
        for f in &prog.funcs {
            if f.generics.is_empty() && f.method_generics.is_empty() {
                plain.push(f.clone());
            } else if let Some((owner, _)) = f.name.split_once('.') {
                if self.generic_types.contains_key(owner) {
                    self.generic_methods.entry(owner.to_string()).or_default().push(f.clone());
                } else {
                    // A method with type parameters of its own, in an ordinary class.
                    let mut g = f.clone();
                    g.generics = f.method_generics.clone();
                    self.generic_funcs.insert(f.name.clone(), g);
                }
            } else if self.generic_funcs.insert(f.name.clone(), f.clone()).is_some() {
                return Err(format!("line {}: function '{}' is already defined", f.line, f.name));
            }
        }
        // Applications such as Box[i64] in field types become instances.
        for td in &concrete {
            let kind = match &td.kind {
                crate::parser::TypeKind::Struct(f) => {
                    let mut out = Vec::new();
                    for (n, t) in f {
                        out.push((n.clone(), self.resolve_ty(t, td.line)?));
                    }
                    crate::parser::TypeKind::Struct(out)
                }
                crate::parser::TypeKind::Enum(vs) => {
                    let mut out = Vec::new();
                    for (n, ts) in vs {
                        let mut payload = Vec::new();
                        for t in ts {
                            payload.push(self.resolve_ty(t, td.line)?);
                        }
                        out.push((n.clone(), payload));
                    }
                    crate::parser::TypeKind::Enum(out)
                }
                crate::parser::TypeKind::Protocol(m) => crate::parser::TypeKind::Protocol(m.clone()),
            };
            self.types.get_mut(&td.name).unwrap().kind = kind;
        }
        self.resolve_bases(&mut concrete)?;
        self.check_hierarchy(&concrete)?;
        for td in &concrete {
            if td.defaults.iter().flatten().any(|d| !self.is_const_default(d)) {
                return Err(format!("line {}: a field default in '{}' must be a constant", td.line, td.name));
            }
            let tys: Vec<Ty> = match &self.types[&td.name].kind {
                crate::parser::TypeKind::Struct(f) => f.iter().map(|f| f.1.clone()).collect(),
                crate::parser::TypeKind::Enum(vs) => vs.iter().flat_map(|v| v.1.iter().cloned()).collect(),
                crate::parser::TypeKind::Protocol(_) => Vec::new(),
            };
            for t in &tys {
                self.check_type(t, td.line)?;
            }
        }
        // Pass 1b: collect signatures so functions can be called before they are defined.
        let mut funcs: Vec<Func> = plain.iter().map(types::normalize_special).collect();
        for f in funcs.iter_mut() {
            for p in f.params.iter_mut() {
                p.1 = self.resolve_ty(&p.1, f.line)?;
            }
            if let Some(r) = f.ret.take() {
                f.ret = Some(self.resolve_ty(&r, f.line)?);
            }
        }
        for f in &funcs {
            if self.types.contains_key(&f.name) || self.generic_types.contains_key(&f.name) {
                return Err(format!("line {}: '{}' is already a class", f.line, f.name));
            }
            let link = f.decorators.iter().find_map(|d| {
                d.strip_prefix("export:").map(|s| (true, s)).or_else(|| d.strip_prefix("extern:").map(|s| (false, s)))
            });
            if link.is_some() && !self.runtime {
                return Err(format!("line {}: @export and @extern are only for the runtime's own sources", f.line));
            }
            if self.runtime && intrinsics::is_low_level(&f.name) {
                return Err(format!("line {}: '{}' is a low-level built-in and cannot be redefined", f.line, f.name));
            }
            if f.name == "print"
                || f.name == "isinstance"
                || f.name == "move"
                || f.name == "spawn"
                || f.name == "defer"
                || stdlib::std_sig(&f.name).is_some()
                || stdlib::is_std_special(&f.name)
                || is_conversion(&f.name)
                || BUILTINS.iter().any(|b| b.name == f.name)
            {
                return Err(format!("line {}: '{}' is a built-in and cannot be redefined", f.line, f.name));
            }
            self.register_sig(f)?;
            if !self.runtime && link.is_none() {
                self.ir_bodies.insert(f.name.clone(), std::rc::Rc::new(f.clone()));
            }
            if let Some((export, sym)) = link {
                self.sigs.get_mut(&f.name).expect("just registered").sym = sym.to_string();
                if export {
                    self.exports.push(sym.to_string());
                } else {
                    self.externs.insert(f.name.clone());
                }
            }
            if f.decorators.iter().any(|d| d == "required") {
                self.required.insert(f.name.clone());
            }
            if f.decorators.iter().any(|d| d == "classmethod") && generics::body_mentions(f, "cls") {
                self.cls_builders.insert(f.name.clone());
            }
        }

        self.register_methods(&funcs)?;
        self.prepare_classes(&funcs)?;
        self.build_vtables(&funcs)?;
        self.check_declared_traits()?;

        // Pass 2: generate code.
        // `main` goes first: its top-level variables are the globals that functions may read.
        let mut text = String::new();
        if self.runtime {
            self.runtime_globals(&prog.main)?;
        } else {
            let main = Func { name: "main".into(), params: vec![], defaults: vec![], generics: vec![], bounds: vec![], method_generics: vec![], decorators: vec![], ret: None, body: prog.main.clone(), line: 0 };
            text.push_str(&self.emit_function("main", &main, true)?);
        }
        let main_len = text.len();
        for f in &funcs {
            if self.required.contains(&f.name) || self.externs.contains(&f.name) {
                continue; // a protocol's required method has no body; an extern is defined elsewhere
            }
            text.push_str(&self.function(f)?);
        }
        while let Some(f) = self.pending.pop() {
            text.push_str(&self.function(&f)?);
        }

        // Top-level variables are dropped in reverse order of declaration, like locals.
        let drops: String = self
            .global_order
            .iter()
            .rev()
            .filter(|n| self.globals[*n].is_heap())
            .map(|n| format!("    mov rdi, [rip + {}]\n    call rt_drop\n", Self::global_sym(n)))
            .collect();
        let marker = "    #GLOBALS#\n";
        let main_len = if self.runtime { main_len } else { main_len - marker.len() + drops.len() }; // the drops grew main
        let mut text = text.replace(marker, &drops);
        text.push_str(&self.fn_value_text());
        text = self.place_outlines(text, main_len);
        let mut descriptors = self.descriptor_text();
        descriptors.push_str(&self.fn_value_data());

        let mut out = String::new();
        for line in &self.var_log {
            out.push_str(line);
            out.push('\n');
        }
        for (name, ty) in &self.globals {
            if DUMP_TYPES.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = writeln!(out, "# types: global {name}: {ty}");
            }
        }
        out.push_str(".intel_syntax noprefix\n.section .rodata\n");
        for (i, s) in self.strings.iter().enumerate() {
            let _ = write!(out, ".balign 8\n.LC{i}:\n    .quad -1, 1, {}\n    .ascii \"", s.len());
            for b in s.bytes() {
                if b.is_ascii_graphic() && b != b'"' && b != b'\\' || b == b' ' {
                    out.push(b as char);
                } else {
                    let _ = write!(out, "\\{:03o}", b);
                }
            }
            out.push_str("\"\n    .byte 0\n");
        }
        out.push_str(&descriptors);
        out.push_str(".text\n");
        if !self.runtime {
            out.push_str(".globl main\n");
        }
        for sym in &self.exports {
            let _ = writeln!(out, ".globl {sym}");
        }
        out.push_str(&text);
        if self.runtime {
            out.push_str(".data\n.balign 8\n");
            out.push_str(&self.rt_data);
            for name in self.globals.keys() {
                if !self.rt_data.contains(&format!("{}:", Self::global_sym(name))) {
                    let _ = writeln!(out, "{}:\n    .zero 8", Self::global_sym(name)); // declared by `global` in a function
                }
            }
            out.push_str(".text\n");
        } else if !self.globals.is_empty() {
            out.push_str(".bss\n.balign 8\n");
            for name in self.globals.keys() {
                let _ = writeln!(out, "{}:\n    .zero 8", Self::global_sym(name));
            }
            out.push_str(".text\n");
        }
        out.push_str(".section .note.GNU-stack,\"\",@progbits\n");
        Ok(out)
    }

    /// Resolve the markers of outlined loops: a loop becomes a call of its own function when nothing
    /// outside `main` mentions the globals it touches, and keeps its stack-machine text otherwise.
    fn place_outlines(&mut self, mut text: String, main_len: usize) -> String {
        let outlines = std::mem::take(&mut self.outlines);
        let mut extra = String::new();
        let others = text[main_len..].to_string(); // everything but main
        for (k, o) in outlines.into_iter().enumerate() {
            let marker = format!("    #OUTLINE{k}#\n");
            // Another outlined loop may use the same globals: each loads them on entry and stores them on exit, and
            // the loops never run at the same time. A function that `main` calls may not (it could run in the middle
            // of this loop and see a stale value), so only the functions of the program count here.
            let shared = o.globals.iter().chain(&o.read_only).any(|g| mentions_symbol(&others, &Self::global_sym(g)));
            if shared {
                if std::env::var("SETOC_IR_DEBUG").is_ok() {
                    eprintln!("loop {k} not outlined: a function shares {:?} / {:?}", o.globals, o.read_only);
                }
                text = text.replace(&marker, &o.orig);
            } else {
                text = text.replace(&marker, &o.call);
                extra.push_str(&o.func);
            }
        }
        text.push_str(&extra);
        text
    }

    fn function(&mut self, f: &Func) -> R<String> {
        if matches!(f.ret, Some(Ty::Ref(_) | Ty::MutRef(_))) {
            return Err(format!("line {}: '{}' cannot return a reference; return an owned value (use .clone())", f.line, f.name));
        }
        let sym = self.sigs[&f.name].sym.clone();
        self.emit_function(&sym, f, false)
    }

    fn emit_function(&mut self, sym: &str, f: &Func, is_main: bool) -> R<String> {
        self.body.clear();
        self.vars.clear();
        self.scopes = vec![Vec::new()];
        self.depth = 0;
        self.global_decl.clear();
        self.loops.clear();
        self.loop_borrows.clear();
        self.ovf_used = false;
        self.nslots = 0;
        self.owned_slots.clear();
        self.moved.clear();
        self.diverged = false;
        self.temps.clear();
        self.back.clear();
        self.brk.clear();
        self.defers.clear();
        self.zero_slots.clear();
        let cls = f
            .decorators
            .iter()
            .any(|d| d == "classmethod")
            .then(|| f.name.split('.').next().unwrap_or("").to_string());
        let owner = f.name.split_once('.').map(|x| x.0.to_string());
        let closure = self.closure_info.get(&f.name).cloned();
        self.cur = Cur { sym: sym.to_string(), ret: f.ret.clone(), is_main, cls, owner, closure: closure.is_some() };

        let is_classmethod = f.decorators.iter().any(|d| d == "classmethod");
        if is_classmethod {
            self.declare_var("$cls", Ty::INT, Kind::Owned); // the class it was called on
        }
        let nparams = f.params.len() + usize::from(is_classmethod);
        for (name, ty) in &f.params {
            let (kind, inner) = split_ref(ty);
            self.declare_var(name, inner, kind);
        }
        if let Some(info) = closure {
            // What the closure captured is read from its environment object (parameter slot 0).
            for c in info.captures {
                self.vars.insert(c.name, Var { slot: 0, ty: c.ty, kind: c.kind, env: Some(c.off), assignable: c.assignable });
            }
        }
        if f.ret.is_some() && !always_returns(&f.body) {
            return Err(format!("line {}: function '{}' may end without returning a value", f.line, f.name));
        }
        for s in &f.body {
            self.stmt(s)?;
        }
        // Deferred calls run after the return value is saved and before locals are dropped.
        let body_text = std::mem::take(&mut self.body);
        let has_defers = !self.defers.is_empty();
        self.emit_defers()?;
        let defer_text = std::mem::take(&mut self.body);

        // Whatever is still owned (parameters, locals, temporaries) is dropped on the way out,
        // in reverse order of declaration. Moved-from and already-dropped slots are null.
        let ret_slot = if self.owned_slots.is_empty() && !has_defers { None } else { Some(self.new_slot()) };
        let frame = (self.nslots * 8).div_ceil(16) * 16;
        let mut out = String::new();
        let _ = writeln!(out, "{sym}:\n    push rbp\n    mov rbp, rsp");
        if frame > 0 {
            let _ = writeln!(out, "    sub rsp, {frame}");
        }
        for (i, reg) in ARG_REGS.iter().enumerate().take(nparams) {
            let _ = writeln!(out, "    mov {}, {reg}", Self::slot_addr(i));
        }
        for &slot in self.owned_slots.iter().filter(|&&s| s >= nparams) {
            let _ = writeln!(out, "    mov qword ptr {}, 0", Self::slot_addr(slot));
        }
        for &slot in &self.zero_slots {
            let _ = writeln!(out, "    mov qword ptr {}, 0", Self::slot_addr(slot));
        }
        out.push_str(&body_text);
        let _ = writeln!(out, ".Lret_{sym}:");
        if is_main {
            out.push_str("    call rt_wait_all\n"); // threads still running finish before anything is freed
        }
        if let Some(r) = ret_slot {
            let _ = writeln!(out, "    mov {}, rax", Self::slot_addr(r));
            out.push_str(&defer_text);
            for &slot in self.owned_slots.iter().rev() {
                let _ = writeln!(out, "    mov rdi, {}\n    call rt_drop", Self::slot_addr(slot));
            }
            let _ = writeln!(out, "    mov rax, {}", Self::slot_addr(r));
        }
        if is_main {
            out.push_str("    #GLOBALS#\n    xor eax, eax\n");
        }
        out.push_str("    leave\n    ret\n");
        if self.ovf_used {
            // Reached by a jump from anywhere in the function, so the stack alignment is unknown.
            let msg = match self.ovf_msg {
                Some(m) => m,
                None => {
                    let m = self.str_lit("integer overflow");
                    self.ovf_msg = Some(m);
                    m
                }
            };
            let _ = writeln!(out, ".Lovf_{sym}:\n    and rsp, -16\n    lea rdi, [rip + .LC{msg}]\n    call rt_die");
        }
        // The function is checked and emitted. When it is pure integer code, the IR back end
        // (compiler/src/ir/) replaces the stack-machine text with register-allocated code.
        if !is_main && !self.runtime {
            if let Some(text) = self.ir_function(f, sym) {
                return Ok(text);
            }
        }
        Ok(out)
    }

    /// The text of `f` from the IR back end, or `None` when `f` is outside its subset.
    fn ir_function(&mut self, f: &Func, sym: &str) -> Option<String> {
        if self.closure_info.contains_key(&f.name) || self.sigs.get(&f.name).map(|s| s.sym.as_str()) != Some(sym) {
            return None;
        }
        let world = self.ir_world(false);
        let calls = self.ir_calls(&world);
        let outer = HashMap::new();
        let init = HashMap::new();
        let env = crate::ir::Env { checked: self.checked, sym, calls: &calls, outer: &outer, init: &init, world: &world };
        let c = crate::ir::compile(f, &env)?;
        Some(self.finish_ir(c))
    }

    /// Fill in the trap-message literals of IR text.
    fn finish_ir(&mut self, c: crate::ir::Compiled) -> String {
        let mut text = c.text;
        for (k, m) in c.msgs.iter().enumerate() {
            let lit = self.str_lit(m);
            text = text.replace(&format!(".LCMSG_{k}_"), &format!(".LC{lit}"));
        }
        if c.needs_ovf {
            let m = match self.ovf_msg {
                Some(m) => m,
                None => {
                    let m = self.str_lit("integer overflow");
                    self.ovf_msg = Some(m);
                    m
                }
            };
            text = text.replace(".LCOVF", &format!(".LC{m}"));
        }
        if c.needs_div0 {
            let m = self.str_lit("integer division or modulo by zero");
            text = text.replace(".LCDIV0", &format!(".LC{m}"));
        }
        text
    }

    /// The functions the IR back end may call directly: plain functions whose parameters and result
    /// are `i64` or `bool`, under a name that no special form of the language claims first (see
    /// `call_named`).
    fn ir_calls(&self, world: &crate::ir::World) -> HashMap<String, crate::ir::CallSig> {
        let mut calls = HashMap::new();
        let method_keys: HashSet<&String> = world.methods.values().collect();
        for (name, sig) in &self.sigs {
            let is_method = method_keys.contains(name);
            let special = matches!(
                name.as_str(),
                "isinstance" | "spawn" | "move" | "Some" | "Ok" | "Err" | "cls" | "abs" | "max" | "min" | "sum" | "par_sum" | "sorted" | "reversed" | "print" | "range" | "defer" | "panic" | "exit"
            );
            if special
                || sig.vslot.is_some()
                || sig.islot.is_some()
                || sig.init_call
                || sig.defaults.iter().any(|d| d.is_some())
                || (name.contains('.') && !is_method)
                || name.contains('[')
                || name.starts_with("__")
                || is_conversion(name)
                || BUILTINS.iter().any(|b| b.name == name)
                || self.closure_info.contains_key(name)
                || self.generic_funcs.contains_key(name)
                || self.is_type_name(name)
            {
                continue;
            }
            let ps: Option<Vec<(crate::ir::T, Option<Ty>)>> = sig.params.iter().map(|t| crate::ir::param_t(t, world)).collect();
            let ret = match &sig.ret {
                Some(t) => crate::ir::to_t(t).map(Some),
                None => Some(None),
            };
            if let (Some(ps), Some(ret)) = (ps, ret) {
                let body = self.ir_bodies.get(name).cloned();
                let (params, ptys) = ps.into_iter().unzip();
                calls.insert(name.clone(), crate::ir::CallSig { sym: sig.sym.clone(), params, ptys, ret, body, method: is_method });
            }
        }
        calls
    }

    /// What the heap part of the IR needs to know about the program's types and, for an outlined loop,
    /// about the heap-typed top-level variables of `main`.
    fn ir_world(&self, for_loop: bool) -> crate::ir::World {
        let mut w = crate::ir::World::default();
        for (name, td) in &self.types {
            match &td.kind {
                TypeKind::Struct(fields) if td.generics.is_empty() => {
                    w.structs.insert(name.clone(), fields.clone());
                }
                TypeKind::Enum(vs) if td.generics.is_empty() => {
                    w.enums.insert(name.clone(), vs.clone());
                }
                _ => {}
            }
        }
        let tnames: Vec<String> = w.structs.keys().chain(w.enums.keys()).cloned().collect();
        // the plain methods: `Owner.name` with no `[` (a generic class) and no more dots
        let mnames: HashSet<&str> = self.sigs.keys().filter(|k| !k.contains('[')).filter_map(|k| k.split_once('.')).map(|(_, m)| m).filter(|m| !m.contains('.') && !m.starts_with("__")).collect();
        for tn in &tnames {
            if self.has_children.contains(tn) || self.is_protocol(tn) {
                continue;
            }
            for m in &mnames {
                let Some(key) = self.find_method(tn, m) else { continue };
                let Some(sig) = self.sigs.get(&key) else { continue };
                if key.contains('[')
                    || sig.vslot.is_some()
                    || sig.islot.is_some()
                    || sig.init_call
                    || sig.names.first().is_none_or(|n| n != "self")
                    || self.prop_getters.contains(&key)
                    || self.generic_funcs.contains_key(&key)
                    || !self.ir_bodies.contains_key(&key)
                {
                    continue;
                }
                w.methods.insert((tn.clone(), m.to_string()), key);
            }
            if let Some(fields) = w.structs.get(tn) {
                for (f, _) in fields {
                    if self.find_prop(tn, f, false).is_some() || self.find_prop(tn, f, true).is_some() {
                        w.props.insert((tn.clone(), f.clone()));
                    }
                }
            }
        }
        if for_loop {
            for (name, ty) in &self.globals {
                if crate::ir::heap_ok(ty, &w) {
                    w.hglobals.insert(name.clone(), ty.clone());
                    if self.main_assigned.contains(name) {
                        w.assigned.insert(name.clone());
                    }
                }
            }
        }
        w
    }

    // ---- emission helpers ------------------------------------------------------------------

    fn emit(&mut self, line: &str) {
        self.body.push_str("    ");
        self.body.push_str(line);
        self.body.push('\n');
    }

    fn label(&mut self) -> usize {
        self.labels += 1;
        self.labels
    }

    fn place(&mut self, l: &str) {
        self.body.push_str(l);
        self.body.push_str(":\n");
    }

    /// Call a function, padding the stack so rsp is 16-byte aligned at the call.
    fn call(&mut self, sym: &str) {
        let pad = self.depth % 2 == 1;
        if pad {
            self.emit("sub rsp, 8");
        }
        self.emit(&format!("call {sym}"));
        if pad {
            self.emit("add rsp, 8");
        }
    }

    /// Like `call`, through a register.
    fn call_reg(&mut self, reg: &str) {
        let pad = self.depth % 2 == 1;
        if pad {
            self.emit("sub rsp, 8");
        }
        self.emit(&format!("call {reg}"));
        if pad {
            self.emit("add rsp, 8");
        }
    }

    fn str_lit(&mut self, s: &str) -> usize {
        self.strings.push(s.to_string());
        self.strings.len() - 1
    }

    fn global_sym(name: &str) -> String {
        format!("seto_g_{name}")
    }

    fn slot_addr(slot: usize) -> String {
        format!("[rbp - {}]", 8 * (slot + 1))
    }

    fn drop_rax(&mut self) {
        self.emit("mov rdi, rax");
        self.call("rt_drop");
    }

    /// Emit a die-with-message call (the message is a string literal).
    fn die(&mut self, msg: &str) {
        let m = self.str_lit(msg);
        self.emit(&format!("lea rdi, [rip + .LC{m}]"));
        self.call("rt_die");
    }

    // ---- slots, scopes and variables ---------------------------------------------------------

    fn new_slot(&mut self) -> usize {
        self.nslots += 1;
        self.nslots - 1
    }

    /// A compiler-made variable that user code cannot name (the `$` keeps it clear of user names).
    fn hidden(&mut self, name: String) -> usize {
        self.hidden_ty(name, Ty::INT, Kind::Owned)
    }

    fn hidden_ty(&mut self, name: String, ty: Ty, kind: Kind) -> usize {
        let slot = self.new_slot();
        if kind == Kind::Owned && ty.is_heap() {
            self.owned_slots.push(slot);
        }
        if DUMP_TYPES.load(std::sync::atomic::Ordering::Relaxed) {
            self.var_log.push(format!("# types: {}: {name}: {ty} ({kind:?}, slot {slot})", self.cur.sym));
        }
        self.vars.insert(name, Var { slot, ty, kind, env: None, assignable: true });
        slot
    }

    /// Declare a variable in the innermost open block.
    fn declare_var(&mut self, name: &str, ty: Ty, kind: Kind) -> usize {
        let slot = self.hidden_ty(name.to_string(), ty, kind);
        self.scopes.last_mut().unwrap().push(name.to_string());
        slot
    }

    fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    /// Close a block: drop the owned heap variables declared in it (latest first) and forget them.
    fn pop_scope(&mut self) {
        let names = self.scopes.pop().unwrap();
        for name in names.iter().rev() {
            if let Some(v) = self.vars.remove(name) {
                if v.kind == Kind::Owned && v.ty.is_heap() {
                    let addr = Self::slot_addr(v.slot);
                    self.emit(&format!("mov rdi, {addr}"));
                    self.call("rt_drop");
                    self.emit(&format!("mov qword ptr {addr}, 0"));
                }
            }
            self.moved.remove(name);
        }
    }

    /// Emit drops for the owned heap variables of every open scope from index `depth` inward,
    /// without closing the scopes (code after a `break` or `continue` is still compiled).
    fn drop_scopes_from(&mut self, depth: usize) {
        let mut slots: Vec<usize> = Vec::new();
        for scope in self.scopes[depth.min(self.scopes.len())..].iter().rev() {
            for name in scope.iter().rev() {
                if let Some(v) = self.vars.get(name) {
                    if v.kind == Kind::Owned && v.ty.is_heap() {
                        slots.push(v.slot);
                    }
                }
            }
        }
        for slot in slots {
            let addr = Self::slot_addr(slot);
            self.emit(&format!("mov rdi, {addr}"));
            self.call("rt_drop");
            self.emit(&format!("mov qword ptr {addr}, 0"));
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> R<()> {
        self.push_scope();
        for s in stmts {
            self.stmt(s)?;
        }
        self.pop_scope();
        Ok(())
    }

    /// Would assigning to `name` write a global? In main, top-level variables are globals, and an
    /// existing global is the one assigned from nested blocks too; functions need `global name`.
    fn is_global_target(&self, name: &str) -> bool {
        let in_main = self.cur.is_main && !name.starts_with('$');
        (in_main && (self.scopes.len() == 1 || self.globals.contains_key(name))) || self.global_decl.contains(name)
    }

    /// The declared type of `name` if assigning to it would write an existing variable.
    fn target_type(&self, name: &str) -> Option<Ty> {
        if let Some(v) = self.vars.get(name) {
            return Some(v.ty.clone());
        }
        if self.is_global_target(name) {
            return self.globals.get(name).cloned();
        }
        None
    }

    /// Store rax (a value the variable now owns) into `name`, declaring it on first assignment.
    /// Top-level variables of main are globals; elsewhere variables are locals unless declared
    /// `global`. The previous value, if any, is dropped.
    fn store_var(&mut self, name: &str, ty: Ty, line: usize) -> R<()> {
        let mismatch = |want: &Ty| format!("line {line}: '{name}' is {want}, cannot assign {ty}");
        if let Some(v) = self.vars.get(name).cloned() {
            if let Some(off) = v.env {
                // Assigning a captured variable of a closure: it lives in the closure's environment.
                if !v.assignable {
                    return Err(format!("line {line}: '{name}' is captured from the enclosing function; declare `nonlocal {name}` to assign it"));
                }
                if v.ty.is_heap() {
                    return Err(format!("line {line}: a closure can only reassign captured numbers and bools; change '{name}' in place instead"));
                }
                if !self.compatible(&ty, &v.ty) {
                    return Err(mismatch(&v.ty));
                }
                self.emit(&format!("mov rcx, {}", Self::slot_addr(v.slot)));
                self.emit(&format!("mov [rcx + {off}], rax"));
                return Ok(());
            }
        }
        let loc = if let Some(v) = self.vars.get(name).cloned() {
            if v.kind == Kind::MutRef && !v.ty.is_heap() {
                // A mut[int]-style parameter holds the address of the caller's variable: write through it.
                if !self.compatible(&ty, &v.ty) {
                    return Err(mismatch(&v.ty));
                }
                self.emit(&format!("mov rcx, {}", Self::slot_addr(v.slot)));
                self.emit("mov [rcx], rax");
                return Ok(());
            }
            if v.kind != Kind::Owned {
                return Err(format!("line {line}: cannot assign to '{name}': it is a borrowed parameter or loop variable"));
            }
            if !self.compatible(&ty, &v.ty) {
                return Err(mismatch(&v.ty));
            }
            Self::slot_addr(v.slot)
        } else if self.is_global_target(name) {
            match self.globals.get(name).cloned() {
                Some(want) if !self.compatible(&ty, &want) => return Err(mismatch(&want)),
                Some(_) => {}
                None => {
                    self.globals.insert(name.to_string(), ty.clone());
                    self.global_order.push(name.to_string());
                }
            }
            format!("[rip + {}]", Self::global_sym(name))
        } else {
            Self::slot_addr(self.declare_var(name, ty.clone(), Kind::Owned))
        };
        if self.loop_borrows.iter().any(|n| n == name) {
            return Err(format!("line {line}: cannot assign to '{name}' while a loop or match is borrowing it"));
        }
        if ty.is_heap() {
            // The variable owns its value: drop the old one (null before the first assignment).
            self.emit("push rax");
            self.depth += 1;
            self.emit(&format!("mov rdi, {loc}"));
            self.call("rt_drop");
            self.emit("pop rax");
            self.depth -= 1;
        }
        self.emit(&format!("mov {loc}, rax"));
        self.moved.remove(name);
        Ok(())
    }

    /// Read a variable. Heap values are not copied: the result is a place that can be borrowed or,
    /// for an owned variable, moved out.
    fn lower_var(&mut self, name: &str, line: usize) -> R<(Ty, Own)> {
        if let Some(at) = self.moved.get(name) {
            return Err(format!("line {line}: use of moved value '{name}' (moved at line {at})"));
        }
        let env_off = self.vars.get(name).and_then(|v| v.env);
        let (loc, ty, kind, is_local) = if let Some(v) = self.vars.get(name).cloned() {
            (Self::slot_addr(v.slot), v.ty, v.kind, true)
        } else if let Some(ty) = self.globals.get(name).cloned() {
            (format!("[rip + {}]", Self::global_sym(name)), ty, Kind::Owned, false)
        } else {
            return match self.function_value(name, line)? {
                Some(r) => Ok(r),
                None if self.types.contains_key(name) || self.generic_types.contains_key(name) => {
                    Err(format!("line {line}: '{name}' is a class, not a value; call it to make an instance, e.g. {name}(...)"))
                }
                None if self.cur.closure => Err(format!(
                    "line {line}: unknown variable '{name}' (to assign a variable of the enclosing function, declare `nonlocal {name}` first)"
                )),
                None => Err(format!("line {line}: unknown variable '{name}'")),
            };
        };
        self.emit(&format!("mov rax, {loc}"));
        if let Some(off) = env_off {
            self.emit(&format!("mov rax, [rax + {off}]")); // read the captured value from the environment
        }
        if !ty.is_heap() {
            if kind == Kind::MutRef && is_local {
                self.emit("mov rax, [rax]"); // the slot holds an address: read through it
            }
            return Ok((ty, Own::Value));
        }
        // Null means the variable was never assigned (or its block was skipped).
        let id = self.label();
        self.emit("test rax, rax");
        self.emit(&format!("jnz .Lbound{id}"));
        self.die(&format!("variable '{name}' used before assignment"));
        self.place(&format!(".Lbound{id}"));
        // A global seen from a function cannot be moved out of: it is only lent.
        let own = if kind != Kind::Owned || (!is_local && !self.cur.is_main) {
            Own::Borrowed
        } else {
            Own::Place { name: name.to_string(), loc }
        };
        Ok((ty, own))
    }

    // ---- values in flight --------------------------------------------------------------------

    /// An owned heap value is about to be pushed on the machine stack while the rest of the
    /// expression is still being lowered. Keep a second reference to it in a hidden owned slot, so
    /// that an early exit in the meantime (`try_()`) drops it with the function's other locals.
    /// `release_held` clears the slots once the value has been handed over.
    fn hold_owned(&mut self, ty: &Ty) -> Option<usize> {
        if !ty.is_heap() {
            return None;
        }
        let id = self.label();
        let slot = self.hidden_ty(format!("$in{id}"), ty.clone(), Kind::Owned);
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        Some(slot)
    }

    fn release_held(&mut self, slots: &[usize]) {
        for s in slots {
            self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(*s)));
        }
    }

    // ---- temporaries -------------------------------------------------------------------------

    /// Keep an owned rvalue alive (and drop it later) when it was only needed by reference.
    fn stash_temp(&mut self, ty: &Ty) {
        let id = self.label();
        let slot = self.hidden_ty(format!("$tmp{id}"), ty.clone(), Kind::Owned);
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        self.temps.push(slot);
    }

    /// Drop the temporaries of the statement that just finished (`keep_rax`: a result is in rax).
    fn flush_temps(&mut self, keep_rax: bool) {
        if self.temps.is_empty() {
            return;
        }
        if keep_rax {
            self.emit("push rax");
            self.depth += 1;
        }
        for slot in std::mem::take(&mut self.temps) {
            let addr = Self::slot_addr(slot);
            self.emit(&format!("mov rdi, {addr}"));
            self.call("rt_drop");
            self.emit(&format!("mov qword ptr {addr}, 0"));
        }
        if keep_rax {
            self.emit("pop rax");
            self.depth -= 1;
        }
    }

    // ---- value and reference contexts ------------------------------------------------------

    fn expr(&mut self, e: &Expr) -> R<Ty> {
        self.expr_hint(e, None)
    }

    /// Lower `e` as a value the caller will own: a variable is moved out of, a borrowed item
    /// cannot be moved. `hint` is the type the context expects (it types literals and `[]`).
    fn expr_hint(&mut self, e: &Expr, hint: Option<&Ty>) -> R<Ty> {
        let (ty, own) = self.lower(e, hint)?;
        match own {
            Own::Value | Own::Owned => {}
            Own::Place { name, loc } => {
                if self.loop_borrows.contains(&name) {
                    return Err(format!("line {}: cannot move '{name}' while a loop or match is borrowing it", expr_line(e)));
                }
                self.emit(&format!("mov qword ptr {loc}, 0"));
                self.moved.insert(name, expr_line(e));
            }
            Own::Borrowed => {
                return Err(format!(
                    "line {}: cannot move a borrowed {ty} value out of its owner; use .clone() to copy it",
                    expr_line(e)
                ))
            }
        }
        Ok(ty)
    }

    /// Lower `e` only to look at it: nothing is moved. An rvalue is kept alive until the end
    /// of the statement.
    fn expr_ref(&mut self, e: &Expr) -> R<Ty> {
        self.expr_ref_hint(e, None)
    }

    fn expr_ref_hint(&mut self, e: &Expr, hint: Option<&Ty>) -> R<Ty> {
        let (ty, own) = self.lower(e, hint)?;
        if matches!(own, Own::Owned) && ty.is_heap() && !matches!(e, Expr::Str(_)) {
            self.stash_temp(&ty);
        }
        Ok(ty)
    }

    /// The type of `e` without keeping any code or ownership effects.
    fn type_of(&mut self, e: &Expr) -> R<Ty> {
        let snap = self.snapshot();
        let t = self.lower(e, None).map(|r| r.0);
        self.restore(snap);
        t
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            len: self.body.len(),
            depth: self.depth,
            moved: self.moved.clone(),
            temps: self.temps.clone(),
            diverged: self.diverged,
            loops: self.loops.clone(),
            loop_borrows: self.loop_borrows.clone(),
            scopes: self.scopes.clone(),
            back: self.back.clone(),
            brk: self.brk.clone(),
        }
    }

    fn restore(&mut self, s: Snapshot) {
        self.body.truncate(s.len);
        self.depth = s.depth;
        self.moved = s.moved;
        self.temps = s.temps;
        self.diverged = s.diverged;
        self.loops = s.loops;
        self.loop_borrows = s.loop_borrows;
        self.scopes = s.scopes;
        self.back = s.back;
        self.brk = s.brk;
    }

    /// Compile code only to find errors, starting from the given moved-set; the output is discarded.
    fn dry_run(&mut self, moved: HashMap<String, usize>, f: impl FnOnce(&mut Self) -> R<()>) -> R<()> {
        let snap = self.snapshot();
        self.moved = moved;
        let r = f(self);
        self.restore(snap);
        r
    }

    /// Start a loop body: from here `continue` and `break` record the moved-set they leave with.
    #[allow(clippy::type_complexity)]
    fn loop_enter(&mut self) -> (HashMap<String, usize>, HashMap<String, usize>) {
        (std::mem::take(&mut self.back), std::mem::take(&mut self.brk))
    }

    /// Finish a loop whose body was compiled once. Another iteration starts with whatever moved on
    /// a path that loops back (falling off the end, or `continue`); if that moves something from
    /// outside the loop, compile the loop once more from that state to find a use of it. Afterwards
    /// a value moved on any path (including `break`) is unusable.
    #[allow(clippy::type_complexity)]
    fn loop_leave(
        &mut self,
        saved: (HashMap<String, usize>, HashMap<String, usize>),
        before: HashMap<String, usize>,
        f: impl FnOnce(&mut Self) -> R<()>,
    ) -> R<()> {
        let mut looped = std::mem::take(&mut self.back);
        if !self.diverged {
            looped.extend(self.moved.clone());
        }
        let broke = std::mem::take(&mut self.brk);
        (self.back, self.brk) = saved;
        if looped.keys().any(|k| !before.contains_key(k)) {
            let mut start = before.clone();
            start.extend(looped.clone());
            self.dry_run(start, f)?;
        }
        let mut after = before;
        after.extend(looped);
        after.extend(broke);
        self.moved = after;
        self.diverged = false;
        Ok(())
    }

    // ---- statements ------------------------------------------------------------------------

    fn stmt(&mut self, s: &Stmt) -> R<()> {
        let top = self.cur.is_main && !self.runtime && self.scopes.len() == 1;
        let outline = top && matches!(s, Stmt::While(..) | Stmt::ForRange(..));
        let start = self.body.len();
        self.stmt_inner(s)?;
        if outline {
            self.try_outline(s, start);
        }
        if top {
            // What the IR may assume about a top-level variable when a later loop starts: only a plain
            // `x = <integer literal>` is tracked, and any other statement forgets everything.
            if let Stmt::Assign(name, ..) | Stmt::AnnAssign(name, ..) = s {
                self.main_assigned.insert(name.clone());
            }
            match s {
                Stmt::Assign(name, Expr::Int(n), _) | Stmt::AnnAssign(name, _, Expr::Int(n), _)
                    if i64::try_from(*n).is_ok() && matches!(self.globals.get(name), Some(Ty::Int(IntTy::I64))) =>
                {
                    self.main_consts.insert(name.clone(), *n as i64);
                }
                _ => self.main_consts.clear(),
            }
        }
        Ok(())
    }

    /// The loop `s` was just compiled by the stack machine into `self.body[start..]`. When the IR back
    /// end can compile it as a function of its own, leave a marker (see `Outline`).
    fn try_outline(&mut self, s: &Stmt, start: usize) {
        if self.depth != 0 {
            if std::env::var("SETOC_IR_DEBUG").is_ok() {
                eprintln!("loop not outlined: depth {}", self.depth);
            }
            return;
        }
        let outer: HashMap<String, crate::ir::T> = self.globals.iter().filter_map(|(n, t)| crate::ir::to_t(t).map(|t| (n.clone(), t))).collect();
        let world = self.ir_world(true);
        let calls = self.ir_calls(&world);
        let sym = format!("seto_loop_{}", self.outlines.len());
        let env = crate::ir::Env { checked: self.checked, sym: &sym, calls: &calls, outer: &outer, init: &self.main_consts, world: &world };
        let Some((c, globals)) = crate::ir::compile_loop(s, &env) else {
            if std::env::var("SETOC_IR_DEBUG").is_ok() {
                eprintln!("loop not outlined: IR refused it");
            }
            return;
        };
        let func = self.finish_ir(c);
        let orig = self.body.split_off(start);
        let k = self.outlines.len();
        self.body.push_str(&format!("    #OUTLINE{k}#\n"));
        let (read_only, globals): (Vec<String>, Vec<String>) = globals.into_iter().partition(|g| world.hglobals.contains_key(g));
        self.outlines.push(Outline { orig, call: format!("    call {sym}\n"), func, globals, read_only });
    }

    fn stmt_inner(&mut self, s: &Stmt) -> R<()> {
        match s {
            Stmt::Assign(name, e, line) => {
                // `n += 1` / `n = n + 1` where `n` is only a global seen from a function would read the
                // global and then make a new local `n`: the global is not changed. Say so.
                if !self.vars.contains_key(name) && self.target_type(name).is_none() && self.globals.contains_key(name) {
                    let (used, _) = closures::free_vars(&[], &[Stmt::Expr(e.clone())]);
                    if used.iter().any(|u| u == name) {
                        return Err(format!(
                            "line {line}: '{name}' is a global variable, so this would make a new local '{name}' from its value and leave the global unchanged; \
                             declare `global {name}` to assign the global, or use another name"
                        ));
                    }
                }
                let hint = self.target_type(name);
                let ty = self.expr_hint(e, hint.as_ref())?;
                self.store_var(name, ty, *line)?;
                self.flush_temps(false);
            }
            Stmt::AnnAssign(name, ty, e, line) => {
                let ty = &self.resolve_ty(ty, *line)?;
                self.check_type(ty, *line)?;
                let got = self.expr_hint(e, Some(ty))?;
                if !self.compatible(&got, ty) {
                    return Err(format!("line {line}: '{name}' is declared {ty}, cannot assign {got}"));
                }
                self.store_var(name, ty.clone(), *line)?;
                self.flush_temps(false);
            }
            Stmt::IndexAssign(obj, idx, val, line) => {
                if matches!(self.type_of(obj)?, Ty::Dict(..)) {
                    self.dict_assign(obj, idx, val, *line)?;
                    self.flush_temps(false);
                    return Ok(());
                }
                if let Ty::Named(tn) = self.type_of(obj)? {
                    let Some(key) = self.find_method(&tn, "__setitem__") else {
                        return Err(format!("line {line}: a {tn} does not support item assignment: define __setitem__"));
                    };
                    let sig = self.sigs[&key].clone();
                    self.call_sig(&sig, &key, &[obj, idx, val], *line)?;
                    self.flush_temps(false);
                    return Ok(());
                }
                self.require_mut_place(obj, *line)?;
                let ot = self.expr_ref(obj)?;
                let Ty::List(elem) = &ot else {
                    return Err(format!("line {line}: only list items can be assigned to; {ot} values are read-only"));
                };
                self.emit("push rax");
                self.depth += 1;
                self.int_operand(idx, "index", *line)?;
                self.emit("push rax");
                self.depth += 1;
                let got = self.expr_hint(val, Some(elem))?;
                if !self.compatible(&got, elem) {
                    return Err(format!("line {line}: this list holds {elem}, cannot store {got}"));
                }
                self.emit("mov rdx, rax");
                self.emit("pop rsi");
                self.emit("pop rdi");
                self.depth -= 2;
                self.emit(&format!("mov rcx, {}", line % 1_000_000));
                self.call("rt_list_set");
                self.flush_temps(false);
            }
            Stmt::Unpack(names, e, borrow, line) => self.unpack_stmt(names, e, *borrow, *line)?,
            Stmt::FieldInit(name, ty, val, line) => {
                let ty = &self.resolve_ty(ty, *line)?;
                self.check_type(ty, *line)?;
                let this = Expr::Var("self".to_string(), *line);
                self.field_assign(&this, name, val, *line)?;
                self.flush_temps(false);
            }
            Stmt::FieldAssign(obj, name, val, line) => {
                self.field_assign(obj, name, val, *line)?;
                self.flush_temps(false);
            }
            Stmt::Match(scrut, arms, line) => self.match_stmt(scrut, arms, *line)?,
            Stmt::NestedDef(f, line) => {
                self.nested_def(f, *line)?;
                self.flush_temps(false);
            }
            Stmt::Nonlocal(names, line) => self.nonlocal_stmt(names, *line)?,
            Stmt::Global(names, line) => {
                if !self.cur.is_main {
                    for n in names {
                        if self.vars.contains_key(n) {
                            return Err(format!("line {line}: '{n}' is used as a local before its 'global' declaration"));
                        }
                        self.global_decl.insert(n.clone());
                    }
                }
            }
            Stmt::Break(line) | Stmt::Continue(line) => {
                let Some((cont, brk, depth)) = self.loops.last().cloned() else {
                    return Err(format!("line {line}: 'break' or 'continue' outside a loop"));
                };
                let target = if matches!(s, Stmt::Break(_)) { brk } else { cont };
                // Leaving the iteration drops what the loop body owns, right now (not at function exit).
                self.drop_scopes_from(depth);
                self.emit(&format!("jmp {target}"));
                let at_exit = self.moved.clone();
                if matches!(s, Stmt::Break(_)) {
                    self.brk.extend(at_exit);
                } else {
                    self.back.extend(at_exit);
                }
                self.diverged = true;
            }
            Stmt::Pass => {}
            Stmt::Return(e, line) => {
                if self.cur.is_main {
                    return Err(format!("line {line}: 'return' outside a function"));
                }
                match (self.cur.ret.clone(), e) {
                    (Some(want), Some(e)) => {
                        let got = self.expr_hint(e, Some(&want))?;
                        if !self.compatible(&got, &want) {
                            return Err(format!("line {line}: function returns {want}, found {got}"));
                        }
                    }
                    (Some(want), None) => return Err(format!("line {line}: return needs a {want} value")),
                    (None, Some(_)) => return Err(format!("line {line}: this function returns nothing; add '-> type'")),
                    (None, None) => {}
                }
                self.flush_temps(true);
                let sym = self.cur.sym.clone();
                self.emit(&format!("jmp .Lret_{sym}"));
                self.diverged = true;
            }
            Stmt::If(cond, then, els, line) => {
                let id = self.label();
                self.cond(cond, "if", *line)?;
                let before = self.moved.clone();
                self.emit("cmp rax, 0");
                self.emit(&format!("je .Lelse{id}"));
                self.diverged = false;
                self.block(then)?;
                let (moved_then, div_then) = (self.moved.clone(), self.diverged);
                self.emit(&format!("jmp .Lend{id}"));
                self.place(&format!(".Lelse{id}"));
                self.moved = before.clone();
                self.diverged = false;
                self.block(els)?;
                let (moved_else, div_else) = (self.moved.clone(), self.diverged);
                self.place(&format!(".Lend{id}"));
                // A value moved on any path that continues is unusable afterwards.
                let mut after = HashMap::new();
                if !div_then {
                    after.extend(moved_then);
                }
                if !div_else {
                    after.extend(moved_else);
                }
                self.diverged = div_then && div_else;
                self.moved = if self.diverged { before } else { after };
            }
            Stmt::While(cond, body, line) => {
                let id = self.label();
                let before = self.moved.clone();
                self.place(&format!(".Ltop{id}"));
                self.cond(cond, "while", *line)?;
                self.emit("cmp rax, 0");
                self.emit(&format!("je .Lend{id}"));
                self.loops.push((format!(".Ltop{id}"), format!(".Lend{id}"), self.scopes.len()));
                let saved = self.loop_enter();
                self.diverged = false;
                self.block(body)?;
                self.loops.pop();
                self.emit(&format!("jmp .Ltop{id}"));
                self.place(&format!(".Lend{id}"));
                self.loop_leave(saved, before, |g| {
                    g.cond(cond, "while", *line)?;
                    g.block(body)
                })?;
            }
            Stmt::ForRange(name, start, stop, step, body, line) => {
                let id = self.label();
                let before = self.moved.clone();
                let bounds_err = format!("line {line}: range bounds must be integers of the same type");
                // An untyped literal bound takes the type of the other bound.
                let start_hint = if is_literal_expr(start) && !is_literal_expr(stop) { Some(self.type_of(stop)?) } else { None };
                let Ty::Int(ity) = self.expr_hint(start, start_hint.as_ref())? else {
                    return Err(bounds_err);
                };
                let ctr = self.hidden(format!("$ctr{id}"));
                self.emit(&format!("mov {}, rax", Self::slot_addr(ctr)));
                if self.expr_hint(stop, Some(&Ty::Int(ity)))? != Ty::Int(ity) {
                    return Err(bounds_err);
                }
                let lim = self.hidden(format!("$lim{id}"));
                self.emit(&format!("mov {}, rax", Self::slot_addr(lim)));
                self.flush_temps(false);
                self.push_scope(); // the loop variable lives here
                self.place(&format!(".Ltop{id}"));
                self.emit(&format!("mov rax, {}", Self::slot_addr(ctr)));
                self.emit(&format!("cmp rax, {}", Self::slot_addr(lim)));
                let exit = match (*step > 0, ity.signed()) {
                    (true, true) => "jge",
                    (false, true) => "jle",
                    (true, false) => "jae",
                    (false, false) => "jbe",
                };
                self.emit(&format!("{exit} .Lend{id}"));
                self.store_var(name, Ty::Int(ity), *line)?;
                self.loops.push((format!(".Lcont{id}"), format!(".Lend{id}"), self.scopes.len()));
                let saved = self.loop_enter();
                self.diverged = false;
                self.block(body)?;
                self.loops.pop();
                self.place(&format!(".Lcont{id}"));
                self.emit(&format!("add qword ptr {}, {step}", Self::slot_addr(ctr)));
                self.emit(&format!("jmp .Ltop{id}"));
                self.place(&format!(".Lend{id}"));
                self.pop_scope();
                self.loop_leave(saved, before, |g| {
                    g.push_scope();
                    g.store_var(name, Ty::Int(ity), *line)?;
                    g.block(body)?;
                    g.pop_scope();
                    Ok(())
                })?;
            }
            Stmt::ForIn(var, iter, body, line) => self.for_in(var, iter, body, *line)?,
            Stmt::With(resource, name, body, line) => self.with_stmt(resource, name.as_deref(), body, *line)?,
            Stmt::Expr(Expr::Call(n, args, line)) if n == "defer" && !self.sigs.contains_key("defer") => {
                self.defer_stmt(args, *line)?;
                self.flush_temps(false);
            }
            Stmt::Expr(e) => {
                self.expr_stmt(e)?;
                self.flush_temps(false);
                if matches!(e, Expr::Call(n, _, _) if n == "panic" || n == "exit") {
                    self.diverged = true; // panic never returns
                }
            }
        }
        Ok(())
    }

    /// `for v in <list or str>:` The loop borrows the iterable (an rvalue iterable is owned by the
    /// loop), so items of a list are borrowed and the list cannot be changed while it runs.
    fn for_in(&mut self, var: &str, iter: &Expr, body: &[Stmt], line: usize) -> R<()> {
        if self.is_parallel_loop(iter) {
            return self.parallel_for(var, iter, body, line);
        }
        if let Ok(Ty::Dict(..)) = self.type_of(iter) {
            // for k in d: walk a copy of the keys (so the loop body may change the dict)
            let keys = Expr::Method(Box::new(iter.clone()), "keys".to_string(), vec![], line);
            return self.for_in(var, &keys, body, line);
        }
        let id = self.label();
        let before = self.moved.clone();
        self.push_scope(); // holds the hidden iterable slot
        let (it_ty, own) = self.lower(iter, None)?;
        let elem = match &it_ty {
            Ty::List(t) => (**t).clone(),
            Ty::Str => Ty::Str,
            other => return Err(format!("line {line}: cannot loop over a {other}")),
        };
        let mut borrowed_var = false;
        let it_slot = match own {
            Own::Owned => self.hidden_ty(format!("$it{id}"), it_ty.clone(), Kind::Owned),
            Own::Place { name, .. } => {
                if self.loop_borrows.contains(&name) {
                    return Err(format!("line {line}: '{name}' is already being iterated by an outer loop"));
                }
                self.loop_borrows.push(name);
                borrowed_var = true;
                self.hidden_ty(format!("$it{id}"), it_ty.clone(), Kind::Ref)
            }
            Own::Borrowed | Own::Value => self.hidden_ty(format!("$it{id}"), it_ty.clone(), Kind::Ref),
        };
        self.emit(&format!("mov {}, rax", Self::slot_addr(it_slot)));
        self.flush_temps(false);
        let ctr = self.hidden(format!("$ctr{id}"));
        self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(ctr)));
        self.push_scope(); // the loop variable lives here
        self.place(&format!(".Ltop{id}"));
        self.emit(&format!("mov rax, {}", Self::slot_addr(it_slot)));
        self.emit("mov rcx, [rax + 16]"); // length: same offset in strings and lists
        self.emit(&format!("mov rdx, {}", Self::slot_addr(ctr)));
        self.emit("cmp rdx, rcx");
        self.emit(&format!("jge .Lend{id}"));
        let var_kind = if it_ty == Ty::Str || !elem.is_heap() { Kind::Owned } else { Kind::Ref };
        if it_ty == Ty::Str {
            self.emit("mov rdi, rax");
            self.emit(&format!("mov rsi, {}", Self::slot_addr(ctr)));
            self.emit(&format!("mov rdx, {}", line % 1_000_000));
            self.call("rt_str_index"); // a fresh one-character string
        } else {
            self.emit("mov rax, [rax + 40]"); // list data pointer
            self.emit("mov rax, [rax + rdx*8]");
        }
        if var_kind == Kind::Ref {
            // Items stay owned by the list: the variable just points at them.
            let slot = self.declare_var(var, elem.clone(), Kind::Ref);
            self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        } else {
            self.store_var(var, elem.clone(), line)?;
        }
        self.loops.push((format!(".Lcont{id}"), format!(".Lend{id}"), self.scopes.len()));
        let saved = self.loop_enter();
        self.diverged = false;
        self.block(body)?;
        self.loops.pop();
        self.place(&format!(".Lcont{id}"));
        self.emit(&format!("add qword ptr {}, 1", Self::slot_addr(ctr)));
        self.emit(&format!("jmp .Ltop{id}"));
        self.place(&format!(".Lend{id}"));
        self.pop_scope();
        if borrowed_var {
            self.loop_borrows.pop();
        }
        self.pop_scope();
        let elem2 = elem.clone();
        self.loop_leave(saved, before, |g| {
            g.push_scope();
            if var_kind == Kind::Ref {
                g.declare_var(var, elem2.clone(), Kind::Ref);
            } else {
                g.store_var(var, elem2.clone(), line)?;
            }
            g.block(body)?;
            g.pop_scope();
            Ok(())
        })
    }

    fn cond(&mut self, e: &Expr, what: &str, line: usize) -> R<()> {
        let t = self.expr(e)?;
        if t != Ty::Bool {
            return Err(format!("line {line}: '{what}' condition must be bool, found {t}"));
        }
        self.flush_temps(true);
        Ok(())
    }

    /// Expression used as a statement: may be a call that returns nothing, such as print().
    fn expr_stmt(&mut self, e: &Expr) -> R<()> {
        if let Expr::Call(name, args, line) = e {
            if name == "print" {
                // print(), print(a, b), print(x, end="") go through the multi-argument path.
                if args.len() != 1 || matches!(args[0], Expr::Kw(..)) {
                    return self.print_args(args, *line);
                }
                let t = self.expr_ref(&args[0])?; // printing only borrows
                self.emit("mov rdi, rax");
                self.call(match t {
                    Ty::Int(t) if t.signed() => "rt_print_int",
                    Ty::Int(_) => "rt_print_uint",
                    Ty::Str => "rt_print_str",
                    Ty::Float => "rt_print_float",
                    Ty::Bool => "rt_print_bool",
                    Ty::List(_) => "rt_print_list",
                    Ty::Dict(..) => "rt_print_dict",
                    Ty::Tuple(_) => "rt_print_tuple",
                    Ty::Named(_) => "rt_print_obj",
                    Ty::Fn(..) => "rt_print_obj",
                    Ty::Ref(_) | Ty::MutRef(_) | Ty::Param(_) | Ty::App(..) => unreachable!("not a value type"),
                });
                return Ok(());
            }
            if let Some(t) = self.call_named(name, args, *line, None)? {
                if t.is_heap() {
                    self.drop_rax(); // a result nobody uses is dropped right away
                }
            }
            return Ok(());
        }
        if let Expr::CallValue(callee, args, line) = e {
            let Ty::Fn(ps, ret) = self.type_of(callee)? else {
                return Err(format!("line {line}: only a function value can be called"));
            };
            if let Some(t) = self.call_fn_value(callee, args, &ps, ret.as_deref(), *line)? {
                if t.is_heap() {
                    self.drop_rax();
                }
            }
            return Ok(());
        }
        if let Expr::Method(recv, name, args, line) = e {
            if let Some((t, _)) = self.method(recv, name, args, *line, None)? {
                if t.is_heap() {
                    self.drop_rax();
                }
            }
            return Ok(());
        }
        let (t, own) = self.lower(e, None)?;
        if t.is_heap() && matches!(own, Own::Owned) {
            self.drop_rax();
        }
        Ok(())
    }

    // ---- calls -----------------------------------------------------------------------------

    fn lookup(&self, name: &str, line: usize) -> R<Sig> {
        if let Some(s) = self.sigs.get(name) {
            return Ok(s.clone());
        }
        self.require_library_intrinsic(name, line)?;
        if let Some(sig) = self.conc_builtin(name) {
            return Ok(sig);
        }
        if let Some(s) = stdlib::std_sig(name) {
            return Ok(s);
        }
        BUILTINS
            .iter()
            .find(|b| b.name == name)
            .map(|b| Sig {
                sym: b.sym.to_string(),
                params: b
                    .params
                    .iter()
                    .zip(b.refs)
                    .map(|(p, by_ref)| if *by_ref { Ty::Ref(Box::new(p.clone())) } else { p.clone() })
                    .collect(),
                names: b.params.iter().map(|_| "_".to_string()).collect(), // positional only
                defaults: b.params.iter().map(|_| None).collect(),
                ret: b.ret.clone(),
                vslot: None,
                islot: None,
                init_call: false,
            })
            .ok_or(format!("line {line}: unknown function '{name}'"))
    }

    /// Casts and conversions: `i32(x)`, `u8(x)`, `int(x)`, `f64(x)`, `str(x)`, and `len(x)`.
    /// Integer casts truncate like Rust's `as`; float to integer saturates (NaN gives 0).
    /// They only look at their argument, so a `str` or list is borrowed, not moved.
    fn convert(&mut self, name: &str, args: &[Expr], line: usize) -> R<Ty> {
        if args.len() != 1 {
            return Err(format!("line {line}: {name} takes 1 argument, got {}", args.len()));
        }
        let t = self.expr_ref(&args[0])?;
        let cannot = || format!("line {line}: cannot convert a {t} with {name}()");
        if let ("len", Ty::Named(tn)) = (name, &t) {
            let Some(sig) = self.method_sig(tn, "__len__") else {
                return Err(format!("line {line}: a {t} has no len(): define __len__"));
            };
            self.emit("mov rdi, rax");
            self.call(&sig.sym);
            return Ok(sig.ret.unwrap_or(Ty::INT));
        }
        if let Some(to) = IntTy::from_name(name) {
            match &t {
                Ty::Int(_) | Ty::Bool => self.canon(to), // truncate or re-extend into the target type
                Ty::Float => {
                    self.emit("mov rdi, rax");
                    self.emit(&format!("mov rsi, {}", to.bits()));
                    self.emit(&format!("mov rdx, {}", i32::from(to.signed())));
                    self.call("rt_f2i");
                }
                Ty::Str if name == "int" => {
                    self.emit("mov rdi, rax");
                    self.call("rt_str_to_int");
                }
                _ => return Err(cannot()),
            }
            return Ok(Ty::Int(to));
        }
        let (out, call): (Ty, Option<&str>) = match (name, &t) {
            ("float" | "f64", Ty::Float) => (t.clone(), None),
            ("str", Ty::Str) => (Ty::Str, Some("rt_str_clone")),
            ("float" | "f64", Ty::Int(IntTy::U64)) => (Ty::Float, Some("rt_u64_to_f64")),
            ("float" | "f64", Ty::Int(_) | Ty::Bool) => {
                self.emit("pxor xmm0, xmm0"); // cvtsi2sd keeps the upper half of xmm0: break the dependency on its last writer
                self.emit("cvtsi2sd xmm0, rax");
                self.emit("movq rax, xmm0");
                (Ty::Float, None)
            }
            ("float" | "f64", Ty::Str) => (Ty::Float, Some("rt_str_to_float")),
            ("len", Ty::Str) => (Ty::INT, Some("rt_str_len")),
            ("len", Ty::List(_)) => (Ty::INT, Some("rt_list_len")),
            ("len", Ty::Dict(..)) => (Ty::INT, Some("rt_dict_len")),
            ("str", Ty::Dict(..)) => (Ty::Str, Some("rt_str_from_dict")),
            ("str", Ty::List(_)) => (Ty::Str, Some("rt_str_from_list")),
            ("str", Ty::Tuple(_)) => (Ty::Str, Some("rt_str_from_tuple")),
            ("str", Ty::Named(_)) => (Ty::Str, Some("rt_str_from_obj")),
            ("str", Ty::Int(it)) if it.signed() => (Ty::Str, Some("rt_str_from_int")),
            ("str", Ty::Int(_)) => (Ty::Str, Some("rt_str_from_uint")),
            ("str", Ty::Float) => (Ty::Str, Some("rt_str_from_float")),
            ("str", Ty::Bool) => (Ty::Str, Some("rt_str_from_bool")),
            _ => return Err(cannot()),
        };
        if let Some(sym) = call {
            self.emit("mov rdi, rax");
            self.call(sym);
        }
        Ok(out)
    }

    fn call_named(&mut self, name: &str, args: &[Expr], line: usize, hint: Option<&Ty>) -> R<Option<Ty>> {
        self.require_library_intrinsic(name, line)?;
        if name == "parallel" && !self.sigs.contains_key("parallel") && !self.vars.contains_key("parallel") {
            return Err(format!("line {line}: parallel(...) can only be the iterable of a for loop: for i in parallel(range(n)):"));
        }
        // A variable (or parameter) holding a function value: f(x)
        if let Some(Ty::Fn(ps, ret)) = self.fn_variable_type(name) {
            return self.call_fn_value(&Expr::Var(name.to_string(), line), args, &ps, ret.as_deref(), line);
        }
        if let Some(r) = self.low_level_call(name, args, line)? {
            return Ok(r);
        }
        if is_conversion(name) {
            return self.convert(name, args, line).map(Some);
        }
        if name == "isinstance" {
            let [obj, Expr::Var(tn, _)] = args else {
                return Err(format!("line {line}: isinstance takes a value and a class name"));
            };
            if !self.types.contains_key(tn) {
                return Err(format!("line {line}: isinstance needs a class name, '{tn}' is not one"));
            }
            let ot = self.expr_ref(obj)?;
            match &ot {
                Ty::Named(o) if self.is_subclass(tn, o) || self.is_subclass(o, tn) || self.is_protocol(tn) || self.is_protocol(o) => {}
                _ => return Err(format!("line {line}: a {ot} can never be a {tn}")),
            }
            self.emit("mov rdi, rax");
            self.emit(&format!("lea rsi, [rip + .LD_{}]", generics::mangle(tn)));
            self.call(if self.is_protocol(tn) { "rt_implements" } else { "rt_isinstance" });
            return Ok(Some(Ty::Bool));
        }
        if name.starts_with("__") {
            if let Some(t) = self.intrinsic(name, args, line)? {
                return Ok(Some(t));
            }
        }
        if name == "spawn" && !self.sigs.contains_key("spawn") {
            return self.spawn_call(args, line).map(Some);
        }
        // move(x): use a variable by value, so a match can consume it.
        if name == "move" && !self.sigs.contains_key("move") {
            let [arg] = args else {
                return Err(format!("line {line}: move takes 1 argument"));
            };
            return self.expr_hint(arg, hint).map(Some);
        }
        if let Some(r) = self.std_special_call(name, args, line)? {
            return Ok(r);
        }
        // Some(x), Ok(x), Err(e): shorthand for Option.Some(x), Result.Ok(x), Result.Err(e).
        if matches!(name, "Some" | "Ok" | "Err") && !self.sigs.contains_key(name) && !self.types.contains_key(name) {
            let base = if name == "Some" { "Option" } else { "Result" };
            let head = Expr::Var(base.to_string(), line);
            return Ok(self.method(&head, name, args, line, hint)?.map(|(t, _)| t));
        }
        // Generic function: first(xs) or first[i64](xs)
        {
            let refs: Vec<&Expr> = args.iter().collect();
            if let Some(inst) = self.generic_call(name, &refs, hint, line)? {
                let sig = self.sigs[&inst].clone();
                return self.call_sig(&sig, &inst, &refs, line);
            }
        }
        // Generic class: Box(5) or Box[i64](5)
        if let Some(t) = self.generic_construct(name, args, hint, line)? {
            return Ok(Some(t));
        }
        if name.contains('[') {
            if let Some(Ty::App(base, targs)) = generics::parse_ty(name, &HashSet::new()) {
                if self.generic_types.contains_key(&base) {
                    let inst = self.instantiate_type(&base, &targs, line)?;
                    return self.construct_struct(&inst, args, line).map(Some);
                }
            }
        }
        if name == "cls" && self.vars.contains_key("$cls") && !self.vars.contains_key("cls") {
            let owner = self.cur.cls.clone().unwrap_or_default();
            if self.find_method(&owner, "__init__").is_some() {
                return self.construct_dynamic(&owner, args, line).map(Some);
            }
        }
        if self.is_type_name(name) {
            let tn = self.type_name_of(name);
            return self.construct_struct(&tn, args, line).map(Some);
        }
        let sig = self.lookup(name, line)?;
        let refs: Vec<&Expr> = args.iter().collect();
        self.call_sig(&sig, name, &refs, line)
    }

    /// Call a function with the given signature. Each argument is moved, borrowed or mutably
    /// borrowed according to its parameter.
    fn call_sig(&mut self, sig: &Sig, name: &str, args: &[&Expr], line: usize) -> R<Option<Ty>> {
        let bound = self.bind_args(name, &sig.names, &sig.defaults, args, line)?;
        // (variable, exclusive) for every argument rooted in a variable, to reject aliasing like
        // f(xs, xs) when one of them may change or move xs.
        let mut uses: Vec<(String, bool)> = Vec::new();
        let mut held: Vec<usize> = Vec::new();
        for (a, pty) in bound.iter().zip(&sig.params) {
            let a: &Expr = a;
            let (kind, inner) = split_ref(pty);
            let exclusive = match kind {
                Kind::Owned => inner.is_heap(),
                Kind::Ref => false,
                Kind::MutRef => true,
            };
            if let Some(root) = root_var(a) {
                if uses.iter().any(|(n, ex)| n == root && (*ex || exclusive)) {
                    return Err(format!(
                        "line {line}: '{root}' is used twice in this call, and one use moves it or borrows it mutably"
                    ));
                }
                uses.push((root.to_string(), exclusive));
            }
            self.closure_borrow = kind != Kind::Owned && matches!(inner, Ty::Fn(..)) && matches!(a, Expr::Lambda(..));
            if self.closure_borrow {
                self.check_lambda_borrows(a, &mut uses, line)?;
            }
            let got = match kind {
                Kind::Owned => self.expr_hint(a, Some(&inner))?,
                Kind::Ref => self.expr_ref_hint(a, Some(&inner))?,
                Kind::MutRef if !inner.is_heap() => self.place_addr(a, line)?,
                Kind::MutRef => {
                    self.require_mut_place(a, line)?;
                    self.expr_ref_hint(a, Some(&inner))?
                }
            };
            self.closure_borrow = false;
            if !self.compatible(&got, &inner) {
                return Err(format!("line {line}: {name} expects {pty}, got {got}"));
            }
            if kind == Kind::Owned {
                held.extend(self.hold_owned(&inner));
            }
            self.emit("push rax");
            self.depth += 1;
        }
        // A call through a protocol value: find the object's table first (the receiver is the
        // first argument pushed), keeping the target in r11 across the pops.
        let through_protocol = if let Some((proto, slot)) = &sig.islot {
            self.emit(&format!("mov rdi, [rsp + {}]", 8 * (bound.len() - 1)));
            self.emit("mov rdi, [rdi + 16]");
            self.emit(&format!("lea rsi, [rip + .LD_{}]", generics::mangle(proto)));
            self.call("rt_itable");
            self.emit(&format!("mov r11, [rax + {}]", 8 * slot));
            true
        } else {
            false
        };
        for i in (0..bound.len()).rev() {
            self.emit(&format!("pop {}", ARG_REGS[i]));
            self.depth -= 1;
        }
        self.release_held(&held); // the callee owns the arguments now
        if through_protocol {
            self.call_reg("r11");
            return Ok(sig.ret.clone());
        }
        if sig.init_call {
            // The object's own class decides which __init__ runs (rdi is the new object).
            self.emit("mov rax, [rdi + 16]");
            self.emit("mov rax, [rax + 96]");
            self.call_reg("rax");
            return Ok(sig.ret.clone());
        }
        match sig.vslot {
            Some(slot) => {
                // Virtual call: the object's class (its descriptor) says which method runs.
                self.emit("mov rax, [rdi + 16]");
                self.emit("mov rax, [rax + 72]");
                self.emit(&format!("mov rax, [rax + {}]", 8 * slot));
                self.call_reg("rax");
            }
            None => self.call(&sig.sym),
        }
        Ok(sig.ret.clone())
    }

    /// Match call arguments to parameters: positional ones first, then `name=value`, then the
    /// parameter's default. Defaults are constant expressions lowered at the call site.
    fn bind_args<'a>(
        &self,
        what: &str,
        names: &[String],
        defaults: &'a [Option<Expr>],
        args: &[&'a Expr],
        line: usize,
    ) -> R<Vec<&'a Expr>> {
        // Parameters named `__x` are internal to the file that defines the function (the prelude's
        // runtime handles): other code cannot pass them, and cannot call what needs them.
        let internal = |i: usize| is_private_name(&names[i]) && line / crate::modules::FILE_STRIDE != 1 && !self.library_call;
        if (0..names.len()).any(|i| internal(i) && defaults.get(i).is_none_or(|d| d.is_none())) {
            return Err(format!(
                "line {line}: {what} cannot be created or called directly: it takes a runtime handle that only the library can make (use spawn to get a Task)"
            ));
        }
        let public = (0..names.len()).filter(|&i| !internal(i)).count();
        let mut slots: Vec<Option<&'a Expr>> = vec![None; names.len()];
        let mut seen_kw = false;
        for (i, a) in args.iter().enumerate() {
            match a {
                Expr::Kw(n, v, kline) => {
                    seen_kw = true;
                    let Some(p) = names.iter().position(|x| x == n).filter(|&p| n != "_" && !internal(p)) else {
                        return Err(format!("line {kline}: {what}() has no parameter named '{n}'"));
                    };
                    if slots[p].is_some() {
                        return Err(format!("line {kline}: {what}() got more than one value for '{n}'"));
                    }
                    slots[p] = Some(&**v);
                }
                e => {
                    if seen_kw {
                        return Err(format!("line {line}: in a call to {what}(), a positional argument follows a keyword argument"));
                    }
                    if i >= names.len() || internal(i) {
                        return Err(format!("line {line}: {what} takes {} argument(s), got {}", public, args.len()));
                    }
                    slots[i] = Some(e);
                }
            }
        }
        let mut out = Vec::with_capacity(names.len());
        for (i, s) in slots.into_iter().enumerate() {
            match (s, defaults.get(i).and_then(|d| d.as_ref())) {
                (Some(e), _) | (None, Some(e)) => out.push(e),
                (None, None) => return Err(format!("line {line}: {what}() is missing the argument '{}'", names[i])),
            }
        }
        Ok(out)
    }

    /// A default must be a constant: literals, arithmetic on them, lists of them, unit variants and
    /// constructors of constants. It is lowered at every call that omits the argument.
    fn is_const_default(&self, e: &Expr) -> bool {
        let is_type = |x: &Expr| matches!(x, Expr::Var(n, _) if self.types.contains_key(n));
        match e {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) => true,
            Expr::Neg(x, _) | Expr::Compl(x, _) => self.is_const_default(x),
            Expr::Bin(_, a, b, _) => self.is_const_default(a) && self.is_const_default(b),
            Expr::List(v, _) => v.iter().all(|x| self.is_const_default(x)),
            Expr::Field(o, _, _) => is_type(o),
            Expr::Method(o, _, args, _) => is_type(o) && args.iter().all(|x| self.is_const_default(x)),
            Expr::Call(n, args, _) => self.types.contains_key(n) && args.iter().all(|x| self.is_const_default(x)),
            Expr::Kw(_, v, _) => self.is_const_default(v),
            Expr::Tuple(v, _) => v.iter().all(|x| self.is_const_default(x)),
            _ => false,
        }
    }

    /// `x`, `x[i]`, ... must be something that may be changed in place.
    fn require_mut_place(&self, e: &Expr, line: usize) -> R<()> {
        let Some(root) = root_var(e) else {
            return Err(format!("line {line}: only a variable (or an item of one) can be changed in place"));
        };
        match self.vars.get(root) {
            Some(v) if v.kind == Kind::Ref => Err(format!(
                "line {line}: cannot change '{root}': it is a shared borrow (declare the parameter as mut[...])"
            )),
            Some(_) => Ok(()),
            None if !self.cur.is_main && !self.global_decl.contains(root) => Err(format!(
                "line {line}: cannot change the global '{root}' from a function without declaring it `global {root}`"
            )),
            None => Ok(()),
        }?;
        if self.loop_borrows.iter().any(|n| n == root) {
            return Err(format!("line {line}: cannot change '{root}' while a loop or match is borrowing it"));
        }
        Ok(())
    }

    /// Method call on a value. Returns the result type, or None for methods that return nothing.
    fn method(&mut self, recv: &Expr, name: &str, args: &[Expr], line: usize, hint: Option<&Ty>) -> R<Option<(Ty, Own)>> {
        let want_args = |n: usize| -> R<()> {
            if args.len() != n {
                return Err(format!("line {line}: .{name}() takes {n} argument(s), got {}", args.len()));
            }
            Ok(())
        };
        if name == "try_" && args.is_empty() {
            return self.try_expr(recv, line).map(Some);
        }
        if let Some(r) = self.std_method(recv, name, args, line)? {
            return Ok(r);
        }
        // super().method(...): the parent's implementation, called directly on this object.
        if let Expr::Call(f, a, _) = recv {
            if f == "super" && a.is_empty() {
                let Some(owner) = self.cur.owner.clone() else {
                    return Err(format!("line {line}: super() only works inside a method"));
                };
                let Some(parent) = self.types[&owner].parent.clone() else {
                    return Err(format!("line {line}: {owner} has no base class, so super() has nothing to call"));
                };
                let Some(key) = self.find_method(&parent, name) else {
                    return Err(format!("line {line}: {parent} has no method '{name}'"));
                };
                let sig = self.sigs[&key].clone();
                let this = Expr::Var("self".to_string(), line);
                let mut all: Vec<&Expr> = vec![&this];
                all.extend(args.iter());
                let t = self.call_sig(&sig, &key, &all, line)?;
                return Ok(t.map(|t| {
                    let own = if t.is_heap() { Own::Owned } else { Own::Value };
                    (t, own)
                }));
            }
        }
        // Type-qualified: Point.origin(), Shape.Circle(2.0), Option.Some(5), Box[i64].make()
        let head = match recv {
            Expr::Var(tn, _) => match self.generic_type_head(tn, name, Some(args), hint, line)? {
                Some(inst) => Some(inst),
                None if self.is_type_name(tn) => Some(self.type_name_of(tn)),
                None => None,
            },
            _ => None,
        };
        if let Some(tn) = &head {
            if let Some(key) = self.find_method(tn, name) {
                let sig = self.sigs[&key].clone();
                // A classmethod gets the class it is called on (`Dog` in Dog.named(...), or its own
                // `cls` when forwarded) as a hidden first argument.
                if self.cls_builders.contains(&key) {
                    // cls(...) runs the __init__ of the class it was called on: it must accept
                    // the same arguments as the owner's.
                    let owner = key.split('.').next().unwrap_or("").to_string();
                    let forwarded = matches!(recv, Expr::Var(v, _) if v == "cls") && self.cur.cls.is_some();
                    let target = if forwarded { self.cur.cls.clone().unwrap_or_default() } else { tn.clone() };
                    if let (Some(ok), Some(tk)) = (self.find_method(&owner, "__init__"), self.find_method(&target, "__init__")) {
                        if self.sigs[&tk].params[1..] != self.sigs[&ok].params[1..] {
                            return Err(format!(
                                "line {line}: {target}.__init__ takes different parameters than {owner}.__init__, but {key} builds its instances with cls(...)"
                            ));
                        }
                    }
                }
                let class_arg = if sig.names.first().is_some_and(|n| n == "$cls") {
                    Some(if matches!(recv, Expr::Var(v, _) if v == "cls") && self.vars.contains_key("$cls") {
                        Expr::Var("$cls".to_string(), line)
                    } else {
                        Expr::Call("__class_desc".to_string(), vec![Expr::Str(tn.clone())], line)
                    })
                } else {
                    None
                };
                let mut refs: Vec<&Expr> = class_arg.iter().collect();
                refs.extend(args.iter());
                let t = self.call_sig(&sig, &key, &refs, line)?;
                return Ok(t.map(|t| {
                    let own = if t.is_heap() { Own::Owned } else { Own::Value };
                    (t, own)
                }));
            }
            let t = self.construct_variant(tn, name, Some(args), line)?;
            return Ok(Some((t, Own::Owned)));
        }
        // A method of a class or enum defined in the program.
        if name != "clone" {
            if let Ty::Named(tn) = self.type_of(recv)? {
                // A method with its own type parameters (def map_to[U](self, ...)): a template that is
                // instantiated per call, like a generic function. It is called directly, not virtually.
                let mut owner = Some(tn.clone());
                while let Some(o) = owner {
                    let tkey = format!("{o}.{name}");
                    if self.generic_funcs.contains_key(&tkey) {
                        let mut all: Vec<&Expr> = vec![recv];
                        all.extend(args.iter());
                        if let Some(inst) = self.generic_call(&tkey, &all, hint, line)? {
                            let sig = self.sigs[&inst].clone();
                            let t = self.call_sig(&sig, &inst, &all, line)?;
                            return Ok(t.map(|t| {
                                let own = if t.is_heap() { Own::Owned } else { Own::Value };
                                (t, own)
                            }));
                        }
                    }
                    owner = self.types.get(&o).and_then(|t| t.parent.clone());
                }
                if let Some(key) = self.find_method(&tn, name) {
                    let mut sig = self.sigs[&key].clone();
                    if sig.names.first().is_some_and(|n| n == "$cls") {
                        return Err(format!("line {line}: '{name}' is a classmethod: call it on the class, as {tn}.{name}(...)"));
                    }
                    if !sig.names.first().is_some_and(|n| n == "self") {
                        return Err(format!("line {line}: '{name}' is a @staticmethod: call it on the class, as {tn}.{name}(...), not on an instance"));
                    }
                    // A method of a class that has subclasses is looked up in the object's own class.
                    if self.has_children.contains(&tn) {
                        sig.vslot = self.vt_layout.get(&tn).and_then(|l| l.iter().position(|m| m == name));
                    }
                    // On a protocol value the object's own class decides which method runs.
                    if self.is_protocol(&tn) {
                        sig.islot = self.proto_methods(&tn).iter().position(|m| m == name).map(|i| (tn.clone(), i));
                    }
                    let mut all: Vec<&Expr> = vec![recv];
                    all.extend(args.iter());
                    let t = self.call_sig(&sig, &key, &all, line)?;
                    return Ok(t.map(|t| {
                        let own = if t.is_heap() { Own::Owned } else { Own::Value };
                        (t, own)
                    }));
                }
                // A method with type parameters of its own (`Option.map[U]`): infer them, instantiate.
                let gkey = format!("{tn}.{name}");
                if self.generic_funcs.contains_key(&gkey) {
                    let mut all: Vec<&Expr> = vec![recv];
                    all.extend(args.iter());
                    if let Some(inst) = self.generic_call(&gkey, &all, hint, line)? {
                        let sig = self.sigs[&inst].clone();
                        let t = self.call_sig(&sig, &inst, &all, line)?;
                        return Ok(t.map(|t| {
                            let own = if t.is_heap() { Own::Owned } else { Own::Value };
                            (t, own)
                        }));
                    }
                }
                // A field holding a function value, called like a method: self.callback(x)
                if let Some(Ty::Fn(ps, ret)) = self.struct_fields(&tn).and_then(|fs| fs.into_iter().find(|f| f.0 == name)).map(|f| f.1) {
                    let callee = Expr::Field(Box::new(recv.clone()), name.to_string(), line);
                    let r = self.call_fn_value(&callee, args, &ps, ret.as_deref(), line)?;
                    return Ok(r.map(|t| {
                        let own = if t.is_heap() { Own::Owned } else { Own::Value };
                        (t, own)
                    }));
                }
            }
        }
        if name == "clone" {
            want_args(0)?;
            let t = self.expr_ref(recv)?;
            return match &t {
                // A function value is an object (the code pointer and what it captured), so it clones like one.
                Ty::Named(_) | Ty::Fn(..) => {
                    self.emit("mov rdi, rax");
                    self.call("rt_obj_clone");
                    Ok(Some((t, Own::Owned)))
                }
                Ty::Str => {
                    self.emit("mov rdi, rax");
                    self.call("rt_str_clone");
                    Ok(Some((t, Own::Owned)))
                }
                Ty::List(_) => {
                    self.emit("mov rdi, rax");
                    self.call("rt_list_clone");
                    Ok(Some((t, Own::Owned)))
                }
                Ty::Tuple(_) => {
                    self.emit("mov rdi, rax");
                    self.call("rt_tuple_clone");
                    Ok(Some((t, Own::Owned)))
                }
                _ => Ok(Some((t, Own::Value))),
            };
        }
        // Everything else changes a list (or dict) in place.
        if let Ok(t) = self.type_of(recv) {
            if !matches!(t, Ty::List(_)) {
                return Err(format!("line {line}: {t} has no method '{name}'"));
            }
        }
        self.require_mut_place(recv, line)?;
        let rt = self.expr_ref(recv)?;
        match (&rt, name) {
            (Ty::List(elem), "append") => {
                want_args(1)?;
                self.emit("push rax");
                self.depth += 1;
                let got = self.expr_hint(&args[0], Some(elem))?; // the item moves into the list
                if !self.compatible(&got, elem) {
                    return Err(format!("line {line}: this list holds {elem}, cannot append {got}"));
                }
                self.emit("mov rsi, rax");
                self.emit("pop rdi");
                self.depth -= 1;
                self.call("rt_list_append");
                Ok(None)
            }
            (Ty::List(elem), "pop") => {
                want_args(0)?;
                self.emit("mov rdi, rax");
                self.emit(&format!("mov rsi, {}", line % 1_000_000));
                self.call("rt_list_pop"); // the item moves out of the list
                let own = if elem.is_heap() { Own::Owned } else { Own::Value };
                Ok(Some(((**elem).clone(), own)))
            }
            _ => Err(format!("line {line}: {rt} has no method '{name}'")),
        }
    }

    // ---- expressions -----------------------------------------------------------------------

    /// Lower `e` into rax without deciding who owns the result; the caller does (see Own).
    fn lower(&mut self, e: &Expr, hint: Option<&Ty>) -> R<(Ty, Own)> {
        let fresh = |t: Ty| {
            let own = if t.is_heap() { Own::Owned } else { Own::Value };
            (t, own)
        };
        match e {
            Expr::Int(n) => Ok((self.int_literal(*n, hint, 0)?, Own::Value)),
            Expr::Float(x) => {
                self.emit(&format!("mov rax, {}", x.to_bits() as i64));
                Ok((Ty::Float, Own::Value))
            }
            Expr::Bool(b) => {
                self.emit(&format!("mov rax, {}", *b as i32));
                Ok((Ty::Bool, Own::Value))
            }
            Expr::Str(s) => {
                let i = self.str_lit(s);
                self.emit(&format!("lea rax, [rip + .LC{i}]"));
                Ok((Ty::Str, Own::Owned)) // immortal: dropping it does nothing
            }
            Expr::Var(name, line)
                if (name == "None" || name == "Nothing") && !self.vars.contains_key(name) && !self.globals.contains_key(name) =>
            {
                self.field_expr(&Expr::Var("Option".to_string(), *line), "Nothing", *line, hint)
            }
            Expr::Var(name, _) if self.std_const(name).is_some() => {
                let v = self.std_const(name).unwrap();
                self.emit(&format!("mov rax, {}", v.to_bits() as i64));
                Ok((Ty::Float, Own::Value))
            }
            Expr::Var(name, line) => self.lower_var(name, *line),
            Expr::Not(inner, line) => {
                if self.expr(inner)? != Ty::Bool {
                    return Err(format!("line {line}: 'not' needs a bool"));
                }
                self.emit("xor rax, 1");
                Ok((Ty::Bool, Own::Value))
            }
            Expr::Neg(inner, line) => {
                if !matches!(&**inner, Expr::Int(_)) {
                    if let Some(t) = self.unary_overload(inner, "__neg__")? {
                        return Ok(fresh(t));
                    }
                }
                if let Expr::Int(n) = &**inner {
                    return Ok((self.int_literal(-*n, hint, *line)?, Own::Value)); // so that -128 fits an i8
                }
                match self.expr_hint(inner, hint)? {
                    Ty::Int(t) if t.signed() => {
                        self.emit("neg rax");
                        self.finish_int(t, "o");
                        Ok((Ty::Int(t), Own::Value))
                    }
                    Ty::Float => {
                        self.emit("btc rax, 63"); // flip the sign bit, so -0.0 stays distinct from 0.0
                        Ok((Ty::Float, Own::Value))
                    }
                    t => Err(format!("line {line}: unary '-' needs a signed number, found {t}")),
                }
            }
            Expr::Compl(inner, _) if self.unary_overload_possible(inner, "__invert__") => {
                let t = self.unary_overload(inner, "__invert__")?.expect("checked");
                Ok(fresh(t))
            }
            Expr::Compl(inner, line) => match self.expr_hint(inner, hint)? {
                Ty::Int(t) => {
                    self.emit("not rax");
                    self.canon(t);
                    Ok((Ty::Int(t), Own::Value))
                }
                t => Err(format!("line {line}: '~' needs an integer, found {t}")),
            },
            Expr::Logic(is_and, l, r, line) => {
                let id = self.label();
                let word = if *is_and { "and" } else { "or" };
                if self.expr(l)? != Ty::Bool {
                    return Err(format!("line {line}: '{word}' needs bool operands"));
                }
                self.emit("cmp rax, 0");
                self.emit(&format!("{} .Llog{id}", if *is_and { "je" } else { "jne" }));
                if self.expr(r)? != Ty::Bool {
                    return Err(format!("line {line}: '{word}' needs bool operands"));
                }
                self.place(&format!(".Llog{id}"));
                Ok((Ty::Bool, Own::Value))
            }
            Expr::Bin(op, l, r, line) => {
                let shift = matches!(op, Op::Shl | Op::Shr);
                let membership = matches!(op, Op::In | Op::NotIn);
                let comparison = matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge);
                // The result type of arithmetic is the operand type, so the expected type flows in.
                let lhint = if comparison || membership { None } else { hint.cloned() };
                // An untyped literal on the left takes its type from the right operand.
                let lt = if !shift && is_literal_expr(l) && !is_literal_expr(r) {
                    let rty = self.type_of(r)?;
                    let want = match (&rty, membership) {
                        (Ty::List(e), true) => (**e).clone(),
                        (Ty::Dict(k, _), true) => (**k).clone(),
                        _ => rty,
                    };
                    self.expr_ref_hint(l, Some(&want))?
                } else {
                    self.expr_ref_hint(l, lhint.as_ref())?
                };
                self.emit("push rax");
                self.depth += 1;
                let rhint = if shift || membership { None } else { Some(lt.clone()) };
                // Operators only look at their operands: heap values are borrowed, not moved.
                let rt = self.expr_ref_hint(r, rhint.as_ref())?;
                self.emit("mov rcx, rax");
                self.emit("pop rax");
                self.depth -= 1;
                Ok(fresh(self.binop(*op, lt, rt, *line)?))
            }
            Expr::Slice(s, lo, hi, line) => {
                let st = self.expr_ref(s)?;
                if !matches!(st, Ty::Str | Ty::List(_)) {
                    return Err(format!("line {line}: only strings and lists can be sliced"));
                }
                self.emit("push rax");
                self.depth += 1;
                self.slice_bound(lo.as_deref(), "0", *line)?;
                self.emit("push rax");
                self.depth += 1;
                self.slice_bound(hi.as_deref(), "9223372036854775807", *line)?;
                self.emit("mov rdx, rax");
                self.emit("pop rsi");
                self.emit("pop rdi");
                self.depth -= 2;
                self.call(if st == Ty::Str { "rt_str_slice" } else { "rt_list_slice" }); // a copy
                Ok((st, Own::Owned))
            }
            Expr::List(elems, line) => {
                let mut elem_ty = match hint {
                    Some(Ty::List(t)) => Some((**t).clone()),
                    _ => None,
                };
                if elem_ty.is_none() {
                    // No expected type: take it from the first item whose type can be determined
                    // on its own (so `[[], [1]]` works even though `[]` alone cannot be typed).
                    elem_ty = elems.iter().find_map(|el| self.type_of(el).ok());
                }
                let Some(elem_ty) = elem_ty else {
                    return Err(format!("line {line}: cannot tell what an empty list holds; write e.g. xs: list[int] = []"));
                };
                // Lower every item (each moves into the list) onto the stack, then build the
                // list from them in one runtime call.
                let mut held: Vec<usize> = Vec::new();
                for el in elems {
                    let got = self.expr_hint(el, Some(&elem_ty))?;
                    if !self.compatible(&got, &elem_ty) {
                        return Err(format!("line {line}: list items must all have one type: found {got} after {elem_ty}"));
                    }
                    held.extend(self.hold_owned(&elem_ty));
                    self.emit("push rax");
                    self.depth += 1;
                }
                self.emit(&format!("mov rdi, {}", elems.len()));
                self.emit(&format!("mov rsi, {}", elem_ty.tag()));
                self.emit("mov rdx, rsp");
                self.call("rt_list_from_rev");
                self.release_held(&held);
                if !elems.is_empty() {
                    self.emit(&format!("add rsp, {}", 8 * elems.len()));
                    self.depth -= elems.len();
                }
                Ok((Ty::List(Box::new(elem_ty)), Own::Owned))
            }
            Expr::Index(obj, idx, line) if matches!(self.type_of(obj), Ok(Ty::Dict(..))) => self.dict_index(obj, idx, *line),
            Expr::Index(obj, idx, line) if matches!(self.type_of(obj)?, Ty::Tuple(_)) => self.tuple_index(obj, idx, *line),
            Expr::Tuple(elems, _) => self.tuple_literal(elems, hint),
            Expr::FString(pieces, line) => self.fstring(pieces, *line),
            Expr::Index(obj, idx, line) if matches!(self.type_of(obj)?, Ty::Named(_)) => {
                let Ty::Named(tn) = self.type_of(obj)? else { unreachable!() };
                let Some(key) = self.find_method(&tn, "__getitem__") else {
                    return Err(format!("line {line}: a {tn} cannot be indexed: define __getitem__"));
                };
                let sig = self.sigs[&key].clone();
                let t = self.call_sig(&sig, &key, &[&**obj, &**idx], *line)?.expect("__getitem__ returns a value");
                Ok(fresh(t))
            }
            Expr::Index(obj, idx, line) => {
                let ot = self.expr_ref(obj)?;
                self.emit("push rax");
                self.depth += 1;
                self.int_operand(idx, "index", *line)?;
                self.emit("mov rsi, rax");
                self.emit("pop rdi");
                self.depth -= 1;
                self.emit(&format!("mov rdx, {}", line % 1_000_000));
                match ot {
                    Ty::Str => {
                        self.call("rt_str_index");
                        Ok((Ty::Str, Own::Owned))
                    }
                    Ty::List(elem) => {
                        self.call("rt_list_get");
                        let own = if elem.is_heap() { Own::Borrowed } else { Own::Value };
                        Ok((*elem, own))
                    }
                    other => Err(format!("line {line}: a {other} cannot be indexed")),
                }
            }
            Expr::Dict(items, line) => self.dict_literal(items, hint, *line),
            Expr::Lambda(params, body, line) => self.lower_lambda(params, body, *line, hint),
            Expr::CallValue(callee, args, line) => {
                let Ty::Fn(ps, ret) = self.type_of(callee)? else {
                    return Err(format!("line {line}: only a function value can be called"));
                };
                let t = self.call_fn_value(callee, args, &ps, ret.as_deref(), *line)?;
                let t = t.ok_or(format!("line {line}: this function value returns nothing"))?;
                Ok(fresh(t))
            }
            Expr::Field(obj, name, line) => self.field_expr(obj, name, *line, hint),
            Expr::Kw(name, _, line) => Err(format!("line {line}: '{name}=...' is only allowed inside a call's arguments")),
            Expr::Method(recv, name, args, line) => {
                self.method(recv, name, args, *line, hint)?.ok_or(format!("line {line}: '{name}' returns nothing"))
            }
            Expr::Call(name, args, _) if name == "__class_desc" => {
                let Some(Expr::Str(c)) = args.first() else { unreachable!("built by the compiler") };
                self.emit(&format!("lea rax, [rip + .LD_{}]", generics::mangle(c)));
                Ok((Ty::INT, Own::Value))
            }
            Expr::Call(name, args, line) => {
                if name == "print" {
                    return Err(format!("line {line}: print returns nothing and cannot be used in an expression"));
                }
                let t = self.call_named(name, args, *line, hint)?.ok_or(format!("line {line}: '{name}' returns nothing"))?;
                Ok(fresh(t))
            }
        }
    }

    /// Lower `e` into rax and require an integer (`what` names the role in the error).
    fn int_operand(&mut self, e: &Expr, what: &str, line: usize) -> R<()> {
        match self.expr(e)? {
            Ty::Int(_) => Ok(()),
            t => Err(format!("line {line}: a {what} must be an integer, found {t}")),
        }
    }

    /// Lower one slice bound (or the default when omitted) into rax; it must be an integer.
    fn slice_bound(&mut self, e: Option<&Expr>, default: &str, line: usize) -> R<()> {
        match e {
            Some(e) => {
                if !matches!(self.expr(e)?, Ty::Int(_)) {
                    return Err(format!("line {line}: slice bounds must be integers"));
                }
            }
            None => self.emit(&format!("mov rax, {default}")),
        }
        Ok(())
    }

    /// Binary operators. Heap operands are only borrowed: the runtime reads them and returns a
    /// fresh value (or a bool), so nothing needs to be dropped here.
    fn binop(&mut self, op: Op, lt: Ty, rt: Ty, line: usize) -> R<Ty> {
        if let Some(t) = self.try_overload(op, &lt, &rt) {
            return Ok(t);
        }
        if let Some(t) = self.try_std_binop(op, &lt, &rt) {
            return Ok(t);
        }
        let equality = matches!(op, Op::Eq | Op::Ne);
        let membership = matches!(op, Op::In | Op::NotIn);
        let negate = matches!(op, Op::Ne | Op::NotIn);
        // lhs is in rax, rhs in rcx.
        let (sym, result) = match (&lt, &rt, op) {
            (Ty::Str, Ty::Str, Op::Add) => ("rt_str_concat", Ty::Str),
            (Ty::Str, Ty::Str, Op::Eq | Op::Ne) => ("rt_str_eq", Ty::Bool),
            (Ty::List(a), Ty::List(b), Op::Add) if a == b => ("rt_list_concat", lt.clone()),
            (Ty::List(a), Ty::List(b), Op::Eq | Op::Ne) if a == b => ("rt_list_eq", Ty::Bool),
            (Ty::Tuple(a), Ty::Tuple(b), Op::Eq | Op::Ne) if a == b => ("rt_tuple_eq", Ty::Bool),
            (Ty::Named(a), Ty::Named(b), Op::Eq | Op::Ne) if self.is_subclass(a, b) || self.is_subclass(b, a) => {
                ("rt_obj_eq", Ty::Bool)
            }
            (Ty::Str, Ty::Str, Op::In | Op::NotIn) => ("rt_str_contains", Ty::Bool),
            (needle, Ty::List(elem), Op::In | Op::NotIn) if needle == &**elem => ("rt_list_contains", Ty::Bool),
            _ => ("", Ty::Bool),
        };
        if !sym.is_empty() {
            // `in` takes the container first.
            let (first, second) = if membership { ("rcx", "rax") } else { ("rax", "rcx") };
            self.emit(&format!("mov rdi, {first}"));
            self.emit(&format!("mov rsi, {second}"));
            self.call(sym);
            if negate {
                self.emit("xor rax, 1");
            }
            return Ok(result);
        }
        let sym_of = op_symbol(op);
        match (&lt, &rt) {
            _ if membership => Err(format!("line {line}: 'in' cannot look for a {lt} in a {rt}")),
            (Ty::Bool, Ty::Bool) if equality => Ok(self.int_compare(op, false)),
            (Ty::Int(a), Ty::Int(_)) if matches!(op, Op::Shl | Op::Shr) => Ok(self.int_op(op, *a)),
            (Ty::Int(a), Ty::Int(_)) if op == Op::Pow => Ok(self.int_pow(*a)),
            (Ty::Int(_), Ty::Int(_)) if op == Op::TrueDiv => {
                Err(format!("line {line}: '/' is for floats; use // for integer division"))
            }
            (Ty::Int(a), Ty::Int(b)) if a == b || self.runtime => Ok(self.int_op(op, *a)), // runtime code: the left type wins
            (Ty::Float, Ty::Float) => self.float_op(op, line),
            _ if lt == rt => Err(format!("line {line}: '{sym_of}' does not work on {lt} values")),
            _ => Err(format!(
                "line {line}: '{sym_of}' needs both sides to have the same type, found {lt} and {rt} \
                 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))"
            )),
        }
    }
}
