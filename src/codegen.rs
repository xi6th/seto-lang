//! Type-checks and emits x86-64 assembly (GNU as, Intel syntax, System V ABI).
//! Every expression leaves its result in rax. Each function has its own locals
//! at [rbp - 8*(slot+1)]; arguments arrive in rdi, rsi, rdx, rcx, r8, r9.

use crate::parser::{Expr, Func, IntTy, Op, Program, Stmt, Ty};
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
    Builtin { name: "tcp_open", sym: "rt_tcp_open", params: &[Ty::Str, Ty::INT], ret: Some(Ty::Bool) },
    Builtin { name: "sleep_ms", sym: "rt_sleep_ms", params: &[Ty::INT], ret: None },
];

/// Built-ins that accept several argument types; handled in `convert`.
const CONVERSIONS: [&str; 4] = ["float", "f64", "str", "len"];

/// `len`, `str`, `f64(x)` and the integer casts `i32(x)`, `u8(x)`, `int(x)` and so on.
fn is_conversion(name: &str) -> bool {
    CONVERSIONS.contains(&name) || IntTy::from_name(name).is_some()
}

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
    checked: bool,       // overflow checks on (debug, the default) or wrapping arithmetic (--release)
    ovf_used: bool,      // the current function jumps to its overflow stub
    ovf_msg: Option<usize>,
    cur: Cur,
    labels: usize,
    depth: usize, // 8-byte temporaries currently pushed (for 16-byte call alignment)
}

type R<T> = Result<T, String>;

// Heap values (Ty::is_heap) are reference counted: every expression of a heap type yields an
// owned reference, and calls consume the heap arguments they are given.

