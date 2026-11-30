//! `for i in parallel(range(n))`: which loop bodies may run on several threads at once.
//!
//! A parallel loop cuts its index range into chunks and runs them on the runtime's worker pool, while the
//! thread that started the loop waits. For that to give the same answer as the sequential loop, the
//! iterations must not depend on each other, so the checker accepts a body only when it is clear from the
//! text that they do not. It is syntactic and conservative, like the `spawn` check (spawncheck.rs): it can
//! reject a loop that would have been safe, and it never accepts one that is not.
//!
//! What a body may do:
//! * read any variable of the enclosing function or of the top level, and call functions and methods that
//!   only read (the thread that started the loop is waiting, so nothing changes under the workers);
//! * work on variables of its own (everything it assigns for the first time, and the loop variable);
//! * store into an outer list with `out[i] = value`, where `i` is the loop variable itself: every
//!   iteration then writes a different slot. The list may appear nowhere else in the body (not even in
//!   `len(out)`), so no iteration reads what another one writes. `out[i] += x` is such a store;
//! * use a `Channel`, a `Mutex` or an `Atomic` (their methods synchronize);
//! * stop the program (a failed overflow, bounds or division check). Which iteration fails first may differ
//!   from the sequential loop when several would fail.
//!
//! What it may not do: assign a variable that exists outside the loop (each worker would work on its own
//! copy), store anywhere but `out[i]`, call a method that changes an outer value (`append`, `sort`, a method
//! taking `mut[Self]`, ...), call a function that assigns a global variable, call a function value, define
//! a lambda or a nested function, use `return`, `break` (outside a loop of its own), `defer`, `spawn`,
//! `global`, `nonlocal` or a nested `parallel`, or call the functions that share state without a lock
//! (`input`, `read_line`, `read_file`, `write_file`, `env_var`, `rand_seed`, `rand_int`, `exit`).
//!
//! `for x in parallel(xs)` walks a list of numbers or booleans; `x` is a copy of the element, and the body
//! may store nowhere in an outer list (there is no index to keep the stores apart).

use super::spawncheck::{declared, pattern_names, root, Info};
use crate::modules::FILE_STRIDE;
use crate::parser::{Expr, FPiece, Func, Program, Stmt};
use std::collections::{HashMap, HashSet, VecDeque};

/// Functions that use a buffer shared by the whole process, or that end the program in a way the loop could
/// not take back.
const SHARED_STATE: &[&str] = &["input", "read_line", "read_file", "write_file", "env_var", "rand_seed", "rand_int", "exit"];

/// Methods that change the list, dict or string they are called on.
const MUTATORS: &[&str] = &["append", "extend", "insert", "pop", "remove", "clear", "sort", "reverse", "update", "setdefault", "popitem"];

struct Site<'a> {
    func: Option<&'a Func>,
    var: &'a str,
    arg: &'a Expr,
    body: &'a [Stmt],
    line: usize,
}

/// True for `parallel(...)` used as the iterable of a loop.
pub(super) fn is_parallel_call(e: &Expr) -> bool {
    matches!(e, Expr::Call(n, _, _) if n == "parallel")
}

/// Check every parallel loop of the program. Called before code generation.
pub(super) fn check(prog: &Program) -> Result<(), String> {
    let mut sites: Vec<Site> = Vec::new();
    for f in &prog.funcs {
        if f.line / FILE_STRIDE != 1 {
            find(&f.body, Some(f), &mut sites);
        }
    }
    find(&prog.main, None, &mut sites);
    if sites.is_empty() {
        return Ok(());
    }
    let info = Info::new(prog);
    let mutating_methods: HashSet<&str> = prog
        .funcs
        .iter()
        .filter(|f| f.line / FILE_STRIDE != 1)
        .filter_map(|f| {
            let (_, m) = f.name.split_once('.')?;
            matches!(f.params.first(), Some((_, crate::parser::Ty::MutRef(_)))).then_some(m)
        })
        .collect();
    for s in &sites {
        Checker::new(&info, &mutating_methods, s).run()?;
    }
    Ok(())
}

