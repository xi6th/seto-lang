//! `spawn` and global variables.
//!
//! A thread runs while the rest of the program keeps going. A top-level (global) variable is shared
//! by every thread without a lock, and assigning a heap-backed global drops the old value, so a
//! thread that reads a global can use memory another thread just freed. The checker therefore
//! rejects, at the `spawn` call, a spawned function that uses a global variable, directly or through
//! the functions and methods it can reach.
//!
//! Allowed: calls, classes, parameters (a thread's arguments are moved into it), and *constants*: a
//! global assigned exactly once, at the top level, with a number, bool or string literal. Nothing can
//! change or free such a global while a thread reads it. Everything else shared between threads must
//! travel as a `Channel`, `Mutex` or `Atomic` argument.
//!
//! The analysis is syntactic and conservative. A method call `x.m()` reaches every method named `m`;
//! naming a class (a constructor call, a parameter or field type) reaches all its methods, because
//! destructors and operators run implicitly; and a spawned function that takes a function value
//! reaches every lambda and nested function of the program.

use crate::modules::FILE_STRIDE;
use crate::parser::{Arm, Expr, FPiece, Func, Pattern, Program, Stmt, Ty, TypeKind};
use std::collections::{HashMap, HashSet, VecDeque};

/// One use of a global variable found in a function body.
pub(super) struct Use {
    pub(super) name: String,
    pub(super) write: bool,
    pub(super) line: usize,
}

/// What a function body mentions.
#[derive(Default)]
pub(super) struct Body {
    pub(super) uses: Vec<Use>,
    pub(super) calls: Vec<String>, // functions and classes named, methods called (as `.name`)
    pub(super) types: Vec<String>, // class names appearing in type annotations
    pub(super) takes_fn: bool,     // a function-typed parameter or variable
    pub(super) has_closures: bool, // contains a lambda or nested function
}

pub(super) struct Info<'a> {
    pub(super) prog: &'a Program,
    pub(super) globals: HashSet<String>,
    pub(super) constants: HashSet<String>,
    pub(super) funcs: HashMap<&'a str, &'a Func>,
    pub(super) methods: HashMap<&'a str, Vec<&'a str>>,       // method name -> full names "Class.method"
    pub(super) class_methods: HashMap<&'a str, Vec<&'a str>>, // class -> full names
}

/// Check every `spawn(f, ...)` of the program. Called before code generation.
pub(super) fn check(prog: &Program) -> Result<(), String> {
    let mut sites: Vec<(String, usize)> = Vec::new();
    for f in &prog.funcs {
        if f.line / FILE_STRIDE != 1 {
            find_spawns(&f.body, &mut sites);
        }
    }
    find_spawns(&prog.main, &mut sites);
    if sites.is_empty() {
        return Ok(());
    }
    let info = Info::new(prog);
    let mut seen: HashSet<String> = HashSet::new();
    for (target, line) in sites {
        if seen.insert(target.clone()) {
            info.check_target(&target, line)?;
        }
    }
    Ok(())
}

fn find_spawns(body: &[Stmt], out: &mut Vec<(String, usize)>) {
    visit_stmts(body, &mut |e| {
        if let Expr::Call(name, args, line) = e {
            if name == "spawn" {
                if let Some(Expr::Var(f, _)) = args.first() {
                    out.push((f.clone(), *line));
                }
            }
        }
    });
}

// ---- generic traversal -------------------------------------------------------------------------

/// Call `f` on every expression of the statements, innermost last.
fn visit_stmts(body: &[Stmt], f: &mut dyn FnMut(&Expr)) {
    for s in body {
        visit_stmt(s, f);
    }
}

