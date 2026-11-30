//! AST to IR. Returns `None` for anything outside the subset (see `ir/mod.rs`).
//!
//! The semantics follow the stack-machine code generator exactly: operands are evaluated left to
//! right, `for v in range(a, b, step)` evaluates `a` then `b` once and copies the counter into `v`
//! on every iteration (the counter itself is advanced with a wrapping add), `and`/`or` short-circuit
//! and produce 0 or 1, and a `for`/`while` loop variable keeps its value after the loop only in the
//! sense that nothing can observe it (the checker already scoped it).

use super::*;
use crate::parser::{Arm, Expr, Func, Op, Pattern, Stmt};

struct B {
    insts: Vec<Inst>,
    term: Option<Term>,
}

struct L<'a> {
    env: &'a Env<'a>,
    blocks: Vec<B>,
    cur: usize,
    vars: HashMap<String, (V, T)>,
    nv: usize,
    /// The type (register class) of each virtual register; shorter than `nv` while the rest are `I64`.
    vt: Vec<T>,
    /// (continue target, break target) of the enclosing loops.
    loops: Vec<(usize, usize)>,
    ret: T,
    /// The function being compiled (it may be unrolled once into itself).
    top: String,
    /// The functions being inlined right now: (name, register of the result, block after the call).
    inl: Vec<(String, V, usize)>,
    /// Instructions added by inlining so far (a function stops inlining when this is large).
    grown: usize,
    /// An outlined top-level loop: names bound to a global of `main` (loaded on entry) and the ones written.
    outer_vars: std::collections::HashSet<String>,
    written: std::collections::BTreeSet<String>,
    entry_loads: usize,
    outlined: bool,
    /// The type a pointer variable (a borrowed heap parameter) points to.
    ptys: HashMap<String, Ty>,
    /// The lists this function owns (created by `xs: list[T] = []` at the top of its body): dropped before every return.
    owned: Vec<V>,
    /// The texts of the `Trap` messages used so far.
    msgs: Vec<String>,
    /// The function returns nothing.
    void: bool,
    /// An outlined loop's heap-typed top-level variables loaded so far: the register holding the pointer.
    hg: HashMap<String, V>,
    nonnull: std::collections::HashSet<V>,
}

/// An inlined callee may add this many instructions (a self-call unrolled once may add more).
const INLINE_MAX: usize = 40;
const INLINE_SELF_MAX: usize = 160;
/// How many times the function being compiled is unrolled into itself (a recursive call becomes the body).
const INLINE_SELF_LEVELS: usize = 3;
const INLINE_TOTAL: usize = 400;
const INLINE_DEPTH: usize = 4;

pub fn lower(f: &Func, env: &Env) -> Option<IrFunc> {
    if !f.decorators.is_empty()
        || !f.generics.is_empty()
        || !f.method_generics.is_empty()
        || !f.bounds.is_empty()
        || f.defaults.iter().any(|d| d.is_some())
        || f.params.len() > 6
        || f.name.contains('[')
    {
        return None;
    }
    let (ret, void) = match &f.ret {
        Some(t) => (to_t(t)?, false),
        None => (T::I64, true),
    };
    let mut l = new_l(env, f.params.len(), ret, f.name.clone(), false);
    l.void = void;
    l.new_block();
    for (i, (name, ty)) in f.params.iter().enumerate() {
        let (t, pty) = param_t(ty, env.world)?;
        l.vt.push(t);
        l.vars.insert(name.clone(), (i, t));
        if let Some(p) = pty {
            l.ptys.insert(name.clone(), p);
            l.nonnull.insert(i); // a borrowed parameter is never null: its caller checked it
        }
    }
    for s in &f.body {
        // `xs: list[T] = []` directly in the function body: the list belongs to this function and is dropped when it
        // returns. Anything that would move it (returning it, passing it by value, assigning it) is not in the subset.
        if let Stmt::AnnAssign(name, ty @ Ty::List(elem), Expr::List(items, _), _) = s {
            if items.is_empty() && to_t(elem).is_some() && !l.vars.contains_key(name) {
                let v = l.fresh_t(T::I64);
                l.emit(Inst::Call(Some(v), "rt_list_from_rev".to_string(), vec![Val::Imm(0), Val::Imm(elem.tag()), Val::Imm(0)]));
                l.vars.insert(name.clone(), (v, T::I64));
                l.ptys.insert(name.clone(), ty.clone());
                l.nonnull.insert(v);
                l.owned.push(v);
                continue;
            }
        }
        l.stmt(s)?;
    }
    if l.blocks[l.cur].term.is_none() {
        l.drop_owned();
        l.terminate(Term::Ret(Val::Imm(0)));
    }
    let blocks = l
        .blocks
        .into_iter()
        .map(|b| Block { insts: b.insts, term: b.term.unwrap_or(Term::Ret(Val::Imm(0))) }) // only unreachable blocks end without one
        .collect();
    l.vt.resize(l.nv, T::I64);
    Some(IrFunc { sym: env.sym.to_string(), nparams: f.params.len(), blocks, nvregs: l.nv, vt: l.vt, wrap: None, checked: env.checked, msgs: l.msgs, nonnull: l.nonnull })
}

