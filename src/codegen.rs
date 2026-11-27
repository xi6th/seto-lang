//! Type-checks and emits x86-64 assembly (GNU as, Intel syntax, System V ABI).
//! Every expression leaves its result in rax. Each function has its own locals
//! at [rbp - 8*(slot+1)]; arguments arrive in rdi, rsi, rdx, rcx, r8, r9.

use crate::parser::{Expr, Func, Op, Program, Stmt, Ty};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

#[derive(Clone)]
struct Sig {
    sym: String,
    params: Vec<Ty>,
    ret: Option<Ty>,
}

struct Builtin {
    name: &'static str,
    sym: &'static str,
    params: &'static [Ty],
    ret: Option<Ty>,
}

const BUILTINS: &[Builtin] = &[
    Builtin { name: "tcp_open", sym: "rt_tcp_open", params: &[Ty::Str, Ty::Int], ret: Some(Ty::Bool) },
    Builtin { name: "len", sym: "rt_str_len", params: &[Ty::Str], ret: Some(Ty::Int) },
    Builtin { name: "sleep_ms", sym: "rt_sleep_ms", params: &[Ty::Int], ret: None },
];

/// Conversion functions that accept several argument types; handled in `convert`.
const CONVERSIONS: [&str; 3] = ["int", "float", "str"];

const ARG_REGS: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];

/// The function currently being generated.
struct Cur {
    sym: String,
    ret: Option<Ty>,
    is_main: bool,
}

pub struct Gen {
    body: String,
    strings: Vec<String>,
    vars: HashMap<String, (usize, Ty)>,
    globals: BTreeMap<String, Ty>,   // top-level variables, stored in .bss
    global_decl: HashSet<String>,    // names declared `global` in the current function
    loops: Vec<(String, String)>,    // (continue label, break label) of enclosing loops
    sigs: HashMap<String, Sig>,
    cur: Cur,
    labels: usize,
    depth: usize, // 8-byte temporaries currently pushed (for 16-byte call alignment)
}

type R<T> = Result<T, String>;

/// Heap values are reference counted: every expression of a heap type yields an owned reference.
fn is_heap(t: Ty) -> bool {
    matches!(t, Ty::Str)
}

fn always_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return(..)) => true,
        Some(Stmt::If(_, t, e, _)) => !e.is_empty() && always_returns(t) && always_returns(e),
        _ => false,
    }
}

impl Gen {
    pub fn new() -> Self {
        Gen {
            body: String::new(),
            strings: Vec::new(),
            vars: HashMap::new(),
            globals: BTreeMap::new(),
            global_decl: HashSet::new(),
            loops: Vec::new(),
            sigs: HashMap::new(),
            cur: Cur { sym: String::new(), ret: None, is_main: true },
            labels: 0,
            depth: 0,
        }
    }

    pub fn compile(mut self, prog: &Program) -> R<String> {
        // Pass 1: collect signatures so functions can be called before they are defined.
        for f in &prog.funcs {
            if f.name == "print" || CONVERSIONS.contains(&f.name.as_str()) || BUILTINS.iter().any(|b| b.name == f.name) {
                return Err(format!("line {}: '{}' is a built-in and cannot be redefined", f.line, f.name));
            }
            if self.sigs.contains_key(&f.name) {
                return Err(format!("line {}: function '{}' is already defined", f.line, f.name));
            }
            if f.params.len() > ARG_REGS.len() {
                return Err(format!("line {}: '{}' has more than {} parameters", f.line, f.name, ARG_REGS.len()));
            }
            self.sigs.insert(
                f.name.clone(),
                Sig { sym: format!("seto_{}", f.name), params: f.params.iter().map(|p| p.1).collect(), ret: f.ret },
            );
        }

        // Pass 2: generate code.
        // `main` goes first: its assignments define the globals that functions may read.
        let mut text = String::new();
        let main = Func { name: "main".into(), params: vec![], ret: None, body: prog.main.clone(), line: 0 };
        text.push_str(&self.emit_function("main", &main, true)?);
        for f in &prog.funcs {
            text.push_str(&self.function(f)?);
        }

        let releases: String = self
            .globals
            .iter()
            .filter(|(_, t)| is_heap(**t))
            .map(|(n, _)| format!("    mov rdi, [rip + {}]\n    call rt_release\n", Self::global_sym(n)))
            .collect();
        let text = text.replace("    #GLOBALS#\n", &releases);

        let mut out = String::new();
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
        out.push_str(".text\n.globl main\n");
        out.push_str(&text);
        if !self.globals.is_empty() {
            out.push_str(".bss\n.balign 8\n");
            for name in self.globals.keys() {
                let _ = writeln!(out, "{}:\n    .zero 8", Self::global_sym(name));
            }
            out.push_str(".text\n");
        }
        out.push_str(".section .note.GNU-stack,\"\",@progbits\n");
        Ok(out)
    }