fn visit_stmt(s: &Stmt, f: &mut dyn FnMut(&Expr)) {
    match s {
        Stmt::Assign(_, e, _) | Stmt::AnnAssign(_, _, e, _) | Stmt::FieldInit(_, _, e, _) | Stmt::Unpack(_, e, _, _) => visit_expr(e, f),
        Stmt::If(c, a, b, _) => {
            visit_expr(c, f);
            visit_stmts(a, f);
            visit_stmts(b, f);
        }
        Stmt::While(c, b, _) => {
            visit_expr(c, f);
            visit_stmts(b, f);
        }
        Stmt::Expr(e) => visit_expr(e, f),
        Stmt::Return(e, _) => {
            if let Some(e) = e {
                visit_expr(e, f);
            }
        }
        Stmt::ForRange(_, a, b, _, body, _) => {
            visit_expr(a, f);
            visit_expr(b, f);
            visit_stmts(body, f);
        }
        Stmt::IndexAssign(a, b, c, _) => {
            visit_expr(a, f);
            visit_expr(b, f);
            visit_expr(c, f);
        }
        Stmt::FieldAssign(a, _, b, _) => {
            visit_expr(a, f);
            visit_expr(b, f);
        }
        Stmt::Match(e, arms, _) => {
            visit_expr(e, f);
            for Arm { guard, body, .. } in arms {
                if let Some(g) = guard {
                    visit_expr(g, f);
                }
                visit_stmts(body, f);
            }
        }
        Stmt::With(e, _, body, _) | Stmt::ForIn(_, e, body, _) => {
            visit_expr(e, f);
            visit_stmts(body, f);
        }
        Stmt::NestedDef(func, _) => visit_stmts(&func.body, f),
        Stmt::Nonlocal(..) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Global(..) | Stmt::Pass => {}
    }
}

fn visit_expr(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match e {
        Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Var(..) => {}
        Expr::Not(a, _) | Expr::Neg(a, _) | Expr::Compl(a, _) | Expr::Field(a, _, _) | Expr::Kw(_, a, _) | Expr::Lambda(_, a, _) => visit_expr(a, f),
        Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) | Expr::Index(a, b, _) => {
            visit_expr(a, f);
            visit_expr(b, f);
        }
        Expr::Slice(a, lo, hi, _) => {
            visit_expr(a, f);
            for x in [lo, hi].into_iter().flatten() {
                visit_expr(x, f);
            }
        }
        Expr::Dict(pairs, _) => {
            for (k, v) in pairs {
                visit_expr(k, f);
                visit_expr(v, f);
            }
        }
        Expr::Tuple(v, _) | Expr::List(v, _) | Expr::Call(_, v, _) => v.iter().for_each(|x| visit_expr(x, f)),
        Expr::FString(pieces, _) => {
            for p in pieces {
                if let FPiece::Val(x, _) = p {
                    visit_expr(x, f);
                }
            }
        }
        Expr::Method(r, _, args, _) | Expr::CallValue(r, args, _) => {
            visit_expr(r, f);
            args.iter().for_each(|x| visit_expr(x, f));
        }
    }
}

fn ty_names(t: &Ty, out: &mut Vec<String>) {
    match t {
        Ty::Named(n) => out.push(n.clone()),
        Ty::App(n, args) => {
            out.push(n.clone());
            args.iter().for_each(|a| ty_names(a, out));
        }
        Ty::List(a) | Ty::Ref(a) | Ty::MutRef(a) => ty_names(a, out),
        Ty::Dict(k, v) => {
            ty_names(k, out);
            ty_names(v, out);
        }
        Ty::Tuple(ts) => ts.iter().for_each(|a| ty_names(a, out)),
        Ty::Fn(ps, r) => {
            ps.iter().for_each(|a| ty_names(a, out));
            if let Some(r) = r {
                ty_names(r, out);
            }
        }
        _ => {}
    }
}

fn has_fn(t: &Ty) -> bool {
    match t {
        Ty::Fn(..) => true,
        Ty::List(a) | Ty::Ref(a) | Ty::MutRef(a) => has_fn(a),
        Ty::Dict(k, v) => has_fn(k) || has_fn(v),
        Ty::Tuple(ts) => ts.iter().any(has_fn),
        Ty::App(_, a) => a.iter().any(has_fn),
        _ => false,
    }
}

pub(super) fn pattern_names(p: &Pattern, out: &mut HashSet<String>) {
    match p {
        Pattern::Capture(n) => {
            out.insert(n.clone());
        }
        Pattern::Variant { subs, .. } => subs.iter().for_each(|s| pattern_names(s, out)),
        Pattern::Or(ps) => ps.iter().for_each(|s| pattern_names(s, out)),
        _ => {}
    }
}

/// The root variable of `x`, `x[i]`, `x.f`, ... (what an in-place write changes).
pub(super) fn root(e: &Expr) -> Option<&str> {
    match e {
        Expr::Var(n, _) => Some(n),
        Expr::Index(a, _, _) | Expr::Field(a, _, _) | Expr::Slice(a, _, _, _) => root(a),
        _ => None,
    }
}