/// A top-level loop of `main` as a function with no parameters (see `compile_loop`).
pub fn lower_loop(s: &Stmt, env: &Env) -> Option<(IrFunc, Vec<String>)> {
    if !matches!(s, Stmt::While(..) | Stmt::ForRange(..)) {
        return None;
    }
    let mut l = new_l(env, 0, T::I64, String::new(), true);
    l.new_block();
    l.stmt(s)?;
    let written: Vec<String> = l.written.iter().cloned().collect();
    for name in &written {
        let (v, _) = l.vars[name];
        l.emit(Inst::GStore(name.clone(), Val::V(v)));
    }
    l.terminate(Term::Ret(Val::Imm(0)));
    let mut touched: Vec<String> = l.outer_vars.iter().cloned().collect();
    touched.sort();
    let blocks = l.blocks.into_iter().map(|b| Block { insts: b.insts, term: b.term.unwrap_or(Term::Ret(Val::Imm(0))) }).collect();
    l.vt.resize(l.nv, T::I64);
    Some((IrFunc { sym: env.sym.to_string(), nparams: 0, blocks, nvregs: l.nv, vt: l.vt, wrap: None, checked: env.checked, msgs: l.msgs, nonnull: l.nonnull }, touched))
}

fn new_l<'a>(env: &'a Env<'a>, nv: usize, ret: T, top: String, outlined: bool) -> L<'a> {
    L {
        env,
        blocks: Vec::new(),
        cur: 0,
        vars: HashMap::new(),
        nv,
        vt: Vec::new(),
        loops: Vec::new(),
        ret,
        top,
        inl: Vec::new(),
        grown: 0,
        outer_vars: Default::default(),
        written: Default::default(),
        entry_loads: 0,
        outlined,
        ptys: HashMap::new(),
        owned: Vec::new(),
        msgs: Vec::new(),
        void: false,
        hg: HashMap::new(),
        nonnull: Default::default(),
    }
}