    fn function(&mut self, f: &Func) -> R<String> {
        let sym = self.sigs[&f.name].sym.clone();
        self.emit_function(&sym, f, false)
    }

    fn emit_function(&mut self, sym: &str, f: &Func, is_main: bool) -> R<String> {
        self.body.clear();
        self.vars.clear();
        self.depth = 0;
        self.global_decl.clear();
        self.loops.clear();
        self.cur = Cur { sym: sym.to_string(), ret: f.ret, is_main };

        for (name, ty) in &f.params {
            let slot = self.vars.len();
            self.vars.insert(name.clone(), (slot, *ty));
        }
        if f.ret.is_some() && !always_returns(&f.body) {
            return Err(format!("line {}: function '{}' may end without returning a value", f.line, f.name));
        }
        for s in &f.body {
            self.stmt(s)?;
        }

        // Heap locals (including parameters, which the callee owns) are released on return.
        let mut heap_slots: Vec<usize> = self.vars.values().filter(|v| is_heap(v.1)).map(|v| v.0).collect();
        heap_slots.sort_unstable();
        let ret_slot = if heap_slots.is_empty() { None } else { Some(self.hidden("$ret".into())) };

        let frame = (self.vars.len() * 8).div_ceil(16) * 16;
        let mut out = String::new();
        let _ = writeln!(out, "{sym}:\n    push rbp\n    mov rbp, rsp");
        if frame > 0 {
            let _ = writeln!(out, "    sub rsp, {frame}");
        }
        for (i, reg) in ARG_REGS.iter().enumerate().take(f.params.len()) {
            let _ = writeln!(out, "    mov {}, {reg}", Self::slot_addr(i));
        }
        for &slot in heap_slots.iter().filter(|&&s| s >= f.params.len()) {
            let _ = writeln!(out, "    mov qword ptr {}, 0", Self::slot_addr(slot));
        }
        out.push_str(&self.body);
        let _ = writeln!(out, ".Lret_{sym}:");
        if let Some(r) = ret_slot {
            let _ = writeln!(out, "    mov {}, rax", Self::slot_addr(r));
            for &slot in &heap_slots {
                let _ = writeln!(out, "    mov rdi, {}\n    call rt_release", Self::slot_addr(slot));
            }
            let _ = writeln!(out, "    mov rax, {}", Self::slot_addr(r));
        }
        if is_main {
            out.push_str("    #GLOBALS#\n    xor eax, eax\n");
        }
        out.push_str("    leave\n    ret\n");
        Ok(out)
    }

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

    fn str_lit(&mut self, s: &str) -> usize {
        self.strings.push(s.to_string());
        self.strings.len() - 1
    }

    /// Make the value in rax usable as `want`: identical types pass, an Int widens to a Float.
    fn coerce(&mut self, got: Ty, want: Ty) -> bool {
        if got == want {
            return true;
        }
        if got == Ty::Int && want == Ty::Float {
            self.emit("cvtsi2sd xmm0, rax");
            self.emit("movq rax, xmm0");
            return true;
        }
        false
    }

    fn release_rax(&mut self) {
        self.emit("mov rdi, rax");
        self.call("rt_release");
    }

    fn global_sym(name: &str) -> String {
        format!("seto_g_{name}")
    }