// ---- the analysis ------------------------------------------------------------------------------

/// Names a block assigns (declares as locals), and names declared `global`.
pub(super) fn declared(body: &[Stmt], locals: &mut HashSet<String>, global_decl: &mut HashSet<String>) {
    for s in body {
        match s {
            Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) | Stmt::ForRange(n, _, _, _, _, _) | Stmt::ForIn(n, _, _, _) => {
                locals.insert(n.clone());
            }
            Stmt::Unpack(ns, _, _, _) => locals.extend(ns.iter().cloned()),
            Stmt::NestedDef(f, _) => {
                locals.insert(f.name.clone());
            }
            Stmt::With(_, Some(n), _, _) => {
                locals.insert(n.clone());
            }
            Stmt::Global(ns, _) => global_decl.extend(ns.iter().cloned()),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| pattern_names(&a.pat, locals)),
            _ => {}
        }
        match s {
            Stmt::If(_, a, b, _) => {
                declared(a, locals, global_decl);
                declared(b, locals, global_decl);
            }
            Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => declared(b, locals, global_decl),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| declared(&a.body, locals, global_decl)),
            _ => {}
        }
    }
}

struct Scan<'a> {
    globals: &'a HashSet<String>,
    global_decl: HashSet<String>,
    body: Body,
}

impl Scan<'_> {
    fn stmts(&mut self, body: &[Stmt], locals: &HashSet<String>) {
        for s in body {
            self.stmt(s, locals);
        }
    }

    fn is_global(&self, n: &str, locals: &HashSet<String>) -> bool {
        self.globals.contains(n) && (self.global_decl.contains(n) || !locals.contains(n))
    }

    fn write(&mut self, n: &str, locals: &HashSet<String>, line: usize) {
        if self.is_global(n, locals) {
            self.body.uses.push(Use { name: n.to_string(), write: true, line });
        }
    }

    fn stmt(&mut self, s: &Stmt, locals: &HashSet<String>) {
        match s {
            Stmt::Assign(n, e, l) => {
                self.write(n, locals, *l);
                self.expr(e, locals);
            }
            Stmt::AnnAssign(n, t, e, l) => {
                self.write(n, locals, *l);
                self.ty(t);
                self.expr(e, locals);
            }
            Stmt::FieldInit(_, t, e, _) => {
                self.ty(t);
                self.expr(e, locals);
            }
            Stmt::Unpack(ns, e, _, l) => {
                ns.iter().for_each(|n| self.write(n, locals, *l));
                self.expr(e, locals);
            }
            Stmt::IndexAssign(t, i, v, l) => {
                if let Some(r) = root(t) {
                    self.write(r, locals, *l);
                }
                [t, i, v].into_iter().for_each(|x| self.expr(x, locals));
            }
            Stmt::FieldAssign(t, _, v, l) => {
                if let Some(r) = root(t) {
                    self.write(r, locals, *l);
                }
                self.expr(t, locals);
                self.expr(v, locals);
            }
            Stmt::If(c, a, b, _) => {
                self.expr(c, locals);
                self.stmts(a, locals);
                self.stmts(b, locals);
            }
            Stmt::While(c, b, _) => {
                self.expr(c, locals);
                self.stmts(b, locals);
            }
            Stmt::Expr(e) => self.expr(e, locals),
            Stmt::Return(e, _) => {
                if let Some(e) = e {
                    self.expr(e, locals);
                }
            }
            Stmt::ForRange(_, a, b, _, body, _) => {
                self.expr(a, locals);
                self.expr(b, locals);
                self.stmts(body, locals);
            }
            Stmt::ForIn(_, e, body, _) | Stmt::With(e, _, body, _) => {
                self.expr(e, locals);
                self.stmts(body, locals);
            }
            Stmt::Match(e, arms, _) => {
                self.expr(e, locals);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g, locals);
                    }
                    self.stmts(&a.body, locals);
                }
            }
            Stmt::NestedDef(f, _) => {
                self.body.has_closures = true;
                let mut inner = locals.clone();
                inner.extend(f.params.iter().map(|p| p.0.clone()));
                let mut dg = HashSet::new();
                declared(&f.body, &mut inner, &mut dg);
                self.global_decl.extend(dg);
                f.params.iter().for_each(|p| self.ty(&p.1));
                self.stmts(&f.body, &inner);
            }
            Stmt::Nonlocal(..) | Stmt::Break(_) | Stmt::Continue(_) | Stmt::Global(..) | Stmt::Pass => {}
        }
    }

    fn ty(&mut self, t: &Ty) {
        ty_names(t, &mut self.body.types);
        if has_fn(t) {
            self.body.takes_fn = true;
        }
    }

    fn expr(&mut self, e: &Expr, locals: &HashSet<String>) {
        match e {
            Expr::Var(n, l) => {
                if self.is_global(n, locals) {
                    self.body.uses.push(Use { name: n.clone(), write: false, line: *l });
                } else if !locals.contains(n) {
                    // a function or class named as a value
                    self.body.calls.push(n.clone());
                }
            }
            Expr::Call(n, args, _) => {
                self.body.calls.push(n.clone());
                args.iter().for_each(|a| self.expr(a, locals));
            }
            Expr::Method(r, m, args, _) => {
                self.body.calls.push(format!(".{m}"));
                self.expr(r, locals);
                args.iter().for_each(|a| self.expr(a, locals));
            }
            Expr::Lambda(ps, body, _) => {
                self.body.has_closures = true;
                let mut inner = locals.clone();
                inner.extend(ps.iter().cloned());
                self.expr(body, &inner);
            }
            Expr::CallValue(f, args, _) => {
                self.expr(f, locals);
                args.iter().for_each(|a| self.expr(a, locals));
            }
            Expr::Not(a, _) | Expr::Neg(a, _) | Expr::Compl(a, _) | Expr::Field(a, _, _) | Expr::Kw(_, a, _) => self.expr(a, locals),
            Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) | Expr::Index(a, b, _) => {
                self.expr(a, locals);
                self.expr(b, locals);
            }
            Expr::Slice(a, lo, hi, _) => {
                self.expr(a, locals);
                for x in [lo, hi].into_iter().flatten() {
                    self.expr(x, locals);
                }
            }
            Expr::Dict(pairs, _) => {
                for (k, v) in pairs {
                    self.expr(k, locals);
                    self.expr(v, locals);
                }
            }
            Expr::Tuple(v, _) | Expr::List(v, _) => v.iter().for_each(|x| self.expr(x, locals)),
            Expr::FString(pieces, _) => {
                for p in pieces {
                    if let FPiece::Val(x, _) = p {
                        self.expr(x, locals);
                    }
                }
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }
}

