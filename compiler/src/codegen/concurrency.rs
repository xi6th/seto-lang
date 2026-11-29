//! Concurrency and scoped cleanup: `defer(...)`, `with`, `spawn(...)`, and the intrinsics the
//! prelude's `Channel[T]` / `Mutex[T]` / `Atomic` are built from.
//!
//! * `defer(call(args))` evaluates the arguments now (moving or borrowing them as the callee's
//!   parameters say) into hidden variables, and runs the call when the function exits, last
//!   deferred first. A deferred call may only borrow variables that live until the function ends.
//! * `with resource as name:` runs `name.__exit__()` when the body ends.
//! * `spawn(fn, args...)` starts a thread. The arguments are moved into it, so threads share no
//!   values; they talk through channels and atomics (shared, reference-counted handles).

use super::generics::parse_ty;
use super::*;

/// Runtime functions callable from the prelude only (the double underscore marks them internal).
pub(super) const CONC_BUILTINS: &[Builtin] = &[
    Builtin { name: "__task_join", sym: "rt_task_join", params: &[Ty::INT], refs: &[false], ret: None },
    Builtin { name: "__chan_open", sym: "rt_chan_open", params: &[Ty::INT, Ty::Bool, Ty::INT], refs: &[false, false, false], ret: Some(Ty::INT) },
    Builtin { name: "__chan_release", sym: "rt_chan_release", params: &[Ty::INT], refs: &[false], ret: None },
    Builtin { name: "__chan_send", sym: "rt_chan_send", params: &[Ty::INT, Ty::INT], refs: &[false, false], ret: Some(Ty::Bool) },
    Builtin { name: "__chan_recv", sym: "rt_chan_recv", params: &[Ty::INT], refs: &[false], ret: Some(Ty::Bool) },
    Builtin { name: "__chan_try_recv", sym: "rt_chan_try_recv", params: &[Ty::INT], refs: &[false], ret: Some(Ty::Bool) },
    Builtin { name: "__chan_word", sym: "rt_chan_word", params: &[], refs: &[], ret: Some(Ty::INT) },
    Builtin { name: "__chan_len", sym: "rt_chan_len", params: &[Ty::INT], refs: &[false], ret: Some(Ty::INT) },
    Builtin { name: "__chan_close", sym: "rt_chan_close", params: &[Ty::INT], refs: &[false], ret: None },
    Builtin { name: "__chan_closed", sym: "rt_chan_closed", params: &[Ty::INT], refs: &[false], ret: Some(Ty::Bool) },
    Builtin { name: "__atomic_open", sym: "rt_atomic_open", params: &[Ty::INT, Ty::INT], refs: &[false, false], ret: Some(Ty::INT) },
    Builtin { name: "__atomic_release", sym: "rt_atomic_release", params: &[Ty::INT], refs: &[false], ret: None },
    Builtin { name: "__atomic_add", sym: "rt_atomic_add", params: &[Ty::INT, Ty::INT], refs: &[false, false], ret: Some(Ty::INT) },
    Builtin { name: "__atomic_get", sym: "rt_atomic_get", params: &[Ty::INT], refs: &[false], ret: Some(Ty::INT) },
];

impl Gen {
    /// The runtime-handle intrinsics (`__chan_send`, `__to_word`, ...) exist for the prelude only. A
    /// program that could call them could forge a handle, which the runtime treats as an address.
    pub(super) fn require_library_intrinsic(&self, name: &str, line: usize) -> R<()> {
        let base = name.split('[').next().unwrap_or(name);
        let internal = CONC_BUILTINS.iter().any(|b| b.name == base) || matches!(base, "__to_word" | "__from_word" | "__is_heap");
        if internal && line / crate::modules::FILE_STRIDE != 1 {
            return Err(format!("line {line}: '{base}' is internal to the standard library and cannot be used in a program"));
        }
        Ok(())
    }