    /// Hidden compiler-made local (loop counters); the `$` keeps it clear of user names.
    fn hidden(&mut self, tag: String) -> usize {
        let slot = self.vars.len();
        self.vars.insert(tag, (slot, Ty::Int));
        slot
    }

    /// Store rax into variable `name` of type `got`, declaring it on first assignment.
    /// Top-level variables are globals; in functions they are locals unless declared `global`.
    fn store_var(&mut self, name: &str, mut got: Ty, line: usize) -> R<()> {
        let mismatch = |want: Ty, got: Ty| format!("line {line}: '{name}' is {want:?}, cannot assign {got:?}");
        let loc = if let Some(&(slot, want)) = self.vars.get(name) {
            if !self.coerce(got, want) {
                return Err(mismatch(want, got));
            }
            got = want;
            Self::slot_addr(slot)
        } else if (self.cur.is_main && !name.starts_with('$')) || self.global_decl.contains(name) {
            match self.globals.get(name).copied() {
                Some(want) => {
                    if !self.coerce(got, want) {
                        return Err(mismatch(want, got));
                    }
                    got = want;
                }
                None => {
                    self.globals.insert(name.to_string(), got);
                }
            }
            format!("[rip + {}]", Self::global_sym(name))
        } else {
            let slot = self.vars.len();
            self.vars.insert(name.to_string(), (slot, got));
            Self::slot_addr(slot)
        };
        if is_heap(got) {
            // The variable owns its value: drop the old one (null before the first assignment).
            self.emit("push rax");
            self.depth += 1;
            self.emit(&format!("mov rdi, {loc}"));
            self.call("rt_release");
            self.emit("pop rax");
            self.depth -= 1;
        }
        self.emit(&format!("mov {loc}, rax"));
        Ok(())
    }

    fn load_var(&mut self, name: &str, line: usize) -> R<Ty> {
        let (loc, ty) = if let Some(&(slot, ty)) = self.vars.get(name) {
            (Self::slot_addr(slot), ty)
        } else if let Some(&ty) = self.globals.get(name) {
            (format!("[rip + {}]", Self::global_sym(name)), ty)
        } else {
            return Err(format!("line {line}: unknown variable '{name}'"));
        };
        self.emit(&format!("mov rax, {loc}"));
        if is_heap(ty) {
            // Reading a heap variable yields a new owned reference; null means never assigned.
            let id = self.label();
            let msg = self.str_lit(&format!("variable '{name}' used before assignment"));
            self.emit("test rax, rax");
            self.emit(&format!("jnz .Lbound{id}"));
            self.emit(&format!("lea rdi, [rip + .LC{msg}]"));
            self.call("rt_die");
            self.place(&format!(".Lbound{id}"));
            self.emit("mov rdi, rax");
            self.call("rt_retain");
        }
        Ok(ty)
    }

    fn slot_addr(slot: usize) -> String {
        format!("[rbp - {}]", 8 * (slot + 1))
    }