fn is_literal(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) => true,
        Expr::Neg(x, _) => matches!(**x, Expr::Int(_) | Expr::Float(_)),
        _ => false,
    }
}

impl<'a> Info<'a> {
    pub(super) fn new(prog: &'a Program) -> Self {
        // Globals: variables first assigned directly at the top level.
        let mut globals: HashSet<String> = HashSet::new();
        for s in &prog.main {
            match s {
                Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) => {
                    globals.insert(n.clone());
                }
                Stmt::Unpack(ns, _, _, _) => globals.extend(ns.iter().cloned()),
                _ => {}
            }
        }
        // Constants: assigned once in the whole program, at the top level, from a literal.
        let mut count: HashMap<String, usize> = HashMap::new();
        let mut bump = |n: &str| *count.entry(n.to_string()).or_insert(0) += 1;
        count_assigns(&prog.main, &globals, &mut bump);
        for f in &prog.funcs {
            if f.line / FILE_STRIDE == 1 {
                continue;
            }
            let (mut locals, mut gd) = (HashSet::new(), HashSet::new());
            declared(&f.body, &mut locals, &mut gd);
            // assignments in a function count only for names it declares `global`
            let only: HashSet<String> = gd;
            count_assigns(&f.body, &only, &mut bump);
        }
        let constants = prog
            .main
            .iter()
            .filter_map(|s| match s {
                Stmt::Assign(n, e, _) | Stmt::AnnAssign(n, _, e, _) if is_literal(e) && count.get(n) == Some(&1) => Some(n.clone()),
                _ => None,
            })
            .collect();
        let mut funcs = HashMap::new();
        let mut methods: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut class_methods: HashMap<&str, Vec<&str>> = HashMap::new();
        for f in &prog.funcs {
            funcs.insert(f.name.as_str(), f);
            if let Some((c, m)) = f.name.split_once('.') {
                methods.entry(m).or_default().push(f.name.as_str());
                class_methods.entry(c).or_default().push(f.name.as_str());
            }
        }
        Info { prog, globals, constants, funcs, methods, class_methods }
    }

    pub(super) fn scan(&self, f: &Func) -> Body {
        let mut locals: HashSet<String> = f.params.iter().map(|p| p.0.clone()).collect();
        let mut sc = Scan { globals: &self.globals, global_decl: HashSet::new(), body: Body::default() };
        declared(&f.body, &mut locals, &mut sc.global_decl);
        for p in &f.params {
            sc.ty(&p.1);
        }
        if let Some(r) = &f.ret {
            sc.ty(r);
        }
        sc.stmts(&f.body, &locals);
        sc.body
    }

    fn check_target(&self, target: &str, site_line: usize) -> Result<(), String> {
        let Some(root) = self.funcs.get(target) else { return Ok(()) }; // spawn reports unknown functions itself
        let mut parent: HashMap<&str, &str> = HashMap::new();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        let mut classes_done: HashSet<String> = HashSet::new();
        let mut universal_closures = false;
        queue.push_back(root.name.as_str());
        seen.insert(root.name.as_str());
        while let Some(name) = queue.pop_front() {
            let f = self.funcs[name];
            if f.line / FILE_STRIDE == 1 {
                continue; // the prelude and the standard library touch no user globals
            }
            let body = self.scan(f);
            for u in &body.uses {
                if self.constants.contains(&u.name) && !u.write {
                    continue;
                }
                return Err(self.message(target, site_line, name, &parent, u));
            }
            let mut reach: Vec<&str> = Vec::new();
            for c in &body.calls {
                if let Some(m) = c.strip_prefix('.') {
                    reach.extend(self.methods.get(m).into_iter().flatten().copied());
                    continue;
                }
                let base = c.split('[').next().unwrap_or(c);
                if let Some((key, _)) = self.funcs.get_key_value(base) {
                    reach.push(*key);
                }
                let class = base.split('.').next().unwrap_or(base);
                self.add_class(class, &mut classes_done, &mut reach);
            }
            for t in &body.types {
                self.add_class(t.split('[').next().unwrap_or(t), &mut classes_done, &mut reach);
            }
            if body.takes_fn {
                universal_closures = true;
            }
            for r in reach {
                if seen.insert(r) {
                    parent.insert(r, name);
                    queue.push_back(r);
                }
            }
        }
        if universal_closures {
            self.check_closures(target, site_line)?;
        }
        Ok(())
    }

    /// A class named in a reachable function: all its methods (destructor, operators), its parent
    /// and the classes of its fields can run in the thread.
    pub(super) fn add_class<'b>(&'b self, class: &str, done: &mut HashSet<String>, reach: &mut Vec<&'b str>) {
        if !done.insert(class.to_string()) {
            return;
        }
        reach.extend(self.class_methods.get(class).into_iter().flatten().copied());
        if let Some(td) = self.prog.types.iter().find(|t| t.name == class) {
            let mut names = Vec::new();
            if let Some(p) = &td.parent {
                names.push(p.clone());
            }
            if let TypeKind::Struct(fields) = &td.kind {
                fields.iter().for_each(|(_, t)| ty_names(t, &mut names));
            }
            for n in names {
                self.add_class(n.split('[').next().unwrap_or(&n), done, reach);
            }
        }
    }

    /// A reachable function takes a function value, which could be any lambda or nested function.
    fn check_closures(&self, target: &str, site_line: usize) -> Result<(), String> {
        // Gather every closure of the program with the local names visible where it is written.
        let mut lambdas: Vec<(HashSet<String>, HashSet<String>, Expr)> = Vec::new(); // (locals, global decls, body)
        let mut defs: Vec<(HashSet<String>, Func)> = Vec::new();
        let mut gather = |body: &[Stmt], params: &[(String, Ty)], is_main: bool| {
            let mut locals: HashSet<String> = params.iter().map(|p| p.0.clone()).collect();
            let mut gd = HashSet::new();
            if !is_main {
                // the top-level variables of main are the globals themselves, not locals
                declared(body, &mut locals, &mut gd);
            }
            visit_stmts(body, &mut |e| {
                if let Expr::Lambda(ps, b, _) = e {
                    let mut l = locals.clone();
                    l.extend(ps.iter().cloned());
                    lambdas.push((l, gd.clone(), (**b).clone()));
                }
            });
            nested_defs(body, &mut |f: &Func| defs.push((locals.clone(), f.clone())));
        };
        for f in &self.prog.funcs {
            if f.line / FILE_STRIDE != 1 {
                gather(&f.body, &f.params, false);
            }
        }
        gather(&self.prog.main, &[], true);
        let bad = |sc: &Scan| sc.body.uses.iter().find(|u| !(self.constants.contains(&u.name) && !u.write)).map(|u| self.closure_message(target, site_line, u));
        for (locals, gd, body) in &lambdas {
            let mut sc = Scan { globals: &self.globals, global_decl: gd.clone(), body: Body::default() };
            sc.expr(body, locals);
            if let Some(m) = bad(&sc) {
                return Err(m);
            }
        }
        for (outer, f) in &defs {
            let mut l = outer.clone();
            l.extend(f.params.iter().map(|p| p.0.clone()));
            let mut sc = Scan { globals: &self.globals, global_decl: HashSet::new(), body: Body::default() };
            declared(&f.body, &mut l, &mut sc.global_decl);
            sc.stmts(&f.body, &l);
            if let Some(m) = bad(&sc) {
                return Err(m);
            }
        }
        Ok(())
    }

    fn shown(line: usize) -> usize {
        line % FILE_STRIDE
    }

    fn how(u: &Use) -> &'static str {
        if u.write {
            "assigns"
        } else {
            "reads"
        }
    }

    const ADVICE: &'static str = "a thread must not use global variables: another thread can change or free them while it runs. \
Give the thread what it needs as an argument instead, and share changing state through a Channel, a Mutex or an Atomic";

    fn message(&self, target: &str, site_line: usize, at: &str, parent: &HashMap<&str, &str>, u: &Use) -> String {
        let mut chain = vec![at];
        let mut cur = at;
        while let Some(p) = parent.get(cur) {
            chain.push(p);
            cur = p;
        }
        chain.reverse();
        let who = if chain.len() == 1 {
            format!("'{at}'")
        } else {
            format!("'{at}' (reached from '{target}' through {})", chain.join(" -> "))
        };
        format!(
            "line {site_line}: spawn({target}) is not allowed: {who} {} the global variable '{}' (line {}); {}",
            Self::how(u),
            u.name,
            Self::shown(u.line),
            Self::ADVICE
        )
    }

    fn closure_message(&self, target: &str, site_line: usize, u: &Use) -> String {
        format!(
            "line {site_line}: spawn({target}) is not allowed: it can call a function value, and a lambda or nested function {} the global variable '{}' (line {}); {}",
            Self::how(u),
            u.name,
            Self::shown(u.line),
            Self::ADVICE
        )
    }
}