fn find<'a>(body: &'a [Stmt], func: Option<&'a Func>, out: &mut Vec<Site<'a>>) {
    for s in body {
        match s {
            Stmt::ForIn(var, Expr::Call(n, args, _), b, line) if n == "parallel" && args.len() == 1 => {
                out.push(Site { func, var, arg: &args[0], body: b, line: *line });
                find(b, func, out);
            }
            Stmt::If(_, a, b, _) => {
                find(a, func, out);
                find(b, func, out);
            }
            Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => find(b, func, out),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| find(&a.body, func, out)),
            _ => {}
        }
    }
}

fn is_site(s: &Stmt, site_line: usize) -> bool {
    matches!(s, Stmt::ForIn(_, e, _, l) if *l == site_line && is_parallel_call(e))
}

/// Does the statement contain the loop at `site_line` (or is it that loop)?
fn has_site(s: &Stmt, site_line: usize) -> bool {
    if is_site(s, site_line) {
        return true;
    }
    let any = |b: &[Stmt]| b.iter().any(|x| has_site(x, site_line));
    match s {
        Stmt::If(_, a, b, _) => any(a) || any(b),
        Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => any(b),
        Stmt::Match(_, arms, _) => arms.iter().any(|a| any(&a.body)),
        _ => false,
    }
}

/// The names that are visible at the loop at `site_line`: what the enclosing blocks declared before it, and
/// the variables of the loops it is inside. A variable first assigned in a block that has ended is gone (a
/// block's variables exist only inside it), so it is not counted, and neither is anything declared after the
/// loop. Returns true once the loop is found.
fn visible_before(body: &[Stmt], site_line: usize, out: &mut HashSet<String>) -> bool {
    for s in body {
        if is_site(s, site_line) {
            return true;
        }
        if has_site(s, site_line) {
            match s {
                Stmt::If(_, a, b, _) => {
                    if !visible_before(a, site_line, out) {
                        visible_before(b, site_line, out);
                    }
                }
                Stmt::While(_, b, _) => {
                    visible_before(b, site_line, out);
                }
                Stmt::ForRange(n, _, _, _, b, _) | Stmt::ForIn(n, _, b, _) => {
                    out.insert(n.clone());
                    visible_before(b, site_line, out);
                }
                Stmt::With(_, name, b, _) => {
                    out.extend(name.iter().cloned());
                    visible_before(b, site_line, out);
                }
                Stmt::Match(_, arms, _) => {
                    for a in arms {
                        if a.body.iter().any(|x| has_site(x, site_line)) {
                            pattern_names(&a.pat, out);
                            visible_before(&a.body, site_line, out);
                        }
                    }
                }
                _ => {}
            }
            return true;
        }
        match s {
            Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) => {
                out.insert(n.clone());
            }
            Stmt::Unpack(ns, _, _, _) => out.extend(ns.iter().cloned()),
            Stmt::NestedDef(f, _) => {
                out.insert(f.name.clone());
            }
            _ => {}
        }
    }
    false
}

struct Checker<'a> {
    info: &'a Info<'a>,
    mutating: &'a HashSet<&'a str>,
    site: &'a Site<'a>,
    elem_form: bool,
    /// Names the loop body declares itself.
    own: HashSet<String>,
    /// Names that exist outside the loop (parameters, earlier locals, `global` names, top-level variables).
    outside: HashSet<String>,
    gdecl: HashSet<String>,
    /// Outer lists stored into with `out[i] = ...`, and how many times each name was mentioned in the body
    /// and how many of those mentions were `out[i]`.
    written: HashSet<String>,
    uses: HashMap<String, usize>,
    ok_uses: HashMap<String, usize>,
}

type R = Result<(), String>;

impl<'a> Checker<'a> {
    fn new(info: &'a Info<'a>, mutating: &'a HashSet<&'a str>, site: &'a Site<'a>) -> Self {
        Checker {
            info,
            mutating,
            site,
            elem_form: !matches!(site.arg, Expr::Call(n, _, _) if n == "range"),
            own: HashSet::new(),
            outside: HashSet::new(),
            gdecl: HashSet::new(),
            written: HashSet::new(),
            uses: HashMap::new(),
            ok_uses: HashMap::new(),
        }
    }