    /// A field named `__x` can only be used by the file that defines its class (for `Task`, `Channel` and
    /// `Atomic`: the library), so the runtime handle inside them cannot be read, replaced or forged.
    pub(super) fn require_field_access(&self, class: &str, field: &str, line: usize) -> R<()> {
        if !super::is_private_name(field) {
            return Ok(());
        }
        let owner = self.types.get(class).map(|t| t.line / crate::modules::FILE_STRIDE);
        if owner.is_some_and(|o| o != line / crate::modules::FILE_STRIDE) {
            return Err(format!("line {line}: the field '{field}' of {class} is private to the file that defines {class}"));
        }
        Ok(())
    }
}

/// A `defer` waiting to be emitted in the function's epilogue.
pub(super) struct Deferred {
    flag: usize, // slot: 1 once the defer statement ran
    call: Expr,  // the call, with its arguments replaced by the hidden variables
    id: usize,
}

/// Does `body` leave early (return, or break/continue out of it)?
fn leaves_early(body: &[Stmt], in_loop: bool) -> bool {
    body.iter().any(|s| match s {
        Stmt::Return(..) => true,
        Stmt::Break(_) | Stmt::Continue(_) => !in_loop,
        Stmt::If(_, a, b, _) => leaves_early(a, in_loop) || leaves_early(b, in_loop),
        Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) => leaves_early(b, true),
        Stmt::Match(_, arms, _) => arms.iter().any(|a| leaves_early(&a.body, in_loop)),
        Stmt::With(_, _, b, _) => leaves_early(b, in_loop),
        _ => false,
    })
}

impl Gen {
    /// A prelude-only runtime function, as a signature.
    pub(super) fn conc_builtin(&self, name: &str) -> Option<Sig> {
        CONC_BUILTINS.iter().find(|b| b.name == name).map(|b| Sig {
            sym: b.sym.to_string(),
            params: b.params.to_vec(),
            names: b.params.iter().map(|_| "_".to_string()).collect(),
            defaults: b.params.iter().map(|_| None).collect(),
            ret: b.ret.clone(),
            vslot: None,
            islot: None,
            init_call: false,
        })
    }

    /// `__to_word(x)`, `__from_word[T](w)`, `__is_heap[T]()`: reinterpret values as the 64-bit words
    /// the runtime channels carry. `Ok(None)` if `name` is not one of them.
    pub(super) fn intrinsic(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let type_arg = |g: &mut Gen| -> R<Ty> {
            match parse_ty(name, &HashSet::new()) {
                Some(Ty::App(_, targs)) if targs.len() == 1 => g.resolve_ty(&targs[0], line),
                _ => Err(format!("line {line}: {name} needs one type argument")),
            }
        };
        if name == "__to_word" {
            let [x] = args else { return Err(format!("line {line}: __to_word takes 1 argument")) };
            self.expr_hint(x, None)?; // the value moves out; its bits are the word
            return Ok(Some(Ty::INT));
        }
        if name.starts_with("__from_word[") {
            let t = type_arg(self)?;
            let [w] = args else { return Err(format!("line {line}: __from_word takes 1 argument")) };
            if self.expr_hint(w, Some(&Ty::INT))? != Ty::INT {
                return Err(format!("line {line}: __from_word needs an i64"));
            }
            return Ok(Some(t));
        }
        if name.starts_with("__is_heap[") {
            let t = type_arg(self)?;
            self.emit(&format!("mov rax, {}", i32::from(t.is_heap())));
            return Ok(Some(Ty::Bool));
        }
        Ok(None)
    }

