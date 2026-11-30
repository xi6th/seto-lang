//! Function values, lambdas and closures.
//!
//! A function value has the type `Callable[[A, B], R]` and is a heap object with one owner, like a
//! `str` or a class instance: an instance of a small struct type the compiler makes for each
//! lambda (or nested `def`), `{code pointer, captured values...}`. Dropping it drops what it
//! captured; moving it moves it. A call `f(x)` loads the code pointer from the object and calls it
//! with the object itself as a hidden first argument (the environment).
//!
//! What a closure captures follows Rust's ownership rules, always by value:
//! * numbers and bools are *copied* into it (so each closure has private state; `nonlocal n` lets
//!   a nested `def` assign its copy);
//! * `str`, lists and objects are *moved* into it (the variable cannot be used afterwards);
//! * a variable that is only borrowed (a `ref[...]` parameter, a loop variable) cannot be captured
//!   by value; and a lambda written directly as an argument for a `ref[Callable...]` parameter
//!   *borrows* what it needs instead, because it cannot outlive that call.
//!
//! A top-level function used as a value (`apply(double, 3)`) becomes an immortal static object whose
//! code is a small thunk that drops the environment argument and jumps to the function.

use super::generics::mangle;
use super::types::FIELDS;
use super::*;
use crate::parser::{Pattern, TypeDef, TypeKind};

#[derive(Clone)]
pub(super) struct Capture {
    pub name: String,
    /// The variable's own type (what the closure body sees).
    pub ty: Ty,
    pub kind: Kind,
    /// Byte offset of the captured value in the environment object.
    pub off: usize,
    pub assignable: bool,
}

#[derive(Clone)]
pub(super) struct ClosureInfo {
    pub captures: Vec<Capture>,
}

// ---- free variables ----------------------------------------------------------------------

/// Collects the names a block uses, the names it declares itself, and its `nonlocal` names.
#[derive(Default)]
struct Free {
    used: Vec<String>,
    seen: HashSet<String>,
    declared: HashSet<String>,
    nonlocal: HashSet<String>,
}

fn pattern_names(p: &Pattern, out: &mut HashSet<String>) {
    match p {
        Pattern::Capture(n) => {
            out.insert(n.clone());
        }
        Pattern::Variant { subs, .. } => subs.iter().for_each(|s| pattern_names(s, out)),
        Pattern::Or(alts) => alts.iter().for_each(|a| pattern_names(a, out)),
        _ => {}
    }
}