impl L<'_> {
    /// The register of a variable: a local, or (in an outlined loop) a top-level variable of `main`,
    /// loaded from its global at the start of the function the first time it is named.
    fn lookup(&mut self, name: &str) -> Option<(V, T)> {
        if let Some(&r) = self.vars.get(name) {
            return Some(r);
        }
        if self.outlined && self.inl.is_empty() {
            let t = *self.env.outer.get(name)?;
            let v = self.fresh_t(t);
            self.blocks[0].insts.insert(self.entry_loads, Inst::GLoad(v, name.to_string()));
            self.entry_loads += 1;
            self.vars.insert(name.to_string(), (v, t));
            self.outer_vars.insert(name.to_string());
            return Some((v, t));
        }
        None
    }

    fn new_block(&mut self) -> usize {
        self.blocks.push(B { insts: Vec::new(), term: None });
        self.blocks.len() - 1
    }
    fn emit(&mut self, i: Inst) {
        self.blocks[self.cur].insts.push(i);
    }
    fn terminate(&mut self, t: Term) {
        if self.blocks[self.cur].term.is_none() {
            self.blocks[self.cur].term = Some(t);
        }
    }
    /// After a jump out of the block, whatever follows is unreachable: give it a block of its own.
    fn kill(&mut self) {
        self.cur = self.new_block();
    }
    fn fresh(&mut self) -> V {
        self.nv += 1;
        self.nv - 1
    }
    /// A fresh register of the given type.
    fn fresh_t(&mut self, t: T) -> V {
        let v = self.fresh();
        self.vt.resize(self.nv, T::I64);
        self.vt[v] = t;
        v
    }

    fn stmts(&mut self, body: &[Stmt]) -> Option<()> {
        for s in body {
            self.stmt(s)?;
        }
        Some(())
    }

    /// Free the lists this function owns (before a return).
    fn drop_owned(&mut self) {
        for v in self.owned.clone() {
            self.emit(Inst::Call(None, "rt_drop".to_string(), vec![Val::V(v)]));
        }
    }

    /// `for x in xs:` over a list of integers, floats or bools: the items are read by index, the list is borrowed (the
    /// checker guarantees the body does not change it), so the length is read on every test and the loop needs no copy.
    fn for_in(&mut self, name: &str, iter: &Expr, body: &[Stmt]) -> Option<()> {
        let (p, ty) = self.ptr_expr(iter)?;
        let Ty::List(elem) = &ty else { return None };
        let et = to_t(elem)?;
        let existing = self.vars.contains_key(name) || (self.outlined && self.inl.is_empty() && self.env.outer.contains_key(name));
        if self.ptys.contains_key(name) {
            return None;
        }
        let idx = self.fresh();
        self.emit(Inst::Mov(idx, Val::Imm(0)));
        let (top, body_b, cont, end) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.terminate(Term::Jmp(top));
        self.cur = top;
        let len = self.fresh();
        self.emit(Inst::Load(len, p, None, 16, Mem::ListHdr));
        self.terminate(Term::Br(Cc::Ge, Val::V(idx), Val::V(len), end, body_b));
        self.cur = body_b;
        let data = self.fresh();
        self.emit(Inst::Load(data, p, None, 40, Mem::ListHdr));
        let item = self.fresh_t(et);
        self.emit(Inst::Load(item, Val::V(data), Some(Val::V(idx)), 0, Mem::ListData));
        self.loops.push((cont, end));
        let r = if existing {
            self.assign(name, Val::V(item), et).and_then(|_| self.stmts(body))
        } else {
            let lv = self.fresh_t(et);
            self.emit(Inst::Mov(lv, Val::V(item)));
            self.vars.insert(name.to_string(), (lv, et));
            let r = self.stmts(body);
            self.vars.remove(name);
            r
        };
        self.loops.pop();
        r?;
        self.terminate(Term::Jmp(cont));
        self.cur = cont;
        self.emit(Inst::Bin(idx, BinOp::AddW, Val::V(idx), Val::Imm(1)));
        self.terminate(Term::Jmp(top));
        self.cur = end;
        Some(())
    }

    fn assign(&mut self, name: &str, val: Val, t: T) -> Option<()> {
        if self.ptys.contains_key(name) {
            return None; // a list the function owns (or borrows) cannot be assigned
        }
        let v = match self.lookup(name) {
            Some((v, vt)) => {
                if vt != t {
                    return None;
                }
                v
            }
            None => {
                let v = self.fresh_t(t);
                self.vars.insert(name.to_string(), (v, t));
                v
            }
        };
        if self.inl.is_empty() && self.outer_vars.contains(name) {
            self.written.insert(name.to_string());
        }
        self.emit(Inst::Mov(v, val));
        Some(())
    }

    fn stmt(&mut self, s: &Stmt) -> Option<()> {
        match s {
            Stmt::Pass => Some(()),
            Stmt::Assign(name, e, _) => {
                let (val, t) = self.expr(e)?;
                self.assign(name, val, t)
            }
            Stmt::AnnAssign(name, ty, e, _) => {
                let want = to_t(ty)?;
                let (val, t) = self.expr(e)?;
                if t != want {
                    return None;
                }
                self.assign(name, val, t)
            }
            Stmt::If(c, then, els, _) => {
                let (tb, eb, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond(c, tb, eb)?;
                self.cur = tb;
                self.stmts(then)?;
                self.terminate(Term::Jmp(end));
                self.cur = eb;
                self.stmts(els)?;
                self.terminate(Term::Jmp(end));
                self.cur = end;
                Some(())
            }
            Stmt::While(c, body, _) => {
                let (cb, bb, eb) = (self.new_block(), self.new_block(), self.new_block());
                self.terminate(Term::Jmp(cb));
                self.cur = cb;
                self.cond(c, bb, eb)?;
                self.cur = bb;
                self.loops.push((cb, eb));
                self.stmts(body)?;
                self.loops.pop();
                self.terminate(Term::Jmp(cb));
                self.cur = eb;
                Some(())
            }
            Stmt::ForRange(name, start, stop, step, body, _) => {
                let (sv, st) = self.expr(start)?;
                if st != T::I64 {
                    return None;
                }
                let ctr = self.fresh();
                self.emit(Inst::Mov(ctr, sv));
                let (lv, lt) = self.expr(stop)?;
                if lt != T::I64 {
                    return None;
                }
                let lim = self.fresh();
                self.emit(Inst::Mov(lim, lv));
                let (top, body_b, cont, end) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
                self.terminate(Term::Jmp(top));
                self.cur = top;
                let exit = if *step > 0 { Cc::Ge } else { Cc::Le };
                self.terminate(Term::Br(exit, Val::V(ctr), Val::V(lim), end, body_b));
                self.cur = body_b;
                // A loop variable that names an existing variable (a top-level variable of `main`, or a local)
                // assigns it on every iteration, like any other assignment. Otherwise it is new and local to
                // the loop: a copy of the counter, or the counter itself when the body never assigns it (the
                // counter only moves after the body).
                let existing = self.vars.contains_key(name.as_str()) || (self.outlined && self.inl.is_empty() && self.env.outer.contains_key(name.as_str()));
                self.loops.push((cont, end));
                let r = if existing {
                    self.assign(name, Val::V(ctr), T::I64).and_then(|_| self.stmts(body))
                } else {
                    if assigns(body, name) {
                        let lv = self.fresh();
                        self.vars.insert(name.clone(), (lv, T::I64));
                        self.emit(Inst::Mov(lv, Val::V(ctr)));
                    } else {
                        self.vars.insert(name.clone(), (ctr, T::I64));
                    }
                    let r = self.stmts(body);
                    self.vars.remove(name);
                    r
                };
                self.loops.pop();
                r?;
                self.terminate(Term::Jmp(cont));
                self.cur = cont;
                self.emit(Inst::Bin(ctr, BinOp::AddW, Val::V(ctr), Val::Imm(*step)));
                self.terminate(Term::Jmp(top));
                self.cur = end;
                Some(())
            }
            Stmt::Break(_) => {
                let (_, b) = *self.loops.last()?;
                self.terminate(Term::Jmp(b));
                self.kill();
                Some(())
            }
            Stmt::Continue(_) => {
                let (c, _) = *self.loops.last()?;
                self.terminate(Term::Jmp(c));
                self.kill();
                Some(())
            }
            Stmt::Return(None, _) => {
                if (self.outlined && self.inl.is_empty()) || !self.void {
                    return None;
                }
                if let Some(&(_, _, join)) = self.inl.last() {
                    self.terminate(Term::Jmp(join));
                } else {
                    self.drop_owned();
                    self.terminate(Term::Ret(Val::Imm(0)));
                }
                self.kill();
                Some(())
            }
            Stmt::Return(Some(e), _) => {
                if (self.outlined && self.inl.is_empty()) || self.void {
                    return None;
                }
                let (v, t) = self.expr(e)?;
                if t != self.ret {
                    return None;
                }
                if let Some(&(_, rv, join)) = self.inl.last() {
                    self.emit(Inst::Mov(rv, v));
                    self.terminate(Term::Jmp(join));
                } else {
                    self.drop_owned();
                    self.terminate(Term::Ret(v));
                }
                self.kill();
                Some(())
            }
            Stmt::ForIn(name, iter, body, _) => self.for_in(name, iter, body),
            Stmt::Expr(Expr::Call(name, args, _)) => {
                self.call(name, args)?;
                Some(())
            }
            Stmt::Expr(Expr::Method(recv, name, args, line)) => {
                self.method_call(recv, name, args, *line)?;
                Some(())
            }
            Stmt::FieldAssign(obj, name, val, _) => {
                let (p, ty) = self.ptr_expr(obj)?;
                let (off, ft) = self.field_of(&ty, name)?;
                let (v, t) = self.expr(val)?;
                if t != ft {
                    return None;
                }
                self.emit(Inst::Store(p, None, off, v, Mem::Obj));
                Some(())
            }
            Stmt::IndexAssign(obj, idx, val, line) => {
                let (p, ty) = self.ptr_expr(obj)?;
                let Ty::List(elem) = &ty else { return None };
                let et = to_t(elem)?;
                let (iv, it) = self.expr(idx)?;
                if it != T::I64 {
                    return None;
                }
                let (v, t) = self.expr(val)?;
                if t != et {
                    return None;
                }
                self.list_set(p, iv, v, *line);
                Some(())
            }
            Stmt::Match(scrut, arms, _) => self.match_stmt(scrut, arms),
            _ => None,
        }
    }

    /// A call of a function of the subset; the value (if it has one) is a fresh register.
    fn call(&mut self, name: &str, args: &[Expr]) -> Option<(Option<Val>, Option<T>)> {
        if self.env.calls.get(name)?.method {
            return None;
        }
        self.call_key(name, None, args)
    }

    /// A call of the function `name` of `Env::calls`, with the receiver of a method call first.
    fn call_key(&mut self, name: &str, recv: Option<(Val, Ty)>, args: &[Expr]) -> Option<(Option<Val>, Option<T>)> {
        let sig = self.env.calls.get(name)?.clone();
        if args.len() + usize::from(recv.is_some()) != sig.params.len() {
            return None;
        }
        let mut vals = Vec::new();
        let mut k = 0;
        if let Some((v, ty)) = recv {
            if sig.ptys[0].as_ref() != Some(&ty) {
                return None;
            }
            vals.push(v);
            k = 1;
        }
        for a in args {
            if let Some(want) = &sig.ptys[k] {
                let (v, ty) = self.ptr_expr(a)?;
                if ty != *want {
                    return None;
                }
                vals.push(v);
            } else {
                let (v, t) = self.expr(a)?;
                if t != sig.params[k] {
                    return None;
                }
                vals.push(v);
            }
            k += 1;
        }
        if let Some(r) = self.try_inline(name, &sig, &vals) {
            return Some(r);
        }
        let dst = sig.ret.map(|t| self.fresh_t(t));
        self.emit(Inst::Call(dst, sig.sym.clone(), vals));
        Some((dst.map(Val::V), sig.ret))
    }

    /// Replace the call by the callee's body when that is small. The callee is lowered into the
    /// current function with its own variables; each `return` becomes a move and a jump to the block
    /// after the call. When the body is outside the subset or too big, everything is rolled back.
    fn try_inline(&mut self, name: &str, sig: &CallSig, vals: &[Val]) -> Option<(Option<Val>, Option<T>)> {
        let body = sig.body.clone()?;
        let void = sig.ret.is_none();
        let ret = sig.ret.unwrap_or(T::I64);
        let is_top = name == self.top;
        let limit = if is_top { INLINE_SELF_MAX } else { INLINE_MAX };
        let depth_of_name = self.inl.iter().filter(|(n, _, _)| n == name).count();
        if self.inl.len() >= INLINE_DEPTH || self.grown >= INLINE_TOTAL || depth_of_name >= if is_top { INLINE_SELF_LEVELS } else { 1 } {
            return None;
        }
        if body.params.len() != vals.len() {
            return None;
        }
        let (saved_cur, saved_nv) = (self.cur, self.nv);
        let snapshot = (self.blocks.iter().map(|b| (b.insts.len(), b.term.clone())).collect::<Vec<_>>(), self.vars.clone(), self.loops.clone(), self.ret, self.ptys.clone(), self.void, self.msgs.len());
        let size_before: usize = self.blocks.iter().map(|b| b.insts.len() + 1).sum();
        let result = self.fresh_t(ret);
        let join = self.new_block();
        let mut vars = HashMap::new();
        let mut ptys = HashMap::new();
        for ((pname, pty), v) in body.params.iter().zip(vals) {
            let (t, pp) = param_t(pty, self.env.world)?;
            let pv = self.fresh_t(t);
            self.emit(Inst::Mov(pv, *v));
            vars.insert(pname.clone(), (pv, t));
            if let Some(p) = pp {
                ptys.insert(pname.clone(), p);
                if matches!(v, Val::V(x) if self.nonnull.contains(x)) {
                    self.nonnull.insert(pv);
                }
            }
        }
        let old_vars = std::mem::replace(&mut self.vars, vars);
        let old_ptys = std::mem::replace(&mut self.ptys, ptys);
        let old_loops = std::mem::take(&mut self.loops);
        let old_ret = std::mem::replace(&mut self.ret, ret);
        let old_void = std::mem::replace(&mut self.void, void);
        self.inl.push((name.to_string(), result, join));
        let ok = self.stmts(&body.body).is_some();
        self.inl.pop();
        self.vars = old_vars;
        self.ptys = old_ptys;
        self.loops = old_loops;
        self.ret = old_ret;
        self.void = old_void;
        let size_after: usize = self.blocks.iter().map(|b| b.insts.len() + 1).sum();
        if ok && size_after - size_before <= limit {
            self.grown += size_after - size_before;
            self.terminate(Term::Jmp(join)); // falling off the end cannot happen in a checked function; harmless
            self.cur = join;
            return Some((if void { None } else { Some(Val::V(result)) }, sig.ret));
        }
        // roll back
        self.cur = saved_cur;
        self.nv = saved_nv;
        self.vt.truncate(saved_nv);
        self.blocks.truncate(snapshot.0.len());
        for (b, (n, t)) in self.blocks.iter_mut().zip(snapshot.0) {
            b.insts.truncate(n);
            b.term = t;
        }
        self.vars = snapshot.1;
        self.loops = snapshot.2;
        self.ret = snapshot.3;
        self.ptys = snapshot.4;
        self.void = snapshot.5;
        self.msgs.truncate(snapshot.6);
        None
    }

    fn expr(&mut self, e: &Expr) -> Option<(Val, T)> {
        match e {
            Expr::Int(n) => i64::try_from(*n).ok().map(|n| (Val::Imm(n), T::I64)),
            Expr::Bool(b) => Some((Val::Imm(*b as i64), T::Bool)),
            Expr::Float(x) => Some((Val::Imm(x.to_bits() as i64), T::F64)),
            Expr::Var(name, _) => {
                if self.ptys.contains_key(name) {
                    return None; // a pointer is only used as the object of a field, an index or a call
                }
                let (v, t) = self.lookup(name)?;
                Some((Val::V(v), t))
            }
            Expr::Field(obj, name, _) => {
                let (p, ty) = self.ptr_expr(obj)?;
                let (off, ft) = self.field_of(&ty, name)?;
                let d = self.fresh_t(ft);
                self.emit(Inst::Load(d, p, None, off, Mem::Obj));
                Some((Val::V(d), ft))
            }
            Expr::Index(obj, idx, line) => {
                let (p, ty) = self.ptr_expr(obj)?;
                let Ty::List(elem) = &ty else { return None };
                let et = to_t(elem)?;
                let (iv, it) = self.expr(idx)?;
                if it != T::I64 {
                    return None;
                }
                let d = self.list_get(p, iv, *line, et);
                Some((Val::V(d), et))
            }
            Expr::Method(recv, name, args, line) => {
                let (v, t) = self.method_call(recv, name, args, *line)?;
                Some((v?, t?))
            }
            Expr::Call(name, args, _) if name == "len" && args.len() == 1 && !self.env.calls.contains_key("len") => {
                let (p, ty) = self.ptr_expr(&args[0])?;
                if !matches!(ty, Ty::List(_)) {
                    return None;
                }
                let d = self.fresh();
                self.emit(Inst::Load(d, p, None, 16, Mem::ListHdr));
                Some((Val::V(d), T::I64))
            }
            Expr::Neg(inner, _) => {
                if let Expr::Int(n) = &**inner {
                    return i64::try_from(-*n).ok().map(|n| (Val::Imm(n), T::I64)); // so that -9223372036854775808 fits
                }
                let (v, t) = self.expr(inner)?;
                if t == T::F64 {
                    let d = self.fresh_t(T::F64);
                    self.emit(Inst::FNeg(d, v));
                    return Some((Val::V(d), T::F64));
                }
                if t != T::I64 {
                    return None;
                }
                let d = self.fresh();
                self.emit(Inst::Neg(d, v));
                Some((Val::V(d), T::I64))
            }
            Expr::Compl(inner, _) => {
                let (v, t) = self.expr(inner)?;
                if t != T::I64 {
                    return None;
                }
                let d = self.fresh();
                self.emit(Inst::Compl(d, v));
                Some((Val::V(d), T::I64))
            }
            Expr::Not(inner, _) => {
                let (v, t) = self.expr(inner)?;
                if t != T::Bool {
                    return None;
                }
                let d = self.fresh();
                self.emit(Inst::NotB(d, v));
                Some((Val::V(d), T::Bool))
            }
            Expr::Logic(..) => {
                let d = self.fresh();
                let (tb, fb, end) = (self.new_block(), self.new_block(), self.new_block());
                self.cond(e, tb, fb)?;
                self.cur = tb;
                self.emit(Inst::Mov(d, Val::Imm(1)));
                self.terminate(Term::Jmp(end));
                self.cur = fb;
                self.emit(Inst::Mov(d, Val::Imm(0)));
                self.terminate(Term::Jmp(end));
                self.cur = end;
                Some((Val::V(d), T::Bool))
            }
            Expr::Bin(op, l, r, _) => {
                let (lv, lt) = self.expr(l)?;
                let (rv, rt) = self.expr(r)?;
                if let Some(cc) = compare(*op) {
                    if lt != rt || (lt == T::Bool && !matches!(cc, Cc::Eq | Cc::Ne)) {
                        return None;
                    }
                    let d = self.fresh();
                    if lt == T::F64 {
                        self.emit(Inst::FCmp(d, cc, lv, rv));
                    } else {
                        self.emit(Inst::Cmp(d, cc, lv, rv));
                    }
                    return Some((Val::V(d), T::Bool));
                }
                if lt == T::F64 && rt == T::F64 {
                    let fop = match op {
                        Op::Add => FOp::Add,
                        Op::Sub => FOp::Sub,
                        Op::Mul => FOp::Mul,
                        Op::TrueDiv => FOp::Div,
                        // the runtime's own routines, called the way the stack machine calls them
                        Op::Pow | Op::Mod => {
                            let d = self.fresh_t(T::F64);
                            let sym = if *op == Op::Pow { "rt_pow" } else { "rt_float_rem" };
                            self.emit(Inst::Call(Some(d), sym.to_string(), vec![lv, rv]));
                            return Some((Val::V(d), T::F64));
                        }
                        _ => return None,
                    };
                    let d = self.fresh_t(T::F64);
                    self.emit(Inst::FBin(d, fop, lv, rv));
                    return Some((Val::V(d), T::F64));
                }
                let bop = match op {
                    Op::Add => BinOp::Add,
                    Op::Sub => BinOp::Sub,
                    Op::Mul => BinOp::Mul,
                    Op::Div => BinOp::Div,
                    Op::Mod => BinOp::Mod,
                    Op::BitAnd => BinOp::And,
                    Op::BitOr => BinOp::Or,
                    Op::BitXor => BinOp::Xor,
                    Op::Shl => BinOp::Shl,
                    Op::Shr => BinOp::Shr,
                    _ => return None,
                };
                if lt != T::I64 || rt != T::I64 {
                    return None;
                }
                let d = self.fresh();
                self.emit(Inst::Bin(d, bop, lv, rv));
                Some((Val::V(d), T::I64))
            }
            Expr::Call(name, args, _) if args.len() == 1 && !self.env.calls.contains_key(name) && is_conversion(name) => {
                let (v, t) = self.expr(&args[0])?;
                if name == "f64" || name == "float" {
                    return match t {
                        T::F64 => Some((v, T::F64)),
                        T::I64 | T::Bool => {
                            let d = self.fresh_t(T::F64);
                            self.emit(Inst::CvtIF(d, v));
                            Some((Val::V(d), T::F64))
                        }
                    };
                }
                // i64(x): a float is converted with saturation by the runtime
                match t {
                    T::I64 | T::Bool => Some((v, T::I64)),
                    T::F64 => {
                        let d = self.fresh();
                        self.emit(Inst::Call(Some(d), "rt_f2i".to_string(), vec![v, Val::Imm(64), Val::Imm(1)]));
                        Some((Val::V(d), T::I64))
                    }
                }
            }
            Expr::Call(name, args, _) => {
                let (v, t) = self.call(name, args)?;
                Some((v?, t?))
            }
            _ => None,
        }
    }

    /// Branch on a bool expression: to `t` when it holds, to `f` when it does not.
    fn cond(&mut self, e: &Expr, t: usize, f: usize) -> Option<()> {
        match e {
            Expr::Bool(b) => {
                self.terminate(Term::Jmp(if *b { t } else { f }));
                Some(())
            }
            Expr::Not(x, _) => self.cond(x, f, t),
            Expr::Logic(true, l, r, _) => {
                let mid = self.new_block();
                self.cond(l, mid, f)?;
                self.cur = mid;
                self.cond(r, t, f)
            }
            Expr::Logic(false, l, r, _) => {
                let mid = self.new_block();
                self.cond(l, t, mid)?;
                self.cur = mid;
                self.cond(r, t, f)
            }
            Expr::Bin(op, l, r, _) if compare(*op).is_some() => {
                let cc = compare(*op)?;
                let (lv, lt) = self.expr(l)?;
                let (rv, rt) = self.expr(r)?;
                if lt != rt || (lt == T::Bool && !matches!(cc, Cc::Eq | Cc::Ne)) {
                    return None;
                }
                if lt == T::F64 {
                    self.terminate(Term::FBr(cc, lv, rv, t, f));
                } else {
                    self.terminate(Term::Br(cc, lv, rv, t, f));
                }
                Some(())
            }
            _ => {
                let (v, ty) = self.expr(e)?;
                if ty != T::Bool {
                    return None;
                }
                self.terminate(Term::Br(Cc::Ne, v, Val::Imm(0), t, f));
                Some(())
            }
        }
    }
}