    fn err(&self, line: usize, why: &str) -> R {
        Err(format!("line {line}: this parallel loop cannot run its iterations on several threads at once: {why}"))
    }

    fn run(&mut self) -> R {
        let site = self.site;
        // The names visible from outside the body.
        match site.func {
            Some(f) => {
                self.outside.extend(f.params.iter().map(|p| p.0.clone()));
                visible_before(&f.body, site.line, &mut self.outside);
                // a name declared `global` anywhere in the function is the global itself
                let mut ignore = HashSet::new();
                declared(&f.body, &mut ignore, &mut self.gdecl);
                self.outside.extend(self.gdecl.iter().cloned());
            }
            None => {
                visible_before(&self.info.prog.main, site.line, &mut self.outside);
            }
        }
        // The names the body declares: its own variables, which hide nothing that is assigned.
        let mut gd = HashSet::new();
        declared(site.body, &mut self.own, &mut gd);
        self.own.insert(site.var.to_string());
        if !gd.is_empty() {
            return self.err(site.line, "the body declares a variable `global`");
        }
        // The iterable.
        match site.arg {
            Expr::Call(n, args, _) if n == "range" => {
                if args.len() > 2 {
                    return self.err(site.line, "`range` takes a start and a stop here, with no step");
                }
                // the bounds are evaluated once, by the thread that starts the loop: nothing to check
            }
            Expr::Var(..) => {}
            _ => return self.err(site.line, "write `parallel(range(n))`, `parallel(range(a, b))` or `parallel(xs)` with a list variable"),
        }
        self.stmts(site.body, 0)?;
        // an outer list that is stored into must be used in no other way
        let mut names: Vec<&String> = self.written.iter().collect();
        names.sort();
        for n in names {
            let total = self.uses.get(n).copied().unwrap_or(0);
            let fine = self.ok_uses.get(n).copied().unwrap_or(0);
            if total > fine {
                return self.err(
                    site.line,
                    &format!(
                        "the list '{n}' is stored into with {n}[{v}] = ..., so the body may use it only as {n}[{v}] (every iteration then has its own slot); \
                         read another list, or copy the value you need before the loop",
                        v = site.var
                    ),
                );
            }
        }
        Ok(())
    }

    /// Is `n`, seen from the body, a variable of the enclosing function or of the top level?
    fn is_outer(&self, n: &str) -> bool {
        if self.own.contains(n) && !self.outside.contains(n) {
            return false;
        }
        self.outside.contains(n) || (self.info.globals.contains(n) && !self.own.contains(n))
    }

    fn stmts(&mut self, body: &[Stmt], loops: usize) -> R {
        for s in body {
            self.stmt(s, loops)?;
        }
        Ok(())
    }