    fn stmt(&mut self, s: &Stmt) -> R<()> {
        match s {
            Stmt::Assign(name, e, line) => {
                let got = self.expr(e)?;
                self.store_var(name, got, *line)?;
            }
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
                let Some((cont, brk)) = self.loops.last().cloned() else {
                    return Err(format!("line {line}: 'break' or 'continue' outside a loop"));
                };
                let target = if matches!(s, Stmt::Break(_)) { brk } else { cont };
                self.emit(&format!("jmp {target}"));
            }
            Stmt::ForRange(name, start, stop, step, body, line) => {
                let id = self.label();
                let bounds_err = format!("line {line}: range bounds must be Ints");
                if self.expr(start)? != Ty::Int {
                    return Err(bounds_err);
                }
                let ctr = self.hidden(format!("$ctr{id}"));
                self.emit(&format!("mov {}, rax", Self::slot_addr(ctr)));
                if self.expr(stop)? != Ty::Int {
                    return Err(bounds_err);
                }
                let lim = self.hidden(format!("$lim{id}"));
                self.emit(&format!("mov {}, rax", Self::slot_addr(lim)));
                self.place(&format!(".Ltop{id}"));
                self.emit(&format!("mov rax, {}", Self::slot_addr(ctr)));
                self.emit(&format!("cmp rax, {}", Self::slot_addr(lim)));
                self.emit(&format!("{} .Lend{id}", if *step > 0 { "jge" } else { "jle" }));
                self.store_var(name, Ty::Int, *line)?;
                self.loops.push((format!(".Lcont{id}"), format!(".Lend{id}")));
                for s in body {
                    self.stmt(s)?;
                }
                self.loops.pop();
                self.place(&format!(".Lcont{id}"));
                self.emit(&format!("add qword ptr {}, {step}", Self::slot_addr(ctr)));
                self.emit(&format!("jmp .Ltop{id}"));
                self.place(&format!(".Lend{id}"));
            }
            Stmt::Pass => {}
            Stmt::Return(e, line) => {
                if self.cur.is_main {
                    return Err(format!("line {line}: 'return' outside a function"));
                }
                match (self.cur.ret, e) {
                    (Some(want), Some(e)) => {
                        let got = self.expr(e)?;
                        if !self.coerce(got, want) {
                            return Err(format!("line {line}: function returns {want:?}, found {got:?}"));
                        }
                    }
                    (Some(want), None) => return Err(format!("line {line}: return needs a {want:?} value")),
                    (None, Some(_)) => return Err(format!("line {line}: this function returns nothing; add '-> type'")),
                    (None, None) => {}
                }
                let sym = self.cur.sym.clone();
                self.emit(&format!("jmp .Lret_{sym}"));
            }
            Stmt::If(cond, then, els, line) => {
                let id = self.label();
                self.cond(cond, "if", *line)?;
                self.emit("cmp rax, 0");
                self.emit(&format!("je .Lelse{id}"));
                for s in then {
                    self.stmt(s)?;
                }
                self.emit(&format!("jmp .Lend{id}"));
                self.place(&format!(".Lelse{id}"));
                for s in els {
                    self.stmt(s)?;
                }
                self.place(&format!(".Lend{id}"));
            }
            Stmt::While(cond, body, line) => {
                let id = self.label();
                self.place(&format!(".Ltop{id}"));
                self.cond(cond, "while", *line)?;
                self.emit("cmp rax, 0");
                self.emit(&format!("je .Lend{id}"));
                self.loops.push((format!(".Ltop{id}"), format!(".Lend{id}")));
                for s in body {
                    self.stmt(s)?;
                }
                self.loops.pop();
                self.emit(&format!("jmp .Ltop{id}"));
                self.place(&format!(".Lend{id}"));
            }
            Stmt::Expr(e) => self.expr_stmt(e)?,
        }
        Ok(())
    }

    fn cond(&mut self, e: &Expr, what: &str, line: usize) -> R<()> {
        let t = self.expr(e)?;
        if t != Ty::Bool {
            return Err(format!("line {line}: '{what}' condition must be Bool, found {t:?}"));
        }
        Ok(())
    }

    /// Expression used as a statement: may be a call that returns nothing, such as print().
    fn expr_stmt(&mut self, e: &Expr) -> R<()> {
        if let Expr::Call(name, args, line) = e {
            if name == "print" {
                if args.len() != 1 {
                    return Err(format!("line {line}: print takes 1 argument"));
                }
                let t = self.expr(&args[0])?;
                self.emit("mov rdi, rax");
                self.call(match t {
                    Ty::Int => "rt_print_int",
                    Ty::Str => "rt_print_str",
                    Ty::Float => "rt_print_float",
                    Ty::Bool => "rt_print_bool",
                });
                return Ok(());
            }
            if let Some(t) = self.call_named(name, args, *line)? {
                if is_heap(t) {
                    self.release_rax();
                }
            }
            return Ok(());
        }
        let t = self.expr(e)?;
        if is_heap(t) {
            self.release_rax();
        }
        Ok(())
    }

    fn lookup(&self, name: &str, line: usize) -> R<Sig> {
        if let Some(s) = self.sigs.get(name) {
            return Ok(s.clone());
        }
        BUILTINS
            .iter()
            .find(|b| b.name == name)
            .map(|b| Sig { sym: b.sym.to_string(), params: b.params.to_vec(), ret: b.ret })
            .ok_or(format!("line {line}: unknown function '{name}'"))
    }

    /// int(x), float(x), str(x): the result type is fixed, the accepted argument types are not.
    fn convert(&mut self, name: &str, args: &[Expr], line: usize) -> R<Ty> {
        if args.len() != 1 {
            return Err(format!("line {line}: {name} takes 1 argument, got {}", args.len()));
        }
        let t = self.expr(&args[0])?;
        let (out, call): (Ty, Option<&str>) = match (name, t) {
            ("int", Ty::Int | Ty::Bool) | ("float", Ty::Float) | ("str", Ty::Str) => (self.conv_result(name), None),
            ("int", Ty::Float) => {
                self.emit("movq xmm0, rax");
                self.emit("cvttsd2si rax, xmm0");
                (Ty::Int, None)
            }
            ("float", Ty::Int | Ty::Bool) => {
                self.emit("cvtsi2sd xmm0, rax");
                self.emit("movq rax, xmm0");
                (Ty::Float, None)
            }
            ("int", Ty::Str) => (Ty::Int, Some("rt_str_to_int")),
            ("float", Ty::Str) => (Ty::Float, Some("rt_str_to_float")),
            ("str", Ty::Int) => (Ty::Str, Some("rt_str_from_int")),
            ("str", Ty::Float) => (Ty::Str, Some("rt_str_from_float")),
            ("str", Ty::Bool) => (Ty::Str, Some("rt_str_from_bool")),
            _ => return Err(format!("line {line}: cannot convert {t:?} with {name}()")),
        };
        if let Some(sym) = call {
            self.emit("mov rdi, rax");
            self.call(sym);
        }
        Ok(out)
    }

    fn conv_result(&self, name: &str) -> Ty {
        match name {
            "int" => Ty::Int,
            "float" => Ty::Float,
            _ => Ty::Str,
        }
    }

    fn call_named(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Ty>> {
        if CONVERSIONS.contains(&name) {
            return self.convert(name, args, line).map(Some);
        }
        let sig = self.lookup(name, line)?;
        if args.len() != sig.params.len() {
            return Err(format!("line {line}: {name} takes {} argument(s), got {}", sig.params.len(), args.len()));
        }
        for (a, want) in args.iter().zip(&sig.params) {
            let got = self.expr(a)?;
            if !self.coerce(got, *want) {
                return Err(format!("line {line}: {name} expects {want:?}, got {got:?}"));
            }
            self.emit("push rax");
            self.depth += 1;
        }
        for i in (0..args.len()).rev() {
            self.emit(&format!("pop {}", ARG_REGS[i]));
            self.depth -= 1;
        }
        self.call(&sig.sym);
        Ok(sig.ret)
    }

    fn expr(&mut self, e: &Expr) -> R<Ty> {
        match e {
            Expr::Int(n) => {
                self.emit(&format!("mov rax, {n}"));
                Ok(Ty::Int)
            }
            Expr::Float(x) => {
                self.emit(&format!("mov rax, {}", x.to_bits() as i64));
                Ok(Ty::Float)
            }
            Expr::Bool(b) => {
                self.emit(&format!("mov rax, {}", *b as i32));
                Ok(Ty::Bool)
            }
            Expr::Str(s) => {
                let i = self.str_lit(s);
                self.emit(&format!("lea rax, [rip + .LC{i}]"));
                Ok(Ty::Str)
            }
            Expr::Var(name, line) => {
                self.load_var(name, *line)
            }
            Expr::Not(inner, line) => {
                if self.expr(inner)? != Ty::Bool {
                    return Err(format!("line {line}: 'not' needs a Bool"));
                }
                self.emit("xor rax, 1");
                Ok(Ty::Bool)
            }
            Expr::Neg(inner, line) => match self.expr(inner)? {
                Ty::Int => {
                    self.emit("neg rax");
                    Ok(Ty::Int)
                }
                Ty::Float => {
                    self.emit("btc rax, 63"); // flip the sign bit, so -0.0 stays distinct from 0.0
                    Ok(Ty::Float)
                }
                t => Err(format!("line {line}: unary '-' needs a number, found {t:?}")),
            },
            Expr::Logic(is_and, l, r, line) => {
                let id = self.label();
                let word = if *is_and { "and" } else { "or" };
                if self.expr(l)? != Ty::Bool {
                    return Err(format!("line {line}: '{word}' needs Bool operands"));
                }
                self.emit("cmp rax, 0");
                self.emit(&format!("{} .Lend{id}", if *is_and { "je" } else { "jne" }));
                if self.expr(r)? != Ty::Bool {
                    return Err(format!("line {line}: '{word}' needs Bool operands"));
                }
                self.place(&format!(".Lend{id}"));
                Ok(Ty::Bool)
            }
            Expr::Bin(op, l, r, line) => {
                let lt = self.expr(l)?;
                self.emit("push rax");
                self.depth += 1;
                let rt = self.expr(r)?;
                self.emit("mov rcx, rax");
                self.emit("pop rax");
                self.depth -= 1;
                self.binop(*op, lt, rt, *line)
            }
            Expr::Slice(s, lo, hi, line) => {
                if self.expr(s)? != Ty::Str {
                    return Err(format!("line {line}: only strings can be sliced"));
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
                self.call("rt_str_slice");
                Ok(Ty::Str)
            }
            Expr::Call(name, args, line) => {
                if name == "print" {
                    return Err(format!("line {line}: print returns nothing and cannot be used in an expression"));
                }
                self.call_named(name, args, *line)?
                    .ok_or(format!("line {line}: '{name}' returns nothing"))
            }
        }
    }

    /// Evaluate one slice bound (or the default when omitted) into rax; it must be an Int.
    fn slice_bound(&mut self, e: Option<&Expr>, default: &str, line: usize) -> R<()> {
        match e {
            Some(e) => {
                if self.expr(e)? != Ty::Int {
                    return Err(format!("line {line}: slice bounds must be Ints"));
                }
            }
            None => self.emit(&format!("mov rax, {default}")),
        }
        Ok(())
    }

    fn binop(&mut self, op: Op, lt: Ty, rt: Ty, line: usize) -> R<Ty> {
        let numeric = |t: Ty| matches!(t, Ty::Int | Ty::Float);
        let equality = matches!(op, Op::Eq | Op::Ne);
        match (lt, rt) {
            (Ty::Str, Ty::Str) if op == Op::Add => {
                self.emit("mov rdi, rax");
                self.emit("mov rsi, rcx");
                self.call("rt_str_concat");
                return Ok(Ty::Str);
            }
            (Ty::Str, Ty::Str) if equality => {
                self.emit("mov rdi, rax");
                self.emit("mov rsi, rcx");
                self.call("rt_str_eq");
                if op == Op::Ne {
                    self.emit("xor rax, 1");
                }
                return Ok(Ty::Bool);
            }
            (Ty::Bool, Ty::Bool) if equality => return Ok(self.int_compare(op)),
            (l, r) if numeric(l) && numeric(r) => {}
            _ if equality => {
                return Err(format!("line {line}: == and != need two values of the same type, found {lt:?} and {rt:?}"));
            }
            _ => {
                let hint = if op == Op::Add { " (to join text and a number, use str(n))" } else { "" };
                return Err(format!("line {line}: {op:?} needs two numbers, found {lt:?} and {rt:?}{hint}"));
            }
        }
        if lt == Ty::Int && rt == Ty::Int && op != Op::TrueDiv {
            return Ok(self.int_op(op));
        }
        self.float_op(op, lt, rt)
    }

    fn int_compare(&mut self, op: Op) -> Ty {
        let cc = match op {
            Op::Eq => "e",
            Op::Ne => "ne",
            Op::Lt => "l",
            Op::Gt => "g",
            Op::Le => "le",
            _ => "ge",
        };
        self.emit("cmp rax, rcx");
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
        Ty::Bool
    }

    /// Integer arithmetic. `//` and `%` floor like Python (-7 // 2 == -4, -7 % 3 == 2) and
    /// stop with an error on a zero divisor instead of faulting.
    fn int_op(&mut self, op: Op) -> Ty {
        match op {
            Op::Add => self.emit("add rax, rcx"),
            Op::Sub => self.emit("sub rax, rcx"),
            Op::Mul => self.emit("imul rax, rcx"),
            Op::Div | Op::Mod => {
                let id = self.label();
                let msg = self.str_lit("integer division or modulo by zero");
                self.emit("test rcx, rcx");
                self.emit(&format!("jnz .Lnz{id}"));
                self.emit(&format!("lea rdi, [rip + .LC{msg}]"));
                self.call("rt_die");
                self.place(&format!(".Lnz{id}"));
                self.emit("cqo");
                self.emit("idiv rcx");
                // idiv truncates; when the remainder is non-zero and its sign differs from the
                // divisor's, move the quotient down by one and the remainder up by the divisor.
                self.emit("test rdx, rdx");
                self.emit(&format!("jz .Lfl{id}"));
                self.emit("mov rsi, rdx");
                self.emit("xor rsi, rcx");
                self.emit(&format!("jns .Lfl{id}"));
                self.emit("dec rax");
                self.emit("add rdx, rcx");
                self.place(&format!(".Lfl{id}"));
                if op == Op::Mod {
                    self.emit("mov rax, rdx");
                }
            }
            _ => return self.int_compare(op),
        }
        Ty::Int
    }

    /// Float arithmetic and comparisons; an Int operand is converted first.
    fn float_op(&mut self, op: Op, lt: Ty, rt: Ty) -> R<Ty> {
        for (reg, xmm, ty) in [("rax", "xmm0", lt), ("rcx", "xmm1", rt)] {
            if ty == Ty::Int {
                self.emit(&format!("cvtsi2sd {xmm}, {reg}"));
            } else {
                self.emit(&format!("movq {xmm}, {reg}"));
            }
        }
        match op {
            Op::Add | Op::Sub | Op::Mul => {
                self.emit(&format!("{}sd xmm0, xmm1", match op { Op::Add => "add", Op::Sub => "sub", _ => "mul" }));
                self.emit("movq rax, xmm0");
            }
            Op::TrueDiv => {
                let id = self.label();
                let msg = self.str_lit("float division by zero");
                self.emit("xorpd xmm2, xmm2");
                self.emit("ucomisd xmm1, xmm2");
                self.emit(&format!("jne .Lnz{id}"));
                self.emit(&format!("jp .Lnz{id}"));
                self.emit(&format!("lea rdi, [rip + .LC{msg}]"));
                self.call("rt_die");
                self.place(&format!(".Lnz{id}"));
                self.emit("divsd xmm0, xmm1");
                self.emit("movq rax, xmm0");
            }
            Op::Div | Op::Mod => {
                self.emit("movq rdi, xmm0");
                self.emit("movq rsi, xmm1");
                self.call(if op == Op::Div { "rt_float_floordiv" } else { "rt_float_mod" });
                return Ok(Ty::Float);
            }
            // Operands are ordered so that NaN makes every comparison false except !=.
            Op::Lt => self.fcmp("xmm1, xmm0", "a"),
            Op::Gt => self.fcmp("xmm0, xmm1", "a"),
            Op::Le => self.fcmp("xmm1, xmm0", "ae"),
            Op::Ge => self.fcmp("xmm0, xmm1", "ae"),
            Op::Eq | Op::Ne => {
                self.emit("ucomisd xmm0, xmm1");
                self.emit("sete al");
                self.emit("setnp cl");
                self.emit("and al, cl");
                if op == Op::Ne {
                    self.emit("xor al, 1");
                }
                self.emit("movzx rax, al");
                return Ok(Ty::Bool);
            }
        }
        Ok(if matches!(op, Op::Add | Op::Sub | Op::Mul | Op::TrueDiv) { Ty::Float } else { Ty::Bool })
    }

    fn fcmp(&mut self, operands: &str, cc: &str) {
        self.emit(&format!("ucomisd {operands}"));
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
    }
}