/// Count the assignments to the names in `only` (or to every name for the top level: globals).
fn count_assigns(body: &[Stmt], only: &HashSet<String>, bump: &mut dyn FnMut(&str)) {
    for s in body {
        match s {
            Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) | Stmt::ForRange(n, _, _, _, _, _) | Stmt::ForIn(n, _, _, _) => {
                if only.contains(n) {
                    bump(n);
                }
            }
            Stmt::Unpack(ns, _, _, _) => ns.iter().filter(|n| only.contains(*n)).for_each(|n| bump(n)),
            _ => {}
        }
        match s {
            Stmt::If(_, a, b, _) => {
                count_assigns(a, only, bump);
                count_assigns(b, only, bump);
            }
            Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => count_assigns(b, only, bump),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| count_assigns(&a.body, only, bump)),
            _ => {}
        }
    }
}

/// Call `f` on every nested `def` found in the statements (at any depth).
fn nested_defs(body: &[Stmt], f: &mut dyn FnMut(&Func)) {
    for s in body {
        match s {
            Stmt::NestedDef(func, _) => {
                f(func);
                nested_defs(&func.body, f);
            }
            Stmt::If(_, a, b, _) => {
                nested_defs(a, f);
                nested_defs(b, f);
            }
            Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => nested_defs(b, f),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| nested_defs(&a.body, f)),
            _ => {}
        }
    }
}