    fn assigned(&self, n: &str, line: usize) -> R {
        if self.outside.contains(n) {
            return self.err(
                line,
                &format!(
                    "it assigns '{n}', which exists outside the loop (each worker would change its own copy). \
                     Store each result with out[{v}] = ..., or share a counter through an Atomic",
                    v = self.site.var
                ),
            );
        }
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt, loops: usize) -> R {
        match s {
            Stmt::Assign(n, e, l) | Stmt::AnnAssign(n, _, e, l) => {
                self.assigned(n, *l)?;
                self.expr(e)
            }
            Stmt::FieldInit(_, _, e, _) => self.expr(e),
            Stmt::Unpack(ns, e, _, l) => {
                for n in ns {
                    self.assigned(n, *l)?;
                }
                self.expr(e)
            }
            Stmt::IndexAssign(t, i, v, l) => {
                if let Some(r) = root(t) {
                    if self.is_outer(r) {
                        let direct = matches!(t, Expr::Var(n, _) if n == r);
                        let by_loop_var = matches!(i, Expr::Var(x, _) if x == self.site.var);
                        if self.elem_form {
                            return self.err(*l, "a loop over `parallel(xs)` cannot store into an outer list; use `parallel(range(n))` and store with out[i] = ...");
                        }
                        if !direct || !by_loop_var {
                            return self.err(
                                *l,
                                &format!(
                                    "it stores into the outer value '{r}' other than as {r}[{v}] = ...; only the slot of the current iteration may be written",
                                    v = self.site.var
                                ),
                            );
                        }
                        self.written.insert(r.to_string());
                        *self.ok_uses.entry(r.to_string()).or_insert(0) += 1;
                        *self.uses.entry(r.to_string()).or_insert(0) += 1;
                        return self.expr(v);
                    }
                }
                self.expr(t)?;
                self.expr(i)?;
                self.expr(v)
            }
            Stmt::FieldAssign(t, _, v, l) => {
                if root(t).is_some_and(|r| self.is_outer(r)) {
                    return self.err(*l, "it assigns a field of a value that exists outside the loop");
                }
                self.expr(t)?;
                self.expr(v)
            }
            Stmt::If(c, a, b, _) => {
                self.expr(c)?;
                self.stmts(a, loops)?;
                self.stmts(b, loops)
            }
            Stmt::While(c, b, _) => {
                self.expr(c)?;
                self.stmts(b, loops + 1)
            }
            Stmt::Expr(e) => self.expr(e),
            Stmt::Return(_, l) => self.err(*l, "`return` would only end the current chunk; compute a value and store it with out[i] = ..."),
            Stmt::ForRange(_, a, b, _, body, _) => {
                self.expr(a)?;
                self.expr(b)?;
                self.stmts(body, loops + 1)
            }
            Stmt::ForIn(_, e, body, l) => {
                if is_parallel_call(e) {
                    return self.err(*l, "parallel loops cannot be nested");
                }
                self.expr(e)?;
                self.stmts(body, loops + 1)
            }
            Stmt::Match(e, arms, _) => {
                self.expr(e)?;
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g)?;
                    }
                    self.stmts(&a.body, loops)?;
                }
                Ok(())
            }
            Stmt::With(_, _, _, l) => self.err(*l, "`with` is not supported in a parallel body"),
            Stmt::NestedDef(_, l) => self.err(*l, "a nested function is not supported in a parallel body"),
            Stmt::Nonlocal(_, l) => self.err(*l, "`nonlocal` is not supported in a parallel body"),
            Stmt::Global(_, l) => self.err(*l, "`global` is not supported in a parallel body"),
            Stmt::Break(l) if loops == 0 => self.err(*l, "`break` would not stop the other iterations; use `continue` to skip this one"),
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Pass => Ok(()),
        }
    }

    /// A global variable written by `name` or by anything it can call: (the variable, the function).
    fn writes_global(&self, start: &str) -> Option<(String, String)> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<&str> = VecDeque::new();
        let mut classes_done: HashSet<String> = HashSet::new();
        let (key, _) = self.info.funcs.get_key_value(start)?;
        queue.push_back(key);
        seen.insert(key);
        while let Some(name) = queue.pop_front() {
            let f = self.info.funcs[name];
            if f.line / FILE_STRIDE == 1 {
                continue;
            }
            let body = self.info.scan(f);
            if let Some(u) = body.uses.iter().find(|u| u.write) {
                return Some((u.name.clone(), name.to_string()));
            }
            let mut reach: Vec<&str> = Vec::new();
            for c in &body.calls {
                if let Some(m) = c.strip_prefix('.') {
                    reach.extend(self.info.methods.get(m).into_iter().flatten().copied());
                    continue;
                }
                let base = c.split('[').next().unwrap_or(c);
                if let Some((k, _)) = self.info.funcs.get_key_value(base) {
                    reach.push(*k);
                }
                self.info.add_class(base.split('.').next().unwrap_or(base), &mut classes_done, &mut reach);
            }
            for t in &body.types {
                self.info.add_class(t.split('[').next().unwrap_or(t), &mut classes_done, &mut reach);
            }
            for r in reach {
                if seen.insert(r) {
                    queue.push_back(r);
                }
            }
        }
        None
    }

    fn call_writes_global(&self, what: &str, starts: &[&str], line: usize) -> R {
        for s in starts {
            if let Some((g, f)) = self.writes_global(s) {
                let how = if f == *s { String::new() } else { format!(" reaches '{f}', and '{f}'") };
                return self.err(
                    line,
                    &format!("it calls {what}, which{how} assigns the global variable '{g}'; a function called from a parallel body may only read globals"),
                );
            }
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> R {
        match e {
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) => Ok(()),
            Expr::Var(n, _) => {
                if self.is_outer(n) {
                    *self.uses.entry(n.clone()).or_insert(0) += 1;
                }
                Ok(())
            }
            Expr::Index(a, b, _) => {
                if let (Expr::Var(r, _), Expr::Var(x, _)) = (&**a, &**b) {
                    if x == self.site.var && self.is_outer(r) {
                        *self.uses.entry(r.clone()).or_insert(0) += 1;
                        *self.ok_uses.entry(r.clone()).or_insert(0) += 1;
                        return Ok(());
                    }
                }
                self.expr(a)?;
                self.expr(b)
            }
            Expr::Not(a, _) | Expr::Neg(a, _) | Expr::Compl(a, _) | Expr::Field(a, _, _) | Expr::Kw(_, a, _) => self.expr(a),
            Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) => {
                self.expr(a)?;
                self.expr(b)
            }
            Expr::Slice(a, lo, hi, _) => {
                self.expr(a)?;
                for x in [lo, hi].into_iter().flatten() {
                    self.expr(x)?;
                }
                Ok(())
            }
            Expr::Dict(pairs, _) => {
                for (k, v) in pairs {
                    self.expr(k)?;
                    self.expr(v)?;
                }
                Ok(())
            }
            Expr::Tuple(v, _) | Expr::List(v, _) => {
                for x in v {
                    self.expr(x)?;
                }
                Ok(())
            }
            Expr::FString(pieces, _) => {
                for p in pieces {
                    if let FPiece::Val(x, _) = p {
                        self.expr(x)?;
                    }
                }
                Ok(())
            }
            Expr::Lambda(_, _, l) => self.err(*l, "a lambda is not supported in a parallel body"),
            Expr::CallValue(_, _, l) => self.err(*l, "calling a function value is not supported in a parallel body"),
            Expr::Method(recv, m, args, l) => {
                if root(recv).is_some_and(|r| self.is_outer(r)) && (MUTATORS.contains(&m.as_str()) || self.mutating.contains(m.as_str())) {
                    return self.err(*l, &format!("it calls .{m}() on a value that exists outside the loop, and that changes it"));
                }
                let reach: Vec<&str> = self.info.methods.get(m.as_str()).into_iter().flatten().copied().collect();
                self.call_writes_global(&format!(".{m}()"), &reach, *l)?;
                self.expr(recv)?;
                for a in args {
                    self.expr(a)?;
                }
                Ok(())
            }
            Expr::Call(n, args, l) => {
                if n == "parallel" || n == "spawn" || n == "defer" {
                    return self.err(*l, &format!("`{n}` is not supported in a parallel body"));
                }
                let user_defined = self.info.funcs.get(n.as_str()).is_some_and(|f| f.line / FILE_STRIDE != 1);
                if SHARED_STATE.contains(&n.as_str()) && !user_defined {
                    return self.err(*l, &format!("`{n}` uses state shared by the whole process, so it cannot be called from several threads at once"));
                }
                let base = n.split('[').next().unwrap_or(n);
                if self.is_outer(base) && !self.info.funcs.contains_key(base) {
                    return self.err(*l, &format!("it calls '{base}', a variable that holds a function value"));
                }
                // arguments passed to a `mut[...]` parameter would change an outer value
                if let Some(f) = self.info.funcs.get(base) {
                    for (a, (_, pty)) in args.iter().zip(&f.params) {
                        let a = if let Expr::Kw(_, x, _) = a { x } else { a };
                        if matches!(pty, crate::parser::Ty::MutRef(_)) && root(a).is_some_and(|r| self.is_outer(r)) {
                            return self.err(*l, &format!("it passes a value that exists outside the loop to a `mut[...]` parameter of '{base}'"));
                        }
                    }
                }
                self.call_writes_global(&format!("'{base}'"), &[base], *l)?;
                let class = base.split('.').next().unwrap_or(base);
                let ctor: Vec<&str> = self.info.class_methods.get(class).into_iter().flatten().copied().collect();
                self.call_writes_global(&format!("the class '{class}'"), &ctor, *l)?;
                for a in args {
                    self.expr(a)?;
                }
                Ok(())
            }
        }
    }
}
