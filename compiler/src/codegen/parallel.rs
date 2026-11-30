//! Lowering of `for i in parallel(range(n))` and `for x in parallel(xs)`.
//!
//! The body becomes a closure (closures.rs) whose code takes a chunk of the index range, `{ for i in
//! range(lo, hi): body }`, and whose environment borrows what the body uses from the enclosing function:
//! numbers and booleans are copied into it, lists, strings and objects are borrowed (a pointer), and a list
//! that the body stores into with `out[i] = ...` is borrowed mutably. The runtime (`rt_par_for`, conc.seto)
//! runs the chunks on its worker pool, and the closure object is dropped when the loop is done.
//!
//! Whether the body may run on several threads at once is decided before code generation, by parcheck.rs.

use super::parcheck::is_parallel_call;
use super::types::FIELDS;
use super::*;

/// The outer lists a body stores into with `name[...] = ...`.
fn stored_lists(body: &[Stmt], out: &mut Vec<String>) {
    for s in body {
        match s {
            Stmt::IndexAssign(Expr::Var(n, _), _, _, _) => {
                if !out.contains(n) {
                    out.push(n.clone());
                }
            }
            Stmt::If(_, a, b, _) => {
                stored_lists(a, out);
                stored_lists(b, out);
            }
            Stmt::While(_, b, _) | Stmt::ForRange(_, _, _, _, b, _) | Stmt::ForIn(_, _, b, _) | Stmt::With(_, _, b, _) => stored_lists(b, out),
            Stmt::Match(_, arms, _) => arms.iter().for_each(|a| stored_lists(&a.body, out)),
            _ => {}
        }
    }
}

impl Gen {
    /// Is this `for` loop a parallel one (and `parallel` not a function of the program's own)?
    pub(super) fn is_parallel_loop(&self, iter: &Expr) -> bool {
        is_parallel_call(iter) && !self.sigs.contains_key("parallel")
    }

    pub(super) fn parallel_for(&mut self, var: &str, iter: &Expr, body: &[Stmt], line: usize) -> R<()> {
        let Expr::Call(_, args, _) = iter else { unreachable!("checked by is_parallel_loop") };
        if self.cur.closure {
            return Err(format!("line {line}: a parallel loop is not supported inside a nested function or a lambda"));
        }
        let [arg] = args.as_slice() else {
            return Err(format!("line {line}: parallel takes one argument: parallel(range(n)) or parallel(xs)"));
        };
        // The index range, and for a list the element the body sees.
        let mut inner: Vec<Stmt> = Vec::new();
        let (lo, hi, index): (Expr, Expr, String) = match arg {
            Expr::Call(r, ra, _) if r == "range" => match ra.as_slice() {
                [h] => (Expr::Int(0), h.clone(), var.to_string()),
                [l, h] => (l.clone(), h.clone(), var.to_string()),
                _ => return Err(format!("line {line}: parallel(range(...)) takes a stop, or a start and a stop; there is no step")),
            },
            Expr::Var(xs, _) => {
                let Ty::List(elem) = self.type_of(arg)? else {
                    return Err(format!("line {line}: parallel needs range(...) or a list variable; '{xs}' is not a list"));
                };
                if elem.is_heap() {
                    return Err(format!(
                        "line {line}: parallel({xs}) walks a list of numbers or booleans; for a list of {elem} write \
                         `for i in parallel(range(len({xs}))):` and use {xs}[i]"
                    ));
                }
                let index = "$pidx".to_string();
                let element = Expr::Index(Box::new(arg.clone()), Box::new(Expr::Var(index.clone(), line)), line);
                inner.push(Stmt::Assign(var.to_string(), element, line));
                (Expr::Int(0), Expr::Call("len".to_string(), vec![arg.clone()], line), index)
            }
            _ => {
                return Err(format!("line {line}: parallel needs range(...) or a list variable, e.g. parallel(range(n)) or parallel(xs)"));
            }
        };
        inner.extend(body.iter().cloned());

        // The outer lists the body stores into are borrowed mutably; the others are only read.
        let mut stored = Vec::new();
        stored_lists(body, &mut stored);
        let mut mutable: Vec<String> = Vec::new();
        let mut global_lists: Vec<String> = Vec::new();
        for n in stored {
            let ty = match self.vars.get(&n) {
                Some(v) => v.ty.clone(),
                None => match self.globals.get(&n) {
                    Some(t) => t.clone(),
                    None => continue, // the body's own variable
                },
            };
            if !matches!(ty, Ty::List(_)) {
                return Err(format!("line {line}: a parallel body can only store into a list with {n}[{var}] = ...; '{n}' is a {ty}"));
            }
            if self.vars.contains_key(&n) {
                mutable.push(n); // a local of the enclosing function is captured
            } else {
                global_lists.push(n); // a top-level list is reached by its global name
            }
        }
        let mut closure_body: Vec<Stmt> = Vec::new();
        if !mutable.is_empty() {
            closure_body.push(Stmt::Nonlocal(mutable, line));
        }
        if !global_lists.is_empty() {
            closure_body.push(Stmt::Global(global_lists, line));
        }
        closure_body.push(Stmt::ForRange(index, Expr::Var("$plo".to_string(), line), Expr::Var("$phi".to_string(), line), 1, inner, line));

        // lo and hi are evaluated once, by this thread, and kept on the stack.
        for bound in [&lo, &hi] {
            let t = self.expr_hint(bound, Some(&Ty::INT))?;
            if t != Ty::INT {
                return Err(format!("line {line}: the bounds of a parallel loop must be i64, found {t}"));
            }
            self.emit("push rax");
            self.depth += 1;
        }
        let params = vec![("$plo".to_string(), Ty::INT), ("$phi".to_string(), Ty::INT)];
        let (cty, _) = self.make_closure(params, None, closure_body, line, true)?;
        let id = self.label();
        let slot = self.hidden_ty(format!("$par{id}"), cty, Kind::Owned);
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        self.emit(&format!("mov rdi, [rax + {FIELDS}]")); // the code pointer: the first field
        self.emit("mov rsi, rax");
        self.emit("mov rdx, [rsp + 8]");
        self.emit("mov rcx, [rsp]");
        self.call("rt_par_for");
        self.emit("add rsp, 16");
        self.depth -= 2;
        self.emit(&format!("mov rdi, {}", Self::slot_addr(slot)));
        self.call("rt_drop");
        self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(slot)));
        Ok(())
    }
}
