//! AST to IR. Returns `None` for anything outside the subset (see `ir/mod.rs`).
//!
//! The semantics follow the stack-machine code generator exactly: operands are evaluated left to
//! right, `for v in range(a, b, step)` evaluates `a` then `b` once and copies the counter into `v`
//! on every iteration (the counter itself is advanced with a wrapping add), `and`/`or` short-circuit
//! and produce 0 or 1, and a `for`/`while` loop variable keeps its value after the loop only in the
//! sense that nothing can observe it (the checker already scoped it).

use super::*;
use crate::parser::{Expr, Func, Op, Stmt};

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
}

/// An inlined callee may add this many instructions (a self-call unrolled once may add more).
const INLINE_MAX: usize = 40;
const INLINE_SELF_MAX: usize = 160;
/// How many times the function being compiled is unrolled into itself (a recursive call becomes the body).
const INLINE_SELF_LEVELS: usize = 2;
const INLINE_TOTAL: usize = 400;
const INLINE_DEPTH: usize = 4;

pub fn lower(f: &Func, env: &Env) -> Option<IrFunc> {
    if !f.decorators.is_empty()
        || !f.generics.is_empty()
        || !f.method_generics.is_empty()
        || !f.bounds.is_empty()
        || f.defaults.iter().any(|d| d.is_some())
        || f.params.len() > 6
        || f.name.contains('.')
        || f.name.contains('[')
    {
        return None;
    }
    let ret = to_t(f.ret.as_ref()?)?;
    let mut l = L { env, blocks: Vec::new(), cur: 0, vars: HashMap::new(), nv: f.params.len(), vt: Vec::new(), loops: Vec::new(), ret, top: f.name.clone(), inl: Vec::new(), grown: 0, outer_vars: Default::default(), written: Default::default(), entry_loads: 0, outlined: false };
    l.new_block();
    for (i, (name, ty)) in f.params.iter().enumerate() {
        let t = to_t(ty)?;
        l.vt.push(t);
        l.vars.insert(name.clone(), (i, t));
    }
    l.stmts(&f.body)?;
    let blocks = l
        .blocks
        .into_iter()
        .map(|b| Block { insts: b.insts, term: b.term.unwrap_or(Term::Ret(Val::Imm(0))) }) // only unreachable blocks end without one
        .collect();
    l.vt.resize(l.nv, T::I64);
    Some(IrFunc { sym: env.sym.to_string(), nparams: f.params.len(), blocks, nvregs: l.nv, vt: l.vt, wrap: None, checked: env.checked })
}

/// A top-level loop of `main` as a function with no parameters (see `compile_loop`).
pub fn lower_loop(s: &Stmt, env: &Env) -> Option<(IrFunc, Vec<String>)> {
    if !matches!(s, Stmt::While(..) | Stmt::ForRange(..)) {
        return None;
    }
    let mut l = L {
        env,
        blocks: Vec::new(),
        cur: 0,
        vars: HashMap::new(),
        nv: 0,
        vt: Vec::new(),
        loops: Vec::new(),
        ret: T::I64,
        top: String::new(),
        inl: Vec::new(),
        grown: 0,
        outer_vars: Default::default(),
        written: Default::default(),
        entry_loads: 0,
        outlined: true,
    };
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
    Some((IrFunc { sym: env.sym.to_string(), nparams: 0, blocks, nvregs: l.nv, vt: l.vt, wrap: None, checked: env.checked }, touched))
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

    fn assign(&mut self, name: &str, val: Val, t: T) -> Option<()> {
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
            Stmt::Return(Some(e), _) => {
                if self.outlined && self.inl.is_empty() {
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
                    self.terminate(Term::Ret(v));
                }
                self.kill();
                Some(())
            }
            Stmt::Expr(Expr::Call(name, args, _)) => {
                self.call(name, args)?;
                Some(())
            }
            _ => None,
        }
    }

    /// A call of a function of the subset; the value (if it has one) is a fresh register.
    fn call(&mut self, name: &str, args: &[Expr]) -> Option<(Option<Val>, Option<T>)> {
        let sig = self.env.calls.get(name)?.clone();
        if args.len() != sig.params.len() {
            return None;
        }
        let mut vals = Vec::new();
        for (a, want) in args.iter().zip(&sig.params) {
            let (v, t) = self.expr(a)?;
            if t != *want {
                return None;
            }
            vals.push(v);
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
        let ret = sig.ret?;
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
        let snapshot = (self.blocks.iter().map(|b| (b.insts.len(), b.term.clone())).collect::<Vec<_>>(), self.vars.clone(), self.loops.clone(), self.ret);
        let size_before: usize = self.blocks.iter().map(|b| b.insts.len() + 1).sum();
        let result = self.fresh_t(ret);
        let join = self.new_block();
        let mut vars = HashMap::new();
        for ((pname, pty), v) in body.params.iter().zip(vals) {
            let t = to_t(pty)?;
            let pv = self.fresh_t(t);
            self.emit(Inst::Mov(pv, *v));
            vars.insert(pname.clone(), (pv, t));
        }
        let old_vars = std::mem::replace(&mut self.vars, vars);
        let old_loops = std::mem::take(&mut self.loops);
        let old_ret = std::mem::replace(&mut self.ret, ret);
        self.inl.push((name.to_string(), result, join));
        let ok = self.stmts(&body.body).is_some();
        self.inl.pop();
        self.vars = old_vars;
        self.loops = old_loops;
        self.ret = old_ret;
        let size_after: usize = self.blocks.iter().map(|b| b.insts.len() + 1).sum();
        if ok && size_after - size_before <= limit {
            self.grown += size_after - size_before;
            self.terminate(Term::Jmp(join)); // falling off the end cannot happen in a checked function; harmless
            self.cur = join;
            return Some((Some(Val::V(result)), Some(ret)));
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
        None
    }

    fn expr(&mut self, e: &Expr) -> Option<(Val, T)> {
        match e {
            Expr::Int(n) => i64::try_from(*n).ok().map(|n| (Val::Imm(n), T::I64)),
            Expr::Bool(b) => Some((Val::Imm(*b as i64), T::Bool)),
            Expr::Float(x) => Some((Val::Imm(x.to_bits() as i64), T::F64)),
            Expr::Var(name, _) => {
                let (v, t) = self.lookup(name)?;
                Some((Val::V(v), t))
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
