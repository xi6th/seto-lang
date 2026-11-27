//! Type-checks and emits x86-64 assembly (GNU as, Intel syntax, System V ABI).
//! Every expression leaves its result in rax. Each function has its own locals
//! at [rbp - 8*(slot+1)]; arguments arrive in rdi, rsi, rdx, rcx, r8, r9.

use crate::parser::{Expr, Func, Op, Program, Stmt, Ty};
use std::collections::HashMap;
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
    Builtin { name: "str", sym: "rt_str_from_int", params: &[Ty::Int], ret: Some(Ty::Str) },
    Builtin { name: "sleep_ms", sym: "rt_sleep_ms", params: &[Ty::Int], ret: None },
];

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
    sigs: HashMap<String, Sig>,
    cur: Cur,
    labels: usize,
    depth: usize, // 8-byte temporaries currently pushed (for 16-byte call alignment)
}

type R<T> = Result<T, String>;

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
            sigs: HashMap::new(),
            cur: Cur { sym: String::new(), ret: None, is_main: true },
            labels: 0,
            depth: 0,
        }
    }

    pub fn compile(mut self, prog: &Program) -> R<String> {
        // Pass 1: collect signatures so functions can be called before they are defined.
        for f in &prog.funcs {
            if f.name == "print" || BUILTINS.iter().any(|b| b.name == f.name) {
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
        let mut text = String::new();
        for f in &prog.funcs {
            text.push_str(&self.function(f)?);
        }
        let main = Func { name: "main".into(), params: vec![], ret: None, body: prog.main.clone(), line: 0 };
        text.push_str(&self.emit_function("main", &main, true)?);

        let mut out = String::new();
        out.push_str(".intel_syntax noprefix\n.section .rodata\n");
        for (i, s) in self.strings.iter().enumerate() {
            let _ = write!(out, ".LC{i}:\n    .ascii \"");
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

        let frame = ((self.vars.len() * 8 + 15) / 16) * 16;
        let mut out = String::new();
        let _ = writeln!(out, "{sym}:\n    push rbp\n    mov rbp, rsp");
        if frame > 0 {
            let _ = writeln!(out, "    sub rsp, {frame}");
        }
        for i in 0..f.params.len() {
            let _ = writeln!(out, "    mov {}, {}", Self::slot_addr(i), ARG_REGS[i]);
        }
        out.push_str(&self.body);
        let _ = writeln!(out, ".Lret_{sym}:");
        if is_main {
            out.push_str("    xor eax, eax\n");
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

    fn slot_addr(slot: usize) -> String {
        format!("[rbp - {}]", 8 * (slot + 1))
    }

    fn stmt(&mut self, s: &Stmt) -> R<()> {
        match s {
            Stmt::Assign(name, e, line) => {
                let got = self.expr(e)?;
                let slot = match self.vars.get(name) {
                    Some(&(slot, want)) => {
                        if got != want {
                            return Err(format!("line {line}: '{name}' is {want:?}, cannot assign {got:?}"));
                        }
                        slot
                    }
                    None => {
                        let slot = self.vars.len();
                        self.vars.insert(name.clone(), (slot, got));
                        slot
                    }
                };
                self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
            }
            Stmt::Pass => {}
            Stmt::Return(e, line) => {
                if self.cur.is_main {
                    return Err(format!("line {line}: 'return' outside a function"));
                }
                match (self.cur.ret, e) {
                    (Some(want), Some(e)) => {
                        let got = self.expr(e)?;
                        if got != want {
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
                for s in body {
                    self.stmt(s)?;
                }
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
                    Ty::Bool => "rt_print_bool",
                });
                return Ok(());
            }
            self.call_named(name, args, *line)?;
            return Ok(());
        }
        self.expr(e)?;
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

    fn call_named(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let sig = self.lookup(name, line)?;
        if args.len() != sig.params.len() {
            return Err(format!("line {line}: {name} takes {} argument(s), got {}", sig.params.len(), args.len()));
        }
        for (a, want) in args.iter().zip(&sig.params) {
            let got = self.expr(a)?;
            if got != *want {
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
            Expr::Bool(b) => {
                self.emit(&format!("mov rax, {}", *b as i32));
                Ok(Ty::Bool)
            }
            Expr::Str(s) => {
                let i = self.strings.len();
                self.strings.push(s.clone());
                self.emit(&format!("lea rax, [rip + .LC{i}]"));
                Ok(Ty::Str)
            }
            Expr::Var(name, line) => {
                let (slot, ty) = *self.vars.get(name).ok_or(format!("line {line}: unknown variable '{name}'"))?;
                self.emit(&format!("mov rax, {}", Self::slot_addr(slot)));
                Ok(ty)
            }
            Expr::Not(inner, line) => {
                if self.expr(inner)? != Ty::Bool {
                    return Err(format!("line {line}: 'not' needs a Bool"));
                }
                self.emit("xor rax, 1");
                Ok(Ty::Bool)
            }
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
        if lt == Ty::Str && rt == Ty::Str {
            match op {
                Op::Add => {
                    self.emit("mov rdi, rax");
                    self.emit("mov rsi, rcx");
                    self.call("rt_str_concat");
                    return Ok(Ty::Str);
                }
                Op::Eq | Op::Ne => {
                    self.emit("mov rdi, rax");
                    self.emit("mov rsi, rcx");
                    self.call("rt_str_eq");
                    if op == Op::Ne {
                        self.emit("xor rax, 1");
                    }
                    return Ok(Ty::Bool);
                }
                _ => {}
            }
        }
        let arith = matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod);
        let equality = matches!(op, Op::Eq | Op::Ne);
        if arith || !equality {
            if lt != Ty::Int || rt != Ty::Int {
                let hint = if op == Op::Add { " (to join text and a number, use str(n))" } else { "" };
                return Err(format!("line {line}: {op:?} needs two Ints, found {lt:?} and {rt:?}{hint}"));
            }
        } else if lt != rt {
            return Err(format!("line {line}: == and != need two values of the same type, found {lt:?} and {rt:?}"));
        }
        match op {
            Op::Add => self.emit("add rax, rcx"),
            Op::Sub => self.emit("sub rax, rcx"),
            Op::Mul => self.emit("imul rax, rcx"),
            Op::Div => {
                self.emit("cqo");
                self.emit("idiv rcx");
            }
            Op::Mod => {
                self.emit("cqo");
                self.emit("idiv rcx");
                self.emit("mov rax, rdx");
            }
            _ => {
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
                return Ok(Ty::Bool);
            }
        }
        Ok(Ty::Int)
    }
}