    /// `spawn(worker, a, b)`: run `worker(a, b)` on a new thread; returns a `Task` to join.
    pub(super) fn spawn_call(&mut self, args: &[Expr], line: usize) -> R<Ty> {
        let Some((Expr::Var(fname, _), rest)) = args.split_first() else {
            return Err(format!("line {line}: spawn takes a function name and its arguments, e.g. spawn(worker, 1)"));
        };
        let Some(sig) = self.sigs.get(fname).cloned() else {
            return Err(format!("line {line}: spawn needs a (non-generic) function; '{fname}' is not one"));
        };
        if sig.ret.is_some() {
            return Err(format!("line {line}: a spawned function cannot return a value; send results through a Channel"));
        }
        if let Some(p) = sig.params.iter().find(|p| matches!(p, Ty::Ref(_) | Ty::MutRef(_))) {
            return Err(format!(
                "line {line}: {fname} borrows a parameter ({p}); a thread's arguments are moved into it, so take them by value"
            ));
        }
        let refs: Vec<&Expr> = rest.iter().collect();
        let bound = self.bind_args(fname, &sig.names, &sig.defaults, &refs, line)?;
        let mut held: Vec<usize> = Vec::new();
        for (a, pty) in bound.iter().zip(&sig.params) {
            let got = self.expr_hint(a, Some(pty))?; // moves heap values out of the caller
            if !self.compatible(&got, pty) {
                return Err(format!("line {line}: {fname} expects {pty}, got {got}"));
            }
            held.extend(self.hold_owned(pty));
            self.emit("push rax");
            self.depth += 1;
        }
        let n = bound.len();
        self.emit(&format!("lea rdi, [rip + {}]", sig.sym));
        self.emit(&format!("mov rsi, {n}"));
        self.emit("mov rdx, rsp");
        self.call("rt_spawn");
        self.release_held(&held);
        if n > 0 {
            self.emit(&format!("add rsp, {}", 8 * n));
            self.depth -= n;
        }
        let id = self.label();
        let name = format!("$spawn{id}");
        let slot = self.hidden(name.clone());
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        let handle = Expr::Var(name, line);
        self.library_call = true; // the compiler hands the new thread's handle to Task itself
        let task = self.construct_struct("Task", &[handle], line);
        self.library_call = false;
        task
    }

    // ---- defer -----------------------------------------------------------------------------

    /// `defer(call)`: see the module comment.
    pub(super) fn defer_stmt(&mut self, args: &[Expr], line: usize) -> R<()> {
        let [call] = args else {
            return Err(format!("line {line}: defer takes one call, e.g. defer(close(f))"));
        };
        if !self.loops.is_empty() {
            return Err(format!("line {line}: defer inside a loop is not supported (it would run once per iteration at function exit)"));
        }
        let id = self.label();
        // Take the call apart: its signature and the expressions its parameters receive.
        let (sig, what, exprs, recv_is_method): (Option<Sig>, String, Vec<Expr>, bool) = match call {
            Expr::Call(name, a, _) if name == "print" => (None, "print".to_string(), a.clone(), false),
            Expr::Call(name, a, _) => {
                if self.generic_funcs.contains_key(name) || name.contains('[') {
                    return Err(format!("line {line}: defer of a generic function call is not supported"));
                }
                (Some(self.lookup(name, line)?), name.clone(), a.clone(), false)
            }
            Expr::Method(recv, name, a, _) => {
                let Ty::Named(tn) = self.type_of(recv)? else {
                    return Err(format!("line {line}: defer supports calls to functions and methods of classes"));
                };
                let Some(key) = self.find_method(&tn, name) else {
                    return Err(format!("line {line}: {tn} has no method '{name}'"));
                };
                let mut all = vec![(**recv).clone()];
                all.extend(a.iter().cloned());
                (Some(self.sigs[&key].clone()), format!("{tn}.{name}"), all, true)
            }
            _ => return Err(format!("line {line}: defer takes a call, e.g. defer(close(f))")),
        };
        let mut hidden_vars: Vec<Expr> = Vec::new();
        match &sig {
            None => {
                // print: its argument is evaluated now and owned until the end.
                for (i, a) in exprs.iter().enumerate() {
                    let t = self.expr_hint(a, None)?;
                    let name = format!("$df{id}_{i}");
                    let slot = self.hidden_ty(name.clone(), t, Kind::Owned);
                    self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
                    hidden_vars.push(Expr::Var(name, line));
                }
            }
            Some(sig) => {
                let refs: Vec<&Expr> = exprs.iter().collect();
                let bound = self.bind_args(&what, &sig.names, &sig.defaults, &refs, line)?;
                for (i, (a, pty)) in bound.iter().zip(&sig.params).enumerate() {
                    let (kind, inner) = split_ref(pty);
                    let name = format!("$df{id}_{i}");
                    match kind {
                        Kind::Owned => {
                            let got = self.expr_hint(a, Some(&inner))?;
                            if !self.compatible(&got, &inner) {
                                return Err(format!("line {line}: {what} expects {inner}, got {got}"));
                            }
                        }
                        Kind::Ref | Kind::MutRef => {
                            // The variable must still exist when the function ends.
                            let ok = root_var(a).is_some_and(|r| self.scopes[0].iter().any(|n| n == r) || self.globals.contains_key(r));
                            if !ok {
                                return Err(format!(
                                    "line {line}: a deferred call may only borrow a variable that lives until the function ends (declare it at the top level of the function)"
                                ));
                            }
                            if kind == Kind::MutRef {
                                self.require_mut_place(a, line)?;
                            }
                            let got = self.expr_ref_hint(a, Some(&inner))?;
                            if !self.compatible(&got, &inner) {
                                return Err(format!("line {line}: {what} expects {inner}, got {got}"));
                            }
                        }
                    }
                    let slot = self.hidden_ty(name.clone(), inner, kind);
                    self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
                    hidden_vars.push(Expr::Var(name, line));
                }
            }
        }
        let flag = self.hidden(format!("$dfflag{id}"));
        self.zero_slots.push(flag);
        self.emit(&format!("mov qword ptr {}, 1", Self::slot_addr(flag)));
        let synthesized = match call {
            Expr::Call(name, _, _) => Expr::Call(name.clone(), hidden_vars, line),
            Expr::Method(_, name, _, _) => {
                let recv = hidden_vars.remove(0);
                Expr::Method(Box::new(recv), name.clone(), hidden_vars, line)
            }
            _ => unreachable!("checked above"),
        };
        let _ = recv_is_method;
        self.defers.push(Deferred { flag, call: synthesized, id });
        Ok(())
    }