impl Free {
    fn mention(&mut self, n: &str) {
        if self.seen.insert(n.to_string()) {
            self.used.push(n.to_string());
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Var(n, _) => self.mention(n),
            Expr::Call(n, args, _) => {
                self.mention(n);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Not(x, _) | Expr::Neg(x, _) | Expr::Compl(x, _) | Expr::Kw(_, x, _) | Expr::Field(x, _, _) => self.expr(x),
            Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) | Expr::Index(a, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Slice(a, lo, hi, _) => {
                self.expr(a);
                lo.iter().for_each(|x| self.expr(x));
                hi.iter().for_each(|x| self.expr(x));
            }
            Expr::List(v, _) | Expr::Tuple(v, _) => v.iter().for_each(|x| self.expr(x)),
            Expr::Dict(items, _) => items.iter().for_each(|(k, v)| {
                self.expr(k);
                self.expr(v);
            }),
            Expr::FString(pieces, _) => {
                for p in pieces {
                    if let crate::parser::FPiece::Val(e, _) = p {
                        self.expr(e);
                    }
                }
            }
            Expr::Method(r, _, args, _) => {
                self.expr(r);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::CallValue(f, args, _) => {
                self.expr(f);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Lambda(ps, body, _) => {
                let mut inner = Free::default();
                inner.declared.extend(ps.iter().cloned());
                inner.expr(body);
                inner.finish_into(self);
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }

    fn block(&mut self, b: &[Stmt]) {
        b.iter().for_each(|s| self.stmt(s));
    }

    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Assign(n, e, _) | Stmt::AnnAssign(n, _, e, _) => {
                self.expr(e);
                self.declared.insert(n.clone());
            }
            Stmt::Expr(e) => self.expr(e),
            Stmt::Unpack(targets, e, _, _) => {
                self.expr(e);
                self.declared.extend(targets.iter().cloned());
            }
            Stmt::FieldInit(_, _, e, _) => self.expr(e),
            Stmt::If(c, a, b, _) => {
                self.expr(c);
                self.block(a);
                self.block(b);
            }
            Stmt::While(c, b, _) => {
                self.expr(c);
                self.block(b);
            }
            Stmt::Return(e, _) => e.iter().for_each(|x| self.expr(x)),
            Stmt::ForRange(v, a, b, _, body, _) => {
                self.expr(a);
                self.expr(b);
                self.declared.insert(v.clone());
                self.block(body);
            }
            Stmt::ForIn(v, e, body, _) => {
                self.expr(e);
                self.declared.insert(v.clone());
                self.block(body);
            }
            Stmt::IndexAssign(a, b, c, _) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            Stmt::FieldAssign(a, _, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Stmt::Match(e, arms, _) => {
                self.expr(e);
                for a in arms {
                    pattern_names(&a.pat, &mut self.declared);
                    a.guard.iter().for_each(|g| self.expr(g));
                    self.block(&a.body);
                }
            }
            Stmt::With(e, name, body, _) => {
                self.expr(e);
                if let Some(n) = name {
                    self.declared.insert(n.clone());
                }
                self.block(body);
            }
            Stmt::NestedDef(f, _) => {
                let mut inner = Free::default();
                inner.declared.extend(f.params.iter().map(|p| p.0.clone()));
                inner.block(&f.body);
                inner.finish_into(self);
                self.declared.insert(f.name.clone());
            }
            Stmt::Nonlocal(names, _) => self.nonlocal.extend(names.iter().cloned()),
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Global(..) | Stmt::Pass => {}
        }
    }

    /// The names used here that this block does not declare, as uses of an enclosing block.
    fn finish_into(self, outer: &mut Free) {
        for n in &self.used {
            if !self.declared.contains(n) || self.nonlocal.contains(n) {
                outer.mention(n);
            }
        }
    }
}

/// The names a function body takes from its enclosing function: used, not its own parameters or
/// locals (a `nonlocal` name is not local). Also returns the `nonlocal` names.
pub(super) fn free_vars(params: &[String], body: &[Stmt]) -> (Vec<String>, HashSet<String>) {
    let mut f = Free::default();
    f.declared.extend(params.iter().cloned());
    f.block(body);
    let free = f.used.iter().filter(|n| !f.declared.contains(*n) || f.nonlocal.contains(*n)).cloned().collect();
    (free, f.nonlocal)
}

impl Gen {
    // ---- function values --------------------------------------------------------------------

    /// The type of variable `name` if it holds a function value.
    pub(super) fn fn_variable_type(&self, name: &str) -> Option<Ty> {
        let t = match self.vars.get(name) {
            Some(v) => &v.ty,
            None => self.globals.get(name)?,
        };
        matches!(t, Ty::Fn(..)).then(|| t.clone())
    }

    /// Call a function value (`callee`) with `args`. It only borrows the callee; the arguments
    /// move in, as for any function.
    pub(super) fn call_fn_value(&mut self, callee: &Expr, args: &[Expr], ps: &[Ty], ret: Option<&Ty>, line: usize) -> R<Option<Ty>> {
        if args.len() != ps.len() {
            return Err(format!("line {line}: this function value takes {} argument(s), got {}", ps.len(), args.len()));
        }
        if args.len() + 1 > ARG_REGS.len() {
            return Err(format!("line {line}: a function value can take at most {} arguments", ARG_REGS.len() - 1));
        }
        if args.iter().any(|a| matches!(a, Expr::Kw(..))) {
            return Err(format!("line {line}: keyword arguments cannot be used when calling a function value"));
        }
        if let Some(root) = root_var(callee) {
            if args.iter().any(|a| root_var(a) == Some(root)) {
                return Err(format!("line {line}: '{root}' is called and also used as an argument of the same call"));
            }
        }
        self.expr_ref(callee)?;
        self.emit("push rax");
        self.depth += 1;
        for (a, pty) in args.iter().zip(ps) {
            let got = self.expr_hint(a, Some(pty))?;
            if !self.compatible(&got, pty) {
                return Err(format!("line {line}: this function value expects {pty}, got {got}"));
            }
            self.emit("push rax");
            self.depth += 1;
        }
        for i in (1..=args.len()).rev() {
            self.emit(&format!("pop {}", ARG_REGS[i]));
            self.depth -= 1;
        }
        self.emit("pop rdi"); // the closure object: the hidden environment argument
        self.depth -= 1;
        self.emit(&format!("mov rax, [rdi + {FIELDS}]"));
        self.call_reg("rax");
        Ok(ret.cloned())
    }

    /// A top-level function named as a value: `apply(double, 3)`.
    pub(super) fn function_value(&mut self, name: &str, line: usize) -> R<Option<(Ty, Own)>> {
        let key = if name.contains('[') {
            match generics::parse_ty(name, &HashSet::new()) {
                Some(Ty::App(base, targs)) if self.generic_funcs.contains_key(&base) => self.instantiate_func(&base, &targs, line)?,
                _ => return Ok(None),
            }
        } else {
            name.to_string()
        };
        let Some(sig) = self.sigs.get(&key).cloned() else { return Ok(None) };
        if sig.params.iter().any(|p| matches!(p, Ty::Ref(_) | Ty::MutRef(_))) {
            return Err(format!("line {line}: '{name}' takes a ref[...] or mut[...] parameter, so it cannot be used as a function value"));
        }
        if sig.params.len() + 1 > ARG_REGS.len() {
            return Err(format!("line {line}: '{name}' has too many parameters to be used as a function value"));
        }
        let ty_name = format!("$fv_{key}");
        if !self.types.contains_key(&ty_name) {
            self.register_env_type(&ty_name, vec![("$code".to_string(), Ty::Int(IntTy::U64))], line);
        }
        self.fn_values.insert(key.clone());
        self.emit(&format!("lea rax, [rip + .LFV_{}]", mangle(&key)));
        Ok(Some((Ty::Fn(sig.params.clone(), sig.ret.clone().map(Box::new)), Own::Owned))) // immortal
    }

    fn register_env_type(&mut self, name: &str, fields: Vec<(String, Ty)>, line: usize) {
        let n = fields.len();
        self.types.insert(
            name.to_string(),
            TypeDef {
                name: name.to_string(),
                kind: TypeKind::Struct(fields),
                generics: Vec::new(),
                bounds: Vec::new(),
                origin: None,
                bases: Vec::new(),
                parent: None,
                traits: Vec::new(),
                defaults: vec![None; n],
                line,
            },
        );
        self.vt_layout.insert(name.to_string(), Vec::new());
    }

    /// The thunks of the functions used as values: the closure convention passes the environment
    /// first, so shift the arguments down and continue in the function.
    pub(super) fn fn_value_text(&self) -> String {
        let mut out = String::new();
        for key in &self.fn_values {
            let sig = &self.sigs[key];
            let _ = writeln!(out, ".LFT_{}:", mangle(key));
            for i in 0..sig.params.len() {
                let _ = writeln!(out, "    mov {}, {}", ARG_REGS[i], ARG_REGS[i + 1]);
            }
            let _ = writeln!(out, "    jmp {}", sig.sym);
        }
        out
    }

    /// The static (immortal) objects for the functions used as values.
    pub(super) fn fn_value_data(&self) -> String {
        let mut out = String::from(".section .data.rel.ro,\"aw\"\n.balign 8\n");
        for key in &self.fn_values {
            let m = mangle(key);
            let _ = writeln!(out, ".LFV_{m}:\n    .quad -1, 3, .LD_{}, 0, .LFT_{m}", mangle(&format!("$fv_{key}")));
        }
        out.push_str(".text\n");
        out
    }

    // ---- lambdas and nested functions ---------------------------------------------------------

    /// `lambda x, y: body`, typed by the `Callable` type the context expects.
    pub(super) fn lower_lambda(&mut self, params: &[String], body: &Expr, line: usize, hint: Option<&Ty>) -> R<(Ty, Own)> {
        let borrow = std::mem::take(&mut self.closure_borrow);
        let Some(Ty::Fn(ptys, ret)) = hint.cloned() else {
            return Err(format!(
                "line {line}: cannot tell the types of this lambda; use it where a Callable is expected, or declare it: f: Callable[[i64], i64] = lambda x: x + 1"
            ));
        };
        if ptys.len() != params.len() {
            return Err(format!("line {line}: this lambda takes {} parameter(s) but a Callable with {} is expected", params.len(), ptys.len()));
        }
        let ret = ret.map(|r| *r);
        let stmt = match &ret {
            Some(_) => Stmt::Return(Some(body.clone()), line),
            None => Stmt::Expr(body.clone()),
        };
        let fparams: Vec<(String, Ty)> = params.iter().cloned().zip(ptys).collect();
        self.make_closure(fparams, ret, vec![stmt], line, borrow)
    }

    /// `def name(...)` inside a function: a closure bound to a new local variable `name`.
    pub(super) fn nested_def(&mut self, f: &Func, line: usize) -> R<()> {
        if !f.generics.is_empty() || f.defaults.iter().any(|d| d.is_some()) || !f.decorators.is_empty() {
            return Err(format!("line {line}: a nested function cannot be generic, have default arguments or decorators"));
        }
        let mut params = Vec::new();
        for (n, t) in &f.params {
            if matches!(t, Ty::Ref(_) | Ty::MutRef(_)) {
                return Err(format!("line {line}: a nested function takes its parameters by value, '{n}' is a reference"));
            }
            let t = self.resolve_ty(t, line)?;
            self.check_type(&t, line)?;
            params.push((n.clone(), t));
        }
        let ret = match &f.ret {
            Some(r) => Some(self.resolve_ty(r, line)?),
            None => None,
        };
        let pnames: Vec<String> = params.iter().map(|p| p.0.clone()).collect();
        let (free, _) = free_vars(&pnames, &f.body);
        if free.contains(&f.name) {
            return Err(format!("line {line}: a nested function cannot call itself; define '{}' at the top level", f.name));
        }
        let (ty, _) = self.make_closure(params, ret, f.body.clone(), line, false)?;
        self.store_var(&f.name, ty, line)
    }

    /// `nonlocal n`: n must be a variable the enclosing function captured.
    pub(super) fn nonlocal_stmt(&mut self, names: &[String], line: usize) -> R<()> {
        if !self.cur.closure {
            return Err(format!("line {line}: nonlocal is only for a nested function"));
        }
        for n in names {
            if !self.vars.get(n).is_some_and(|v| v.env.is_some()) {
                return Err(format!("line {line}: nonlocal '{n}' does not name a variable of the enclosing function"));
            }
        }
        Ok(())
    }

    /// Build the closure object for a lambda or nested def (its pointer ends up in rax).
    pub(super) fn make_closure(&mut self, params: Vec<(String, Ty)>, ret: Option<Ty>, body: Vec<Stmt>, line: usize, borrow: bool) -> R<(Ty, Own)> {
        let id = self.label();
        let pnames: Vec<String> = params.iter().map(|p| p.0.clone()).collect();
        let (free, nonlocal) = free_vars(&pnames, &body);

        // What is captured, and how (see the module comment).
        enum Mode {
            Copy,
            Move,
            Borrow,
        }
        let mut caps: Vec<(Capture, Mode)> = Vec::new();
        let mut field_tys: Vec<Ty> = Vec::new();
        for n in free {
            if n.starts_with('$') {
                continue;
            }
            let Some(v) = self.vars.get(&n).cloned() else { continue }; // a global, function or type: not captured
            let assignable = nonlocal.contains(&n);
            let (field_ty, mode, kind) = if !v.ty.is_heap() {
                (v.ty.clone(), Mode::Copy, Kind::Owned)
            } else if borrow {
                (Ty::INT, Mode::Borrow, if assignable { Kind::MutRef } else { Kind::Ref })
            } else if v.kind == Kind::Owned && v.env.is_none() {
                (v.ty.clone(), Mode::Move, if assignable { Kind::MutRef } else { Kind::Ref })
            } else {
                return Err(format!(
                    "line {line}: cannot capture '{n}': it is only borrowed here (a closure owns what it captures). \
                     Capture a .clone() of it, or write the lambda directly as the argument of a function that takes a ref[Callable[...]]"
                ));
            };
            let off = FIELDS + 8 * (caps.len() + 1);
            caps.push((Capture { name: n, ty: v.ty.clone(), kind, off, assignable }, mode));
            // The environment field's type (what dropping the closure drops).
            field_tys.push(field_ty);
        }

        // The environment type: {code pointer, captured values...}.
        let env_name = format!("$cl{id}");
        let mut fields = vec![("$code".to_string(), Ty::Int(IntTy::U64))];
        for (i, t) in field_tys.iter().enumerate() {
            fields.push((format!("c{i}"), t.clone()));
        }
        self.register_env_type(&env_name, fields, line);

        // The closure's code: an ordinary function whose first parameter is the environment.
        let fname = format!("$lambda{id}");
        let mut fparams = vec![("$env".to_string(), Ty::Ref(Box::new(Ty::Named(env_name.clone()))))];
        fparams.extend(params.iter().cloned());
        let func = Func {
            name: fname.clone(),
            params: fparams.clone(),
            defaults: vec![None; fparams.len()],
            generics: Vec::new(),
            bounds: Vec::new(),
            method_generics: Vec::new(),
            decorators: Vec::new(),
            ret: ret.clone(),
            body,
            line,
        };
        self.closure_info.insert(fname.clone(), ClosureInfo { captures: caps.iter().map(|c| c.0.clone()).collect() });
        self.register_sig(&func)?;
        let sym = self.sigs[&fname].sym.clone();
        self.pending.push(func);

        // Build the object: the code pointer, then each capture (moved, copied or borrowed).
        self.emit(&format!("lea rax, [rip + {sym}]"));
        self.emit("push rax");
        self.depth += 1;
        for (c, mode) in &caps {
            match mode {
                Mode::Copy | Mode::Move => {
                    self.expr_hint(&Expr::Var(c.name.clone(), line), None)?;
                }
                Mode::Borrow => {
                    self.lower_var(&c.name, line)?;
                }
            }
            self.emit("push rax");
            self.depth += 1;
        }
        self.emit_obj_new(&env_name, 0, caps.len() + 1);
        let ptys: Vec<Ty> = params.into_iter().map(|p| p.1).collect();
        Ok((Ty::Fn(ptys, ret.map(Box::new)), Own::Owned))
    }

    /// A lambda passed for a `ref[Callable]` parameter borrows the heap values it uses: they must
    /// not also be moved or mutably borrowed by another argument of the call.
    pub(super) fn check_lambda_borrows(&mut self, a: &Expr, uses: &mut Vec<(String, bool)>, line: usize) -> R<()> {
        let Expr::Lambda(ps, body, _) = a else { return Ok(()) };
        let (free, _) = free_vars(ps, &[Stmt::Expr((**body).clone())]);
        for n in free {
            if self.vars.get(&n).is_some_and(|v| v.ty.is_heap()) {
                if uses.iter().any(|(m, ex)| *m == n && *ex) {
                    return Err(format!("line {line}: the lambda borrows '{n}', which this call also moves or borrows mutably"));
                }
                uses.push((n, false));
            }
        }
        Ok(())
    }

    /// The result type of `lambda params: body` when its parameters have these types (for
    /// inferring a generic function's type arguments); nothing is emitted.
    pub(super) fn lambda_ret_type(&mut self, params: &[String], body: &Expr, ptys: &[Ty]) -> R<Ty> {
        let snap = self.snapshot();
        let saved: Vec<(String, Option<Var>)> = params.iter().map(|p| (p.clone(), self.vars.get(p).cloned())).collect();
        self.push_scope();
        for (p, t) in params.iter().zip(ptys) {
            self.declare_var(p, t.clone(), Kind::Owned);
        }
        let r = self.lower(body, None).map(|x| x.0);
        for (p, old) in saved {
            match old {
                Some(v) => {
                    self.vars.insert(p, v);
                }
                None => {
                    self.vars.remove(&p);
                }
            }
        }
        self.restore(snap);
        r
    }
}