// ---- the heap part of the subset: borrowed objects, enums and lists of words ---------------------------------
//
// A pointer is a register holding the address of an object the program already owns somewhere else: a
// `ref[T]` / `mut[T]` parameter, a heap-typed top-level variable of `main` (in an outlined loop), or an item
// of a list of objects. Nothing here allocates, frees, moves or drops, so the ownership rules the checker has
// already enforced need no counterpart. The layouts are the runtime's (runtime/core/objects.seto): an object
// has its variant number at +24 and its fields from +32 in words; a list has its length at +16, capacity at +24
// and the address of its words at +40.

impl L<'_> {
    /// A block that stops the program with `msg`.
    fn trap_block(&mut self, msg: &str) -> usize {
        let k = self.msg_index(msg);
        let b = self.new_block();
        self.blocks[b].term = Some(Term::Trap(k));
        b
    }

    fn msg_index(&mut self, msg: &str) -> usize {
        match self.msgs.iter().position(|m| m == msg) {
            Some(k) => k,
            None => {
                self.msgs.push(msg.to_string());
                self.msgs.len() - 1
            }
        }
    }

    /// The byte offset and type of a plain field of a class (not a property).
    fn field_of(&self, ty: &Ty, name: &str) -> Option<(i64, T)> {
        let Ty::Named(cn) = ty else { return None };
        if self.env.world.props.contains(&(cn.clone(), name.to_string())) {
            return None;
        }
        let fields = self.env.world.structs.get(cn)?;
        let i = fields.iter().position(|f| f.0 == name)?;
        Some((32 + 8 * i as i64, to_t(&fields[i].1)?))
    }

    /// An expression whose value is a pointer to a borrowed heap value, and the type it points to.
    fn ptr_expr(&mut self, e: &Expr) -> Option<(Val, Ty)> {
        match e {
            Expr::Var(name, _) => {
                if let Some(ty) = self.ptys.get(name).cloned() {
                    let (v, _) = *self.vars.get(name)?;
                    return Some((Val::V(v), ty));
                }
                if !(self.outlined && self.inl.is_empty()) || self.vars.contains_key(name) {
                    return None;
                }
                let ty = self.env.world.hglobals.get(name)?.clone();
                let v = match self.hg.get(name) {
                    Some(&v) => v,
                    None => {
                        let v = self.fresh_t(T::I64);
                        self.blocks[0].insts.insert(self.entry_loads, Inst::GLoad(v, name.clone()));
                        self.entry_loads += 1;
                        self.hg.insert(name.clone(), v);
                        self.outer_vars.insert(name.clone());
                        v
                    }
                };
                if self.env.world.assigned.contains(name) {
                    self.nonnull.insert(v);
                } else {
                    // not known to be assigned: null, and the program stops the way the stack machine does
                    let trap = self.trap_block(&format!("variable '{name}' used before assignment"));
                    let ok = self.new_block();
                    self.terminate(Term::Br(Cc::Eq, Val::V(v), Val::Imm(0), trap, ok));
                    self.cur = ok;
                }
                Some((Val::V(v), ty))
            }
            Expr::Index(obj, idx, line) => {
                let (p, ty) = self.ptr_expr(obj)?;
                let Ty::List(elem) = &ty else { return None };
                if !matches!(&**elem, Ty::Named(n) if self.env.world.structs.contains_key(n) || self.env.world.enums.contains_key(n)) {
                    return None;
                }
                let (iv, it) = self.expr(idx)?;
                if it != T::I64 {
                    return None;
                }
                let d = self.list_get(p, iv, *line, T::I64);
                self.nonnull.insert(d); // the items of a list of objects are never null
                Some((Val::V(d), (**elem).clone()))
            }
            _ => None,
        }
    }

    /// `list[idx]`: the word, when the index is in range; the runtime handles a negative index and the error.
    fn list_get(&mut self, list: Val, idx: Val, line: usize, t: T) -> V {
        let len = self.fresh();
        self.emit(Inst::Load(len, list, None, 16, Mem::ListHdr));
        let d = self.fresh_t(t);
        let (fast, slow, join) = (self.new_block(), self.new_block(), self.new_block());
        self.terminate(Term::Br(Cc::Ult, idx, Val::V(len), fast, slow));
        self.cur = fast;
        let data = self.fresh();
        self.emit(Inst::Load(data, list, None, 40, Mem::ListHdr));
        self.emit(Inst::Load(d, Val::V(data), Some(idx), 0, Mem::ListData));
        self.terminate(Term::Jmp(join));
        self.cur = slow;
        self.emit(Inst::Call(Some(d), "rt_list_get_slow".to_string(), vec![list, idx, Val::Imm((line % 1_000_000) as i64)]));
        self.terminate(Term::Jmp(join));
        self.cur = join;
        d
    }

    /// `list[idx] = v` for a list of words.
    fn list_set(&mut self, list: Val, idx: Val, v: Val, line: usize) {
        let len = self.fresh();
        self.emit(Inst::Load(len, list, None, 16, Mem::ListHdr));
        let (fast, slow, join) = (self.new_block(), self.new_block(), self.new_block());
        self.terminate(Term::Br(Cc::Ult, idx, Val::V(len), fast, slow));
        self.cur = fast;
        let data = self.fresh();
        self.emit(Inst::Load(data, list, None, 40, Mem::ListHdr));
        self.emit(Inst::Store(Val::V(data), Some(idx), 0, v, Mem::ListData));
        self.terminate(Term::Jmp(join));
        self.cur = slow;
        self.emit(Inst::Call(None, "rt_list_set".to_string(), vec![list, idx, v, Val::Imm((line % 1_000_000) as i64)]));
        self.terminate(Term::Jmp(join));
        self.cur = join;
    }

    /// `list.append(v)` for a list of words: store it after the last item, growing the list first when full.
    fn list_append(&mut self, list: Val, v: Val) {
        let len = self.fresh();
        let cap = self.fresh();
        self.emit(Inst::Load(len, list, None, 16, Mem::ListHdr));
        self.emit(Inst::Load(cap, list, None, 24, Mem::ListHdr));
        let (grow, store) = (self.new_block(), self.new_block());
        self.terminate(Term::Br(Cc::Eq, Val::V(len), Val::V(cap), grow, store));
        self.cur = grow;
        self.emit(Inst::Call(None, "rt_list_grow".to_string(), vec![list]));
        self.terminate(Term::Jmp(store));
        self.cur = store;
        let data = self.fresh();
        self.emit(Inst::Load(data, list, None, 40, Mem::ListHdr));
        self.emit(Inst::Store(Val::V(data), Some(Val::V(len)), 0, v, Mem::ListData));
        let len2 = self.fresh();
        self.emit(Inst::Bin(len2, BinOp::AddW, Val::V(len), Val::Imm(1)));
        self.emit(Inst::Store(list, None, 16, Val::V(len2), Mem::ListHdr));
    }

    /// `recv.name(args)`: `append` on a list of words, or a method of a class or enum called directly.
    fn method_call(&mut self, recv: &Expr, name: &str, args: &[Expr], _line: usize) -> Option<(Option<Val>, Option<T>)> {
        let (p, ty) = self.ptr_expr(recv)?;
        match &ty {
            Ty::List(elem) if name == "append" && args.len() == 1 => {
                let et = to_t(elem)?;
                let (v, t) = self.expr(&args[0])?;
                if t != et {
                    return None;
                }
                self.list_append(p, v);
                Some((None, None))
            }
            Ty::Named(cn) => {
                let key = self.env.world.methods.get(&(cn.clone(), name.to_string()))?.clone();
                self.call_key(&key, Some((p, ty.clone())), args)
            }
            _ => None,
        }
    }

    /// `match` on a borrowed enum value whose arms bind only plain payloads.
    fn match_stmt(&mut self, scrut: &Expr, arms: &[Arm]) -> Option<()> {
        let (p, ty) = self.ptr_expr(scrut)?;
        let Ty::Named(en) = &ty else { return None };
        let variants = self.env.world.enums.get(en)?.clone();
        let tag = self.fresh();
        self.emit(Inst::Load(tag, p, None, 24, Mem::Obj));
        let end = self.new_block();
        // the variants matched by the arms so far: the arm that completes the set needs no test
        let mut seen: std::collections::HashSet<usize> = Default::default();
        for arm in arms {
            let (body, next) = (self.new_block(), self.new_block());
            let mut binds: Vec<(String, T, i64)> = Vec::new();
            match &arm.pat {
                Pattern::Wild => self.terminate(Term::Jmp(body)),
                Pattern::Variant { ty: tn, variant: Some(v), subs } => {
                    if !(tn == en || en.starts_with(&format!("{tn}["))) {
                        return None;
                    }
                    let vi = variants.iter().position(|x| x.0 == *v)?;
                    let payload = &variants[vi].1;
                    if subs.len() != payload.len() {
                        return None;
                    }
                    for (i, sub) in subs.iter().enumerate() {
                        match sub {
                            Pattern::Wild => {}
                            Pattern::Capture(n) => binds.push((n.clone(), to_t(&payload[i])?, 32 + 8 * i as i64)),
                            _ => return None,
                        }
                    }
                    if arm.guard.is_none() {
                        seen.insert(vi);
                    }
                    if arm.guard.is_none() && seen.len() == variants.len() {
                        self.terminate(Term::Jmp(body)); // every other variant went to an earlier arm
                    } else {
                        self.terminate(Term::Br(Cc::Eq, Val::V(tag), Val::Imm(vi as i64), body, next));
                    }
                }
                _ => return None,
            }
            self.cur = body;
            let mut shadowed = Vec::new();
            for (n, t, off) in &binds {
                let d = self.fresh_t(*t);
                self.emit(Inst::Load(d, p, None, *off, Mem::Obj));
                shadowed.push((n.clone(), self.vars.insert(n.clone(), (d, *t)), self.ptys.remove(n)));
            }
            let ok = self.arm_body(arm, next, end);
            for (n, old, oldp) in shadowed.into_iter().rev() {
                match old {
                    Some(o) => self.vars.insert(n.clone(), o),
                    None => self.vars.remove(&n),
                };
                if let Some(p) = oldp {
                    self.ptys.insert(n, p);
                }
            }
            ok?;
            self.cur = next;
        }
        let k = self.msg_index("no match arm matched");
        self.terminate(Term::Trap(k));
        self.cur = end;
        Some(())
    }

    /// The guard and the statements of a chosen arm: a failed guard goes on to `next`, the end of the arm to `end`.
    fn arm_body(&mut self, arm: &Arm, next: usize, end: usize) -> Option<()> {
        if let Some(g) = &arm.guard {
            let pass = self.new_block();
            self.cond(g, pass, next)?;
            self.cur = pass;
        }
        self.stmts(&arm.body)?;
        self.terminate(Term::Jmp(end));
        Some(())
    }
}

/// Does the block assign to `name` (at any depth, in the statements the subset has)?
fn assigns(body: &[Stmt], name: &str) -> bool {
    body.iter().any(|s| match s {
        Stmt::Assign(n, ..) | Stmt::AnnAssign(n, ..) => n == name,
        Stmt::If(_, a, b, _) => assigns(a, name) || assigns(b, name),
        Stmt::While(_, b, _) => assigns(b, name),
        Stmt::ForRange(n, _, _, _, b, _) => n == name || assigns(b, name),
        _ => false,
    })
}

/// The built-in conversions the IR knows: `f64`/`float`, and `i64`/`int` (the 64-bit integer type).
fn is_conversion(name: &str) -> bool {
    matches!(name, "f64" | "float") || crate::parser::IntTy::from_name(name) == Some(IntTy::I64)
}

fn compare(op: Op) -> Option<Cc> {
    Some(match op {
        Op::Eq => Cc::Eq,
        Op::Ne => Cc::Ne,
        Op::Lt => Cc::Lt,
        Op::Gt => Cc::Gt,
        Op::Le => Cc::Le,
        Op::Ge => Cc::Ge,
        _ => return None,
    })
}