    /// The code of all `defer`s of the function, last deferred first (placed in the epilogue).
    pub(super) fn emit_defers(&mut self) -> R<()> {
        for d in std::mem::take(&mut self.defers).into_iter().rev() {
            self.emit(&format!("cmp qword ptr {}, 0", Self::slot_addr(d.flag)));
            self.emit(&format!("je .Ldefer_skip{}", d.id));
            self.expr_stmt(&d.call)?;
            self.flush_temps(false);
            self.place(&format!(".Ldefer_skip{}", d.id));
        }
        Ok(())
    }

    // ---- with ------------------------------------------------------------------------------

    /// `with resource as name:` body, then `name.__exit__()`; the body cannot leave early.
    pub(super) fn with_stmt(&mut self, resource: &Expr, name: Option<&str>, body: &[Stmt], line: usize) -> R<()> {
        if leaves_early(body, false) {
            return Err(format!(
                "line {line}: a with body cannot return, break or continue (the cleanup would be skipped); use defer or a destructor"
            ));
        }
        let Ty::Named(tn) = self.type_of(resource)? else {
            return Err(format!("line {line}: with needs an object that has __exit__"));
        };
        if self.find_method(&tn, "__exit__").is_none() {
            return Err(format!("line {line}: {tn} has no __exit__ method, so it cannot be used with `with`"));
        }
        let id = self.label();
        let bind = name.map(str::to_string).unwrap_or_else(|| format!("$with{id}"));
        self.push_scope();
        self.stmt(&Stmt::Assign(bind.clone(), resource.clone(), line))?;
        for s in body {
            self.stmt(s)?;
        }
        let exit = Expr::Method(Box::new(Expr::Var(bind, line)), "__exit__".to_string(), Vec::new(), line);
        self.expr_stmt(&exit)?;
        self.flush_temps(false);
        self.pop_scope();
        Ok(())
    }
}
