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
    /// (continue target, break target) of the enclosing loops.
    loops: Vec<(usize, usize)>,
    ret: T,
}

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
    let mut l = L { env, blocks: Vec::new(), cur: 0, vars: HashMap::new(), nv: f.params.len(), loops: Vec::new(), ret };
    l.new_block();
    for (i, (name, ty)) in f.params.iter().enumerate() {
        l.vars.insert(name.clone(), (i, to_t(ty)?));
    }
    l.stmts(&f.body)?;
    let blocks = l
        .blocks
        .into_iter()
        .map(|b| Block { insts: b.insts, term: b.term.unwrap_or(Term::Ret(Val::Imm(0))) }) // only unreachable blocks end without one
        .collect();
    Some(IrFunc { sym: env.sym.to_string(), nparams: f.params.len(), blocks, nvregs: l.nv, checked: env.checked })
}

impl L<'_> {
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

    fn stmts(&mut self, body: &[Stmt]) -> Option<()> {
        for s in body {
            self.stmt(s)?;
        }
        Some(())
    }

    fn assign(&mut self, name: &str, val: Val, t: T) -> Option<()> {
        let v = match self.vars.get(name) {
            Some(&(v, vt)) => {
                if vt != t {
                    return None;
                }
                v
            }
            None => {
                let v = self.fresh();
                self.vars.insert(name.to_string(), (v, t));
                v
            }
        };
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
                self.assign(name, Val::V(ctr), T::I64)?;
                self.loops.push((cont, end));
                self.stmts(body)?;
                self.loops.pop();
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
                let (v, t) = self.expr(e)?;
                if t != self.ret {
                    return None;
                }
                self.terminate(Term::Ret(v));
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
        let dst = sig.ret.map(|_| self.fresh());
        self.emit(Inst::Call(dst, sig.sym.clone(), vals));
        Some((dst.map(Val::V), sig.ret))
    }

    fn expr(&mut self, e: &Expr) -> Option<(Val, T)> {
        match e {
            Expr::Int(n) => i64::try_from(*n).ok().map(|n| (Val::Imm(n), T::I64)),
            Expr::Bool(b) => Some((Val::Imm(*b as i64), T::Bool)),
            Expr::Var(name, _) => {
                let &(v, t) = self.vars.get(name)?;
                Some((Val::V(v), t))
            }
            Expr::Neg(inner, _) => {
                if let Expr::Int(n) = &**inner {
                    return i64::try_from(-*n).ok().map(|n| (Val::Imm(n), T::I64)); // so that -9223372036854775808 fits
                }
                let (v, t) = self.expr(inner)?;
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
                    self.emit(Inst::Cmp(d, cc, lv, rv));
                    return Some((Val::V(d), T::Bool));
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
                self.terminate(Term::Br(cc, lv, rv, t, f));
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