fn always_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return(..)) => true,
        Some(Stmt::If(_, t, e, _)) => !e.is_empty() && always_returns(t) && always_returns(e),
        _ => false,
    }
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
            if f.name == "print" || is_conversion(&f.name) || BUILTINS.iter().any(|b| b.name == f.name) {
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
                Sig { sym: format!("seto_{}", f.name), params: f.params.iter().map(|p| p.1.clone()).collect(), ret: f.ret.clone() },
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
            .filter(|(_, t)| t.is_heap())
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
        self.ovf_used = false;
        self.cur = Cur { sym: sym.to_string(), ret: f.ret.clone(), is_main };

        for (name, ty) in &f.params {
            let slot = self.vars.len();
            self.vars.insert(name.clone(), (slot, ty.clone()));
        }
        if f.ret.is_some() && !always_returns(&f.body) {
            return Err(format!("line {}: function '{}' may end without returning a value", f.line, f.name));
        }
        for s in &f.body {
            self.stmt(s)?;
        }

        // Heap locals (including parameters, which the callee owns) are released on return.
        let mut heap_slots: Vec<usize> = self.vars.values().filter(|v| v.1.is_heap()).map(|v| v.0).collect();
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

    /// Types must match exactly: there are no implicit conversions.
    fn coerce(&mut self, got: &Ty, want: &Ty) -> bool {
        got == want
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
        self.hidden_ty(tag, Ty::INT)
    }

    fn hidden_ty(&mut self, tag: String, ty: Ty) -> usize {
        let slot = self.vars.len();
        self.vars.insert(tag, (slot, ty));
        slot
    }

    /// The declared type of `name` if assigning to it would write an existing variable.
    fn target_type(&self, name: &str) -> Option<Ty> {
        if let Some((_, t)) = self.vars.get(name) {
            return Some(t.clone());
        }
        if (self.cur.is_main && !name.starts_with('$')) || self.global_decl.contains(name) {
            return self.globals.get(name).cloned();
        }
        None
    }

    /// Store rax into variable `name` of type `got`, declaring it on first assignment.
    /// Top-level variables are globals; in functions they are locals unless declared `global`.
    fn store_var(&mut self, name: &str, mut got: Ty, line: usize) -> R<()> {
        let mismatch = |want: &Ty, got: &Ty| format!("line {line}: '{name}' is {want}, cannot assign {got}");
        let loc = if let Some((slot, want)) = self.vars.get(name).cloned() {
            if !self.coerce(&got, &want) {
                return Err(mismatch(&want, &got));
            }
            got = want;
            Self::slot_addr(slot)
        } else if (self.cur.is_main && !name.starts_with('$')) || self.global_decl.contains(name) {
            match self.globals.get(name).cloned() {
                Some(want) => {
                    if !self.coerce(&got, &want) {
                        return Err(mismatch(&want, &got));
                    }
                    got = want;
                }
                None => {
                    self.globals.insert(name.to_string(), got.clone());
                }
            }
            format!("[rip + {}]", Self::global_sym(name))
        } else {
            let slot = self.vars.len();
            self.vars.insert(name.to_string(), (slot, got.clone()));
            Self::slot_addr(slot)
        };
        if got.is_heap() {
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
        let (loc, ty) = if let Some((slot, ty)) = self.vars.get(name).cloned() {
            (Self::slot_addr(slot), ty)
        } else if let Some(ty) = self.globals.get(name).cloned() {
            (format!("[rip + {}]", Self::global_sym(name)), ty)
        } else {
            return Err(format!("line {line}: unknown variable '{name}'"));
        };
        self.emit(&format!("mov rax, {loc}"));
        if ty.is_heap() {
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
                let hint = self.target_type(name);
                let got = self.expr_hint(e, hint.as_ref())?;
                self.store_var(name, got, *line)?;
            }
            Stmt::AnnAssign(name, ty, e, line) => {
                let got = self.expr_hint(e, Some(ty))?;
                if !self.coerce(&got, ty) {
                    return Err(format!("line {line}: '{name}' is declared {ty}, cannot assign {got}"));
                }
                self.store_var(name, ty.clone(), *line)?;
            }
            Stmt::IndexAssign(obj, idx, val, line) => {
                let ot = self.expr(obj)?;
                let Ty::List(elem) = &ot else {
                    return Err(format!("line {line}: only list items can be assigned to; {ot} values are read-only"));
                };
                self.emit("push rax");
                self.depth += 1;
                self.int_operand(idx, "index", *line)?;
                self.emit("push rax");
                self.depth += 1;
                let got = self.expr_hint(val, Some(elem))?;
                if !self.coerce(&got, elem) {
                    return Err(format!("line {line}: this list holds {elem}, cannot store {got}"));
                }
                self.emit("mov rdx, rax");
                self.emit("pop rsi");
                self.emit("pop rdi");
                self.depth -= 2;
                self.emit(&format!("mov rcx, {line}"));
                self.call("rt_list_set");
            }
            Stmt::ForIn(var, iter, body, line) => {
                let id = self.label();
                let it_ty = self.expr(iter)?;
                let elem = match &it_ty {
                    Ty::List(t) => (**t).clone(),
                    Ty::Str => Ty::Str,
                    other => return Err(format!("line {line}: cannot loop over a {other}")),
                };
                // The loop keeps its own reference to the iterable in a hidden slot (freed with the
                // function's other locals), plus a hidden index.
                let it = format!("$it{id}");
                let it_slot = self.hidden_ty(it.clone(), it_ty.clone());
                self.store_var(&it, it_ty.clone(), *line)?;
                let ctr = self.hidden(format!("$ctr{id}"));
                self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(ctr)));
                self.place(&format!(".Ltop{id}"));
                self.emit(&format!("mov rax, {}", Self::slot_addr(it_slot)));
                self.emit("mov rcx, [rax + 16]"); // length: same offset in strings and lists
                self.emit(&format!("mov rdx, {}", Self::slot_addr(ctr)));
                self.emit("cmp rdx, rcx");
                self.emit(&format!("jge .Lend{id}"));
                if it_ty == Ty::Str {
                    self.emit("mov rdi, rax");
                    self.call("rt_retain");
                    self.emit("mov rdi, rax");
                    self.emit(&format!("mov rsi, {}", Self::slot_addr(ctr))); // rdx did not survive the call
                    self.emit(&format!("mov rdx, {line}"));
                    self.call("rt_str_index");
                } else {
                    self.emit("mov rax, [rax + 40]"); // list data pointer
                    self.emit("mov rax, [rax + rdx*8]");
                    if elem.is_heap() {
                        self.emit("mov rdi, rax");
                        self.call("rt_retain");
                    }
                }
                self.store_var(var, elem, *line)?;
                self.loops.push((format!(".Lcont{id}"), format!(".Lend{id}")));
                for s in body {
                    self.stmt(s)?;
                }
                self.loops.pop();
                self.place(&format!(".Lcont{id}"));
                self.emit(&format!("add qword ptr {}, 1", Self::slot_addr(ctr)));
                self.emit(&format!("jmp .Ltop{id}"));
                self.place(&format!(".Lend{id}"));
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
                let bounds_err = format!("line {line}: range bounds must be integers of the same type");
                // An untyped literal bound takes the type of the other bound.
                let start_hint = if is_literal_expr(start) && !is_literal_expr(stop) {
                    Some(self.type_of(stop)?)
                } else {
                    None
                };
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
                match (self.cur.ret.clone(), e) {
                    (Some(want), Some(e)) => {
                        let got = self.expr_hint(e, Some(&want))?;
                        if !self.coerce(&got, &want) {
                            return Err(format!("line {line}: function returns {want}, found {got}"));
                        }
                    }
                    (Some(want), None) => return Err(format!("line {line}: return needs a {want} value")),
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
            return Err(format!("line {line}: '{what}' condition must be Bool, found {t}"));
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
                    Ty::Int(t) if t.signed() => "rt_print_int",
                    Ty::Int(_) => "rt_print_uint",
                    Ty::Str => "rt_print_str",
                    Ty::Float => "rt_print_float",
                    Ty::Bool => "rt_print_bool",
                    Ty::List(_) => "rt_print_list",
                });
                return Ok(());
            }
            if let Some(t) = self.call_named(name, args, *line)? {
                if t.is_heap() {
                    self.release_rax();
                }
            }
            return Ok(());
        }
        if let Expr::Method(recv, name, args, line) = e {
            if let Some(t) = self.method(recv, name, args, *line)? {
                if t.is_heap() {
                    self.release_rax();
                }
            }
            return Ok(());
        }
        let t = self.expr(e)?;
        if t.is_heap() {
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
            .map(|b| Sig { sym: b.sym.to_string(), params: b.params.to_vec(), ret: b.ret.clone() })
            .ok_or(format!("line {line}: unknown function '{name}'"))
    }

    /// int(x), float(x), str(x): the result type is fixed, the accepted argument types are not.
    /// Casts and conversions: `i32(x)`, `u8(x)`, `int(x)`, `f64(x)`, `str(x)`, and `len(x)`.
    /// Integer casts truncate like Rust's `as`; float to integer saturates (NaN gives 0).
    fn convert(&mut self, name: &str, args: &[Expr], line: usize) -> R<Ty> {
        if args.len() != 1 {
            return Err(format!("line {line}: {name} takes 1 argument, got {}", args.len()));
        }
        let t = self.expr(&args[0])?;
        let cannot = || format!("line {line}: cannot convert a {t} with {name}()");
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
            ("float" | "f64", Ty::Float) | ("str", Ty::Str) => (t.clone(), None),
            ("float" | "f64", Ty::Int(IntTy::U64)) => (Ty::Float, Some("rt_u64_to_f64")),
            ("float" | "f64", Ty::Int(_) | Ty::Bool) => {
                self.emit("cvtsi2sd xmm0, rax");
                self.emit("movq rax, xmm0");
                (Ty::Float, None)
            }
            ("float" | "f64", Ty::Str) => (Ty::Float, Some("rt_str_to_float")),
            ("len", Ty::Str) => (Ty::INT, Some("rt_str_len")),
            ("len", Ty::List(_)) => (Ty::INT, Some("rt_list_len")),
            ("str", Ty::List(_)) => (Ty::Str, Some("rt_str_from_list")),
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

    fn call_named(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Ty>> {
        if is_conversion(name) {
            return self.convert(name, args, line).map(Some);
        }
        let sig = self.lookup(name, line)?;
        if args.len() != sig.params.len() {
            return Err(format!("line {line}: {name} takes {} argument(s), got {}", sig.params.len(), args.len()));
        }
        for (a, want) in args.iter().zip(&sig.params) {
            let got = self.expr_hint(a, Some(want))?;
            if !self.coerce(&got, want) {
                return Err(format!("line {line}: {name} expects {want}, got {got}"));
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
        self.expr_hint(e, None)
    }

    /// Evaluate `e` into rax. `hint` is the type the context expects; only an empty list `[]`
    /// needs it (to learn its element type).
    fn expr_hint(&mut self, e: &Expr, hint: Option<&Ty>) -> R<Ty> {
        match e {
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
                if elem_ty.is_none() {
                    return Err(format!("line {line}: cannot tell what an empty list holds; write e.g. xs: list[int] = []"));
                }
                // Evaluate every element (each an owned value) onto the stack, then build the list
                // from them in one runtime call.
                for el in elems {
                    let got = self.expr_hint(el, elem_ty.as_ref())?;
                    match &elem_ty {
                        None => elem_ty = Some(got),
                        Some(want) => {
                            if !self.coerce(&got, want) {
                                return Err(format!("line {line}: list items must all have one type: found {got} after {want}"));
                            }
                        }
                    }
                    self.emit("push rax");
                    self.depth += 1;
                }
                let elem_ty = elem_ty.unwrap();
                self.emit(&format!("mov rdi, {}", elems.len()));
                self.emit(&format!("mov rsi, {}", elem_ty.tag()));
                self.emit("mov rdx, rsp");
                self.call("rt_list_from_rev");
                if !elems.is_empty() {
                    self.emit(&format!("add rsp, {}", 8 * elems.len()));
                    self.depth -= elems.len();
                }
                Ok(Ty::List(Box::new(elem_ty)))
            }
            Expr::Index(obj, idx, line) => {
                let ot = self.expr(obj)?;
                self.emit("push rax");
                self.depth += 1;
                self.int_operand(idx, "index", *line)?;
                self.emit("mov rsi, rax");
                self.emit("pop rdi");
                self.depth -= 1;
                self.emit(&format!("mov rdx, {line}"));
                match ot {
                    Ty::Str => {
                        self.call("rt_str_index");
                        Ok(Ty::Str)
                    }
                    Ty::List(elem) => {
                        self.call("rt_list_get");
                        Ok(*elem)
                    }
                    other => Err(format!("line {line}: a {other} cannot be indexed")),
                }
            }
            Expr::Method(recv, name, args, line) => {
                self.method(recv, name, args, *line)?.ok_or(format!("line {line}: '{name}' returns nothing"))
            }
            Expr::Int(n) => self.int_literal(*n, hint, 0),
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
            Expr::Neg(inner, line) => {
                if let Expr::Int(n) = &**inner {
                    return self.int_literal(-*n, hint, *line); // so that -128 fits an i8
                }
                match self.expr_hint(inner, hint)? {
                    Ty::Int(t) if t.signed() => {
                        self.emit("neg rax");
                        self.finish_int(t, "o");
                        Ok(Ty::Int(t))
                    }
                    Ty::Float => {
                        self.emit("btc rax, 63"); // flip the sign bit, so -0.0 stays distinct from 0.0
                        Ok(Ty::Float)
                    }
                    t => Err(format!("line {line}: unary '-' needs a signed number, found {t}")),
                }
            }
            Expr::Compl(inner, line) => match self.expr_hint(inner, hint)? {
                Ty::Int(t) => {
                    self.emit("not rax");
                    self.canon(t);
                    Ok(Ty::Int(t))
                }
                t => Err(format!("line {line}: '~' needs an integer, found {t}")),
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
                        _ => rty,
                    };
                    self.expr_hint(l, Some(&want))?
                } else {
                    self.expr_hint(l, lhint.as_ref())?
                };
                self.emit("push rax");
                self.depth += 1;
                let rhint = if shift || membership { None } else { Some(lt.clone()) };
                let rt = self.expr_hint(r, rhint.as_ref())?;
                self.emit("mov rcx, rax");
                self.emit("pop rax");
                self.depth -= 1;
                self.binop(*op, lt, rt, *line)
            }
            Expr::Slice(s, lo, hi, line) => {
                let st = self.expr(s)?;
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
                self.call(if st == Ty::Str { "rt_str_slice" } else { "rt_list_slice" });
                Ok(st)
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

    /// An integer literal takes the integer type the context expects (default i64) and must fit it.
    fn int_literal(&mut self, n: i128, hint: Option<&Ty>, line: usize) -> R<Ty> {
        let ty = match hint {
            Some(Ty::Int(t)) => *t,
            _ => IntTy::I64,
        };
        if n < ty.min() || n > ty.max() {
            return Err(format!("line {line}: the literal {n} does not fit in {}", ty.name()));
        }
        self.emit(&format!("mov rax, {}", n as i64));
        Ok(Ty::Int(ty))
    }

    /// The type of `e` without keeping any code: compile it, then roll the output back.
    fn type_of(&mut self, e: &Expr) -> R<Ty> {
        let (len, depth) = (self.body.len(), self.depth);
        let t = self.expr(e);
        self.body.truncate(len);
        self.depth = depth;
        t
    }

    /// Evaluate `e` into rax and require an Int (`what` names the role in the error).
    fn int_operand(&mut self, e: &Expr, what: &str, line: usize) -> R<()> {
        match self.expr(e)? {
            Ty::Int(_) => Ok(()),
            t => Err(format!("line {line}: a {what} must be an integer, found {t}")),
        }
    }

    /// Method call on a value. Returns the result type, or None for methods that return nothing.
    fn method(&mut self, recv: &Expr, name: &str, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let rt = self.expr(recv)?;
        let want_args = |n: usize| -> R<()> {
            if args.len() != n {
                return Err(format!("line {line}: .{name}() takes {n} argument(s), got {}", args.len()));
            }
            Ok(())
        };
        match (&rt, name) {
            (Ty::List(elem), "append") => {
                want_args(1)?;
                self.emit("push rax");
                self.depth += 1;
                let got = self.expr_hint(&args[0], Some(elem))?;
                if !self.coerce(&got, elem) {
                    return Err(format!("line {line}: this list holds {elem}, cannot append {got}"));
                }
                self.emit("mov rsi, rax");
                self.emit("pop rdi");
                self.depth -= 1;
                self.call("rt_list_append"); // borrows the list and returns it: drop our reference
                self.release_rax();
                Ok(None)
            }
            (Ty::List(elem), "pop") => {
                want_args(0)?;
                self.emit("mov rdi, rax");
                self.emit(&format!("mov rsi, {line}"));
                self.call("rt_list_pop");
                Ok(Some((**elem).clone()))
            }
            _ => Err(format!("line {line}: {rt} has no method '{name}'")),
        }
    }

    /// Evaluate one slice bound (or the default when omitted) into rax; it must be an Int.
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

    fn binop(&mut self, op: Op, lt: Ty, rt: Ty, line: usize) -> R<Ty> {
        let equality = matches!(op, Op::Eq | Op::Ne);
        let membership = matches!(op, Op::In | Op::NotIn);
        let negate = matches!(op, Op::Ne | Op::NotIn);
        // Operations on heap values: lhs is in rax, rhs in rcx; the runtime consumes both.
        let (sym, result) = match (&lt, &rt, op) {
            (Ty::Str, Ty::Str, Op::Add) => ("rt_str_concat", Ty::Str),
            (Ty::Str, Ty::Str, Op::Eq | Op::Ne) => ("rt_str_eq", Ty::Bool),
            (Ty::List(a), Ty::List(b), Op::Add) if a == b => ("rt_list_concat", lt.clone()),
            (Ty::List(a), Ty::List(b), Op::Eq | Op::Ne) if a == b => ("rt_list_eq", Ty::Bool),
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
            (Ty::Int(_), Ty::Int(_)) if op == Op::TrueDiv => {
                Err(format!("line {line}: '/' is for floats; use // for integer division"))
            }
            (Ty::Int(a), Ty::Int(b)) if a == b => Ok(self.int_op(op, *a)),
            (Ty::Float, Ty::Float) => self.float_op(op, line),
            _ if lt == rt => Err(format!("line {line}: '{sym_of}' does not work on {lt} values")),
            _ => Err(format!(
                "line {line}: '{sym_of}' needs both sides to have the same type, found {lt} and {rt} \
                 (there are no implicit conversions: convert one side, e.g. f64(x) or i32(x))"
            )),
        }
    }

    fn int_compare(&mut self, op: Op, signed: bool) -> Ty {
        let cc = match (op, signed) {
            (Op::Eq, _) => "e",
            (Op::Ne, _) => "ne",
            (Op::Lt, true) => "l",
            (Op::Gt, true) => "g",
            (Op::Le, true) => "le",
            (Op::Ge, true) => "ge",
            (Op::Lt, false) => "b",
            (Op::Gt, false) => "a",
            (Op::Le, false) => "be",
            _ => "ae",
        };
        self.emit("cmp rax, rcx");
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
        Ty::Bool
    }

    // ---- sized integers -------------------------------------------------------------------
    // Values live in 64-bit registers in canonical form: sign-extended for signed types and
    // zero-extended for unsigned ones. After an operation the result is either checked to still
    // fit (debug builds, the default: stop with "integer overflow") or wrapped back into range
    // (--release), as in Rust.

    /// Re-extend rax from the low bits of `ty` (wrap into range).
    fn canon(&mut self, ty: IntTy) {
        match (ty.bits(), ty.signed()) {
            (8, true) => self.emit("movsx rax, al"),
            (16, true) => self.emit("movsx rax, ax"),
            (32, true) => self.emit("movsxd rax, eax"),
            (8, false) => self.emit("movzx eax, al"),
            (16, false) => self.emit("movzx eax, ax"),
            (32, false) => self.emit("mov eax, eax"),
            _ => {}
        }
    }

    /// Jump to this function's overflow stub when condition `cc` holds.
    fn jump_overflow(&mut self, cc: &str) {
        self.ovf_used = true;
        let target = format!(".Lovf_{}", self.cur.sym);
        self.emit(&format!("j{cc} {target}"));
    }

    /// After a 64-bit operation: check that rax still fits `ty`, or wrap it.
    fn finish_int(&mut self, ty: IntTy, flag_cc: &str) {
        if !self.checked {
            return self.canon(ty);
        }
        if ty.bits() == 64 {
            self.jump_overflow(flag_cc);
            return;
        }
        match (ty.bits(), ty.signed()) {
            (8, true) => self.emit("movsx rdx, al"),
            (16, true) => self.emit("movsx rdx, ax"),
            (32, true) => self.emit("movsxd rdx, eax"),
            (8, false) => self.emit("movzx edx, al"),
            (16, false) => self.emit("movzx edx, ax"),
            _ => self.emit("mov edx, eax"),
        }
        self.emit("cmp rdx, rax");
        self.jump_overflow("ne");
    }

    /// Integer arithmetic. `//` and `%` truncate toward zero (as in Rust, C, Java and Go) and
    /// stop with an error on a zero divisor.
    fn int_op(&mut self, op: Op, ty: IntTy) -> Ty {
        let signed = ty.signed();
        match op {
            Op::Add | Op::Sub => {
                self.emit(if op == Op::Add { "add rax, rcx" } else { "sub rax, rcx" });
                self.finish_int(ty, if signed { "o" } else { "c" });
            }
            Op::Mul => {
                if !signed && ty.bits() == 64 && self.checked {
                    self.emit("mul rcx"); // CF is set when the high half is non-zero
                } else {
                    self.emit("imul rax, rcx");
                }
                self.finish_int(ty, if signed { "o" } else { "c" });
            }
            Op::Div | Op::Mod => {
                let id = self.label();
                let msg = self.str_lit("integer division or modulo by zero");
                self.emit("test rcx, rcx");
                self.emit(&format!("jnz .Lnz{id}"));
                self.emit(&format!("lea rdi, [rip + .LC{msg}]"));
                self.call("rt_die");
                self.place(&format!(".Lnz{id}"));
                if signed {
                    // x / -1 is computed by negation: idiv would fault on MIN / -1.
                    self.emit("cmp rcx, -1");
                    self.emit(&format!("jne .Ldv{id}"));
                    if op == Op::Div {
                        self.emit("neg rax");
                        if self.checked && ty.bits() == 64 {
                            self.jump_overflow("o");
                        }
                    } else {
                        if self.checked {
                            // Like Rust, MIN % -1 counts as overflow.
                            if ty.bits() == 64 {
                                self.emit("mov rdx, -9223372036854775808");
                                self.emit("cmp rax, rdx");
                            } else {
                                self.emit(&format!("cmp rax, {}", ty.min()));
                            }
                            self.jump_overflow("e");
                        }
                        self.emit("xor eax, eax");
                    }
                    self.emit(&format!("jmp .Ldn{id}"));
                    self.place(&format!(".Ldv{id}"));
                    self.emit("cqo");
                    self.emit("idiv rcx");
                    if op == Op::Mod {
                        self.emit("mov rax, rdx");
                    }
                    self.place(&format!(".Ldn{id}"));
                    if op == Op::Div && ty.bits() < 64 {
                        self.finish_int(ty, "o");
                    }
                } else {
                    self.emit("xor edx, edx");
                    self.emit("div rcx");
                    if op == Op::Mod {
                        self.emit("mov rax, rdx");
                    }
                }
            }
            Op::BitAnd => self.emit("and rax, rcx"),
            Op::BitOr => self.emit("or rax, rcx"),
            Op::BitXor => self.emit("xor rax, rcx"),
            Op::Shl | Op::Shr => {
                if self.checked {
                    self.emit(&format!("cmp rcx, {}", ty.bits()));
                    self.jump_overflow("ae"); // unsigned compare: also catches negative amounts
                } else {
                    self.emit(&format!("and rcx, {}", ty.bits() - 1));
                }
                if op == Op::Shl {
                    self.emit("shl rax, cl");
                    self.canon(ty);
                } else {
                    self.emit(if signed { "sar rax, cl" } else { "shr rax, cl" });
                }
            }
            _ => return self.int_compare(op, signed),
        }
        Ty::Int(ty)
    }

    /// f64 arithmetic and comparisons, with IEEE semantics (x / 0.0 is inf or NaN, no error).
    fn float_op(&mut self, op: Op, line: usize) -> R<Ty> {
        self.emit("movq xmm0, rax");
        self.emit("movq xmm1, rcx");
        match op {
            Op::Add | Op::Sub | Op::Mul | Op::TrueDiv => {
                let ins = match op {
                    Op::Add => "addsd",
                    Op::Sub => "subsd",
                    Op::Mul => "mulsd",
                    _ => "divsd",
                };
                self.emit(&format!("{ins} xmm0, xmm1"));
                self.emit("movq rax, xmm0");
                Ok(Ty::Float)
            }
            Op::Mod => {
                self.emit("movq rdi, xmm0");
                self.emit("movq rsi, xmm1");
                self.call("rt_float_rem"); // remainder with the sign of the dividend, like C fmod
                Ok(Ty::Float)
            }
            // Operands are ordered so that NaN makes every comparison false except !=.
            Op::Lt => Ok(self.fcmp("xmm1, xmm0", "a")),
            Op::Gt => Ok(self.fcmp("xmm0, xmm1", "a")),
            Op::Le => Ok(self.fcmp("xmm1, xmm0", "ae")),
            Op::Ge => Ok(self.fcmp("xmm0, xmm1", "ae")),
            Op::Eq | Op::Ne => {
                self.emit("ucomisd xmm0, xmm1");
                self.emit("sete al");
                self.emit("setnp cl");
                self.emit("and al, cl");
                if op == Op::Ne {
                    self.emit("xor al, 1");
                }
                self.emit("movzx rax, al");
                Ok(Ty::Bool)
            }
            _ => Err(format!("line {line}: '{}' does not work on f64 values", op_symbol(op))),
        }
    }

    fn fcmp(&mut self, operands: &str, cc: &str) -> Ty {
        self.emit(&format!("ucomisd {operands}"));
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
        Ty::Bool
    }
}

fn op_symbol(op: Op) -> &'static str {
    match op {
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Div => "//",
        Op::TrueDiv => "/",
        Op::Mod => "%",
        Op::BitAnd => "&",
        Op::BitOr => "|",
        Op::BitXor => "^",
        Op::Shl => "<<",
        Op::Shr => ">>",
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Gt => ">",
        Op::Le => "<=",
        Op::Ge => ">=",
        Op::In => "in",
        Op::NotIn => "not in",
    }
}

/// An expression made only of integer literals: it has no type of its own and takes the type of
/// whatever it is combined with (like an untyped constant in Go or a literal in Rust).
fn is_literal_expr(e: &Expr) -> bool {
    match e {
        Expr::Int(_) => true,
        Expr::Neg(x, _) | Expr::Compl(x, _) => is_literal_expr(x),
        Expr::Bin(op, a, b, _) => {
            !matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::In | Op::NotIn | Op::TrueDiv)
                && is_literal_expr(a)
                && is_literal_expr(b)
        }
        _ => false,
    }
}
