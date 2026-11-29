//! Loop versioning: the checks of a counted loop, proved once when the loop is entered.
//!
//! `for k in range(n): s += a[i*n + k] * b[k*n + j]` checks, on every iteration, that each index is inside its
//! list, and that each piece of index arithmetic did not overflow. When the index of an access is an *affine*
//! function of the loop counter (`base + step * t` on iteration `t`, where `base` and `step` are polynomials of
//! values that do not change in the loop), its smallest and largest values are the ones of the first and the last
//! iteration, so the whole loop is in range if those two are. The pass makes two copies of the loop:
//!
//! ```text
//! preheader -> guard -> fast loop  (no bounds checks; the index arithmetic cannot overflow, so it wraps)
//!                  \--> the original loop (when any condition of the guard does not hold)
//! ```
//!
//! The guard checks that every value the index expressions are built from lies in `-2^29 .. 2^29` (so every
//! polynomial of them of degree two is far below `2^62` and is computed exactly with wrapping instructions), that
//! the loop runs at least once, and that the first and the last index of every access are inside the list. Whenever
//! the guard fails the original loop runs, which traps (or normalizes a negative index) exactly as before, so the
//! program's behaviour does not change: only the work done on the way to the same answer.
//!
//! Only the arithmetic whose value is an affine function proved bounded by the guard loses its overflow check;
//! checks on everything else (the products and sums of list items, say) stay.
//!
//! The shape handled: a rotated innermost loop whose blocks are a chain (a "spine") ending in the latch
//! `Br(Ge, k, N, exit, header)`, where `k` is stepped by `k = k + 1` once per iteration and `N` does not change in
//! the loop; the only other blocks are the slow paths of bounds checks (`Br(Ult, idx, len, fast, slow)`).
#![allow(clippy::needless_range_loop)]

use super::alloc::{def, succs};
use super::range::{dominators, find_loops};
use super::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Every value an index expression is built from must satisfy `|x| < VAR_BOUND` for the guard to pass.
const VAR_BOUND: i128 = 1 << 29;
/// Every checked value must be provably below this in magnitude, so that nothing wraps.
const LIMIT: i128 = 1 << 62;

type Mono = Vec<V>;

/// A polynomial in virtual registers with integer coefficients: the values an index is made of.
#[derive(Clone, Debug, PartialEq, Default)]
struct Poly(BTreeMap<Mono, i128>);

impl Poly {
    fn konst(c: i128) -> Poly {
        let mut m = BTreeMap::new();
        if c != 0 {
            m.insert(vec![], c);
        }
        Poly(m)
    }
    fn var(v: V) -> Poly {
        Poly(BTreeMap::from([(vec![v], 1)]))
    }
    fn add(&self, o: &Poly) -> Poly {
        let mut m = self.0.clone();
        for (k, c) in &o.0 {
            let e = m.entry(k.clone()).or_insert(0);
            *e += c;
            if *e == 0 {
                m.remove(k);
            }
        }
        Poly(m)
    }
    fn neg(&self) -> Poly {
        Poly(self.0.iter().map(|(k, c)| (k.clone(), -c)).collect())
    }
    fn sub(&self, o: &Poly) -> Poly {
        self.add(&o.neg())
    }
    fn mul(&self, o: &Poly) -> Poly {
        let mut m: BTreeMap<Mono, i128> = BTreeMap::new();
        for (k1, c1) in &self.0 {
            for (k2, c2) in &o.0 {
                let mut k = k1.clone();
                k.extend(k2);
                k.sort_unstable();
                *m.entry(k).or_insert(0) += c1 * c2;
            }
        }
        m.retain(|_, c| *c != 0);
        Poly(m)
    }
    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }
    fn vars(&self, out: &mut HashSet<V>) {
        for k in self.0.keys() {
            out.extend(k.iter().copied());
        }
    }
    /// An upper bound of the magnitude when every variable is below `VAR_BOUND`; `None` when it reaches `LIMIT`.
    fn bound(&self) -> Option<i128> {
        let mut total: i128 = 0;
        for (k, c) in &self.0 {
            let mut b = c.abs();
            for _ in k {
                b = b.checked_mul(VAR_BOUND)?;
                if b > LIMIT {
                    return None;
                }
            }
            total = total.checked_add(b)?;
            if total > LIMIT {
                return None;
            }
        }
        Some(total)
    }
}

/// The value a register has on iteration `t` (the first is 0) at some point of the loop body: `base + step * t`.
#[derive(Clone, Debug, PartialEq)]
struct Aff {
    base: Poly,
    step: Poly,
}

struct Shape {
    pre: usize,
    spine: Vec<usize>,
    slow: Vec<usize>,
    exit: usize,
    k: V,
    n: Val,
}

pub fn run(f: &mut IrFunc) -> bool {
    let mut changed = false;
    let mut skip: HashSet<usize> = HashSet::new();
    for _ in 0..8 {
        let dom = dominators(f);
        let loops = find_loops(f, &dom);
        let mut done = false;
        for l in &loops {
            if l.header == 0 || skip.contains(&l.header) {
                continue;
            }
            // innermost: no other loop header inside
            if loops.iter().any(|m| m.header != l.header && l.body[m.header]) {
                continue;
            }
            skip.insert(l.header);
            let before = f.blocks.len();
            if version_loop(f, l.header, &l.body, &l.latches) {
                // the clone is a loop too; both copies are done
                for b in before..f.blocks.len() {
                    skip.insert(b);
                }
                done = true;
                changed = true;
                break;
            }
        }
        if !done {
            break;
        }
    }
    changed
}

/// The chain of blocks of the loop and its bounds-check slow paths, or `None` when the loop has another shape.
fn shape(f: &IrFunc, header: usize, body: &[bool], latches: &[usize]) -> Option<Shape> {
    let n = f.blocks.len();
    if latches.len() != 1 {
        return None;
    }
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    let outside: Vec<usize> = preds[header].iter().copied().filter(|&p| !body[p]).collect();
    if outside.len() != 1 {
        return None;
    }
    let pre = outside[0];
    let mut spine: Vec<usize> = Vec::new();
    let mut slow: Vec<usize> = Vec::new();
    let mut cur = header;
    let (exit, k, nval) = loop {
        if spine.contains(&cur) {
            return None;
        }
        spine.push(cur);
        match &f.blocks[cur].term {
            Term::Jmp(x) if body[*x] && *x != header => cur = *x,
            Term::Br(Cc::Ult, _, _, fast, s) if body[*fast] && body[*s] && *fast != header && *s != header => {
                // the slow path: a block that falls through to the join after the access
                if !matches!(f.blocks[*s].term, Term::Jmp(j) if body[j]) {
                    return None;
                }
                slow.push(*s);
                cur = *fast;
            }
            Term::Br(cc, Val::V(k), nv, t, e) => {
                let (exit, cont) = match cc {
                    Cc::Ge => (*t, *e),
                    Cc::Lt => (*e, *t),
                    _ => return None,
                };
                if cont != header || body[exit] || cur != latches[0] {
                    return None;
                }
                break (exit, *k, *nv);
            }
            _ => return None,
        }
    };
    // the blocks are exactly the spine and the slow paths
    let count = body.iter().filter(|&&x| x).count();
    let mut all: HashSet<usize> = spine.iter().copied().collect();
    for s in &slow {
        if !all.insert(*s) {
            return None;
        }
    }
    if all.len() != count || spine.iter().chain(&slow).any(|&b| !body[b]) {
        return None;
    }
    Some(Shape { pre, spine, slow, exit, k, n: nval })
}

fn version_loop(f: &mut IrFunc, header: usize, body: &[bool], latches: &[usize]) -> bool {
    let Some(sh) = shape(f, header, body, latches) else { return false };
    let k = sh.k;
    if f.vt[k] != T::I64 {
        return false;
    }
    // registers defined in the loop, and how often
    let mut ndefs: HashMap<V, usize> = HashMap::new();
    for (b, &inb) in body.iter().enumerate() {
        if inb {
            for i in &f.blocks[b].insts {
                if let Some(d) = def(i) {
                    *ndefs.entry(d).or_insert(0) += 1;
                }
            }
        }
    }
    // the counter: defined once, by `k = k + 1`
    if ndefs.get(&k) != Some(&1) {
        return false;
    }
    if let Val::V(nv) = sh.n {
        if ndefs.contains_key(&nv) || f.vt[nv] != T::I64 {
            return false;
        }
    }
    // values the preheader sets to constants (the counter's first value, usually)
    let mut consts: HashMap<V, i64> = HashMap::new();
    for i in &f.blocks[sh.pre].insts {
        match i {
            Inst::Mov(d, Val::Imm(c)) => {
                consts.insert(*d, *c);
            }
            other => {
                if let Some(d) = def(other) {
                    consts.remove(&d);
                }
            }
        }
    }
    let inv = |v: V| -> Poly {
        match consts.get(&v) {
            Some(&c) => Poly::konst(c as i128),
            None => Poly::var(v),
        }
    };
    let val_poly = |x: &Val, env: &HashMap<V, Aff>| -> Option<Aff> {
        match x {
            Val::Imm(c) => Some(Aff { base: Poly::konst(*c as i128), step: Poly::default() }),
            Val::V(v) if ndefs.contains_key(v) => env.get(v).cloned(),
            Val::V(v) => (f.vt[*v] == T::I64).then(|| Aff { base: inv(*v), step: Poly::default() }),
        }
    };
    // the number of iterations minus one, and the poly of `k` on entry: the first and the last value of an affine
    // register are `base` and `base + step * (N - 1 - K0)`
    let n_poly = match sh.n {
        Val::Imm(c) => Poly::konst(c as i128),
        Val::V(v) => inv(v),
    };
    let k0 = inv(k);
    let last_t = n_poly.sub(&k0).sub(&Poly::konst(1));

    // evaluate the spine in order
    let mut env: HashMap<V, Aff> = HashMap::new();
    env.insert(k, Aff { base: k0.clone(), step: Poly::konst(1) });
    let mut inc_seen = false;
    // registers read before the loop body defines them (they carry a value from the previous iteration)
    let mut defined: HashSet<V> = HashSet::new();
    let mut early: HashSet<V> = HashSet::new();
    let mut note_uses = |us: Vec<V>, defined: &HashSet<V>| {
        for u in us {
            if ndefs.contains_key(&u) && u != k && !defined.contains(&u) {
                early.insert(u);
            }
        }
    };
    for &b in &sh.spine {
        for i in &f.blocks[b].insts {
            note_uses(super::alloc::uses(i), &defined);
            if let Some(d) = def(i) {
                defined.insert(d);
            }
            let Some(d) = def(i) else { continue };
            if d == k {
                // the one definition of the counter must be `k = k + 1`
                match i {
                    Inst::Bin(_, BinOp::AddW, Val::V(a), Val::Imm(1)) if *a == k && !inc_seen => {
                        inc_seen = true;
                        let cur = env[&k].clone();
                        env.insert(k, Aff { base: cur.base.add(&Poly::konst(1)), step: cur.step });
                    }
                    _ => return false,
                }
                continue;
            }
            env.remove(&d);
            if ndefs[&d] != 1 || f.vt[d] != T::I64 {
                continue;
            }
            let a = match i {
                Inst::Mov(_, x) => val_poly(x, &env),
                Inst::Bin(_, op @ (BinOp::Add | BinOp::AddW | BinOp::Sub | BinOp::SubW | BinOp::Mul | BinOp::MulW), x, y) => match (val_poly(x, &env), val_poly(y, &env)) {
                    (Some(p), Some(q)) => match op {
                        BinOp::Add | BinOp::AddW => Some(Aff { base: p.base.add(&q.base), step: p.step.add(&q.step) }),
                        BinOp::Sub | BinOp::SubW => Some(Aff { base: p.base.sub(&q.base), step: p.step.sub(&q.step) }),
                        _ => {
                            // affine * invariant only
                            if q.step.is_zero() {
                                Some(Aff { base: p.base.mul(&q.base), step: p.step.mul(&q.base) })
                            } else if p.step.is_zero() {
                                Some(Aff { base: p.base.mul(&q.base), step: q.step.mul(&p.base) })
                            } else {
                                None
                            }
                        }
                    },
                    _ => None,
                },
                _ => None,
            };
            if let Some(a) = a {
                env.insert(d, a);
            }
        }
        note_uses(super::alloc::term_uses(&f.blocks[b].term), &defined);
        if let Term::Br(Cc::Ult, _, _, _, s) = &f.blocks[b].term {
            for i in &f.blocks[*s].insts {
                note_uses(super::alloc::uses(i), &defined);
            }
        }
    }
    if !inc_seen {
        return false;
    }

    // the checks to remove, and the arithmetic that can no longer overflow
    struct Check {
        spine_pos: usize,
        first: Poly,
        last: Poly,
        len: Val,
    }
    let mut checks: Vec<Check> = Vec::new();
    let mut vars: HashSet<V> = HashSet::new();
    let mut safe: HashSet<V> = HashSet::new();
    let ok_poly = |a: &Aff| -> Option<(Poly, Poly)> {
        let last = a.base.add(&a.step.mul(&last_t));
        (a.base.bound().is_some() && last.bound().is_some()).then(|| (a.base.clone(), last))
    };
    for (pos, &b) in sh.spine.iter().enumerate() {
        if let Term::Br(Cc::Ult, Val::V(idx), len, _, _) = &f.blocks[b].term {
            let len_ok = match len {
                Val::Imm(c) => *c >= 0,
                Val::V(v) => !ndefs.contains_key(v),
            };
            if let (Some(a), true) = (env.get(idx), len_ok) {
                if let Some((first, last)) = ok_poly(a) {
                    first.vars(&mut vars);
                    last.vars(&mut vars);
                    checks.push(Check { spine_pos: pos, first, last, len: *len });
                }
            }
        }
        for i in &f.blocks[b].insts {
            if let Inst::Bin(d, BinOp::Add | BinOp::Sub | BinOp::Mul, ..) = i {
                if let Some(a) = env.get(d) {
                    if let Some((first, last)) = ok_poly(a) {
                        first.vars(&mut vars);
                        last.vars(&mut vars);
                        safe.insert(*d);
                    }
                }
            }
        }
    }
    if checks.is_empty() {
        return false;
    }
    // Registers that are affine in the counter and defined once: they need no instruction in the fast loop. The guard
    // gives each its first value, and one `d = d + step` at the end of every iteration (placed after the last read)
    // keeps it current. A register the code after the loop reads, and that changes, would be one step ahead on the way
    // out, so it keeps its instruction; so does one that is read before its definition.
    let live = super::alloc::liveness(f);
    let live_exit = &live.live_in[sh.exit];
    let mut cand: Vec<V> = Vec::new();
    for &b in &sh.spine {
        for i in &f.blocks[b].insts {
            if let Inst::Mov(d, _) | Inst::Bin(d, BinOp::Add | BinOp::AddW | BinOp::Sub | BinOp::SubW | BinOp::Mul | BinOp::MulW, ..) = i {
                if *d == k || early.contains(d) || cand.contains(d) {
                    continue;
                }
                if let Some(a) = env.get(d) {
                    if ok_poly(a).is_some() && !(live_exit[*d] && !a.step.is_zero()) {
                        a.base.vars(&mut vars);
                        a.step.vars(&mut vars);
                        cand.push(*d);
                    }
                }
            }
        }
    }
    // the guard needs the limits on the loop's own bounds as well
    n_poly.vars(&mut vars);
    k0.vars(&mut vars);

    // ---- the fast copy ------------------------------------------------------------------------------------
    let all: Vec<usize> = sh.spine.iter().chain(&sh.slow).copied().collect();
    let base = f.blocks.len();
    let map: HashMap<usize, usize> = all.iter().enumerate().map(|(i, &b)| (b, base + i)).collect();
    let remap = |t: usize| map.get(&t).copied().unwrap_or(t);
    let mut clones: Vec<Block> = Vec::new();
    for &b in &all {
        let mut blk = f.blocks[b].clone();
        match &mut blk.term {
            Term::Jmp(t) => *t = remap(*t),
            Term::Br(_, _, _, a, c) | Term::FBr(_, _, _, a, c) => {
                *a = remap(*a);
                *c = remap(*c);
            }
            Term::Ret(_) | Term::Trap(_) => {}
        }
        for i in &mut blk.insts {
            if let Inst::Bin(d, op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), ..) = i {
                if safe.contains(d) {
                    *op = match *op {
                        BinOp::Add => BinOp::AddW,
                        BinOp::Sub => BinOp::SubW,
                        _ => BinOp::MulW,
                    };
                }
            }
        }
        clones.push(blk);
    }
    for c in &checks {
        let b = sh.spine[c.spine_pos];
        let Term::Br(_, _, _, fast, _) = f.blocks[b].term else { return false };
        clones[map[&b] - base].term = Term::Jmp(remap(fast));
    }
    // the definitions the guard takes over
    for blk in &mut clones {
        blk.insts.retain(|i| def(i).is_none_or(|d| !cand.contains(&d)));
    }
    // which of them something still reads (or the code after the loop does)
    let mut used: HashSet<V> = HashSet::new();
    for blk in &clones {
        for i in &blk.insts {
            used.extend(super::alloc::uses(i));
        }
        used.extend(super::alloc::term_uses(&blk.term));
    }
    let mat: Vec<V> = {
        let mut m: Vec<V> = cand.iter().copied().filter(|d| used.contains(d) || live_exit[*d]).collect();
        m.sort_unstable();
        m
    };
    // Registers that live and die inside one iteration (an item loaded from a list, a product) get names of their own in
    // the fast copy. In the original loop the same register is also written by the slow path of its load, and a register
    // with two definitions cannot be fused into the instruction that reads it.
    let mut rename: HashMap<V, V> = HashMap::new();
    for blk in &clones {
        for i in &blk.insts {
            if let Some(d) = def(i) {
                let carried = early.contains(&d) || live_exit[d] || d == k || cand.contains(&d) || mat.contains(&d) || d < f.nparams;
                if !carried && !rename.contains_key(&d) {
                    let fresh = f.nvregs;
                    f.nvregs += 1;
                    let t = f.vt[d];
                    f.vt.push(t);
                    rename.insert(d, fresh);
                }
            }
        }
    }
    let sub = |v: &mut V| {
        if let Some(&n) = rename.get(v) {
            *v = n;
        }
    };
    let sub_val = |x: &mut Val| {
        if let Val::V(v) = x {
            sub(v);
        }
    };
    for blk in &mut clones {
        for i in &mut blk.insts {
            super::alloc::map_uses(i, &mut |v| sub(v));
            super::alloc::map_def(i, &mut |v| sub(v));
        }
        match &mut blk.term {
            Term::Br(_, a, b, ..) | Term::FBr(_, a, b, ..) => {
                sub_val(a);
                sub_val(b);
            }
            Term::Ret(v) => sub_val(v),
            Term::Jmp(_) | Term::Trap(_) => {}
        }
    }
    f.blocks.extend(clones);

    // ---- the guard ----------------------------------------------------------------------------------------
    let fast_header = map[&header];
    let g0 = f.blocks.len();
    f.blocks.push(Block { insts: vec![], term: Term::Trap(0) });
    let mut g = Guard { f, cur: g0, slow: header };
    let mut sorted: Vec<V> = vars.iter().copied().filter(|v| !consts.contains_key(v)).collect();
    sorted.sort_unstable();
    for v in sorted {
        let t = g.fresh();
        g.emit(Inst::Bin(t, BinOp::AddW, Val::V(v), Val::Imm(VAR_BOUND as i64)));
        g.check(Cc::Ult, Val::V(t), Val::Imm((2 * VAR_BOUND) as i64));
    }
    let first_k = match consts.get(&k) {
        Some(&c) => Val::Imm(c),
        None => Val::V(k),
    };
    g.check(Cc::Lt, first_k, sh.n);
    let mut done: Vec<(Poly, Poly, Val)> = Vec::new();
    for c in &checks {
        if done.iter().any(|(a, b, l)| *a == c.first && *b == c.last && *l == c.len) {
            continue;
        }
        done.push((c.first.clone(), c.last.clone(), c.len));
        let first = g.poly(&c.first);
        let last = g.poly(&c.last);
        g.check(Cc::Ge, first, Val::Imm(0));
        g.check(Cc::Lt, first, c.len);
        g.check(Cc::Ge, last, Val::Imm(0));
        g.check(Cc::Lt, last, c.len);
    }
    // the registers the fast loop no longer computes
    let mut updates: Vec<(V, Val)> = Vec::new();
    for &d in &mat {
        let a = &env[&d];
        let init = g.poly(&a.base);
        g.emit(Inst::Mov(d, init));
        if !a.step.is_zero() {
            let st = g.poly(&a.step);
            updates.push((d, st));
        }
    }
    let latch_clone = map[sh.spine.last().expect("a loop has a latch")];
    for (d, st) in updates {
        g.f.blocks[latch_clone].insts.push(Inst::Bin(d, BinOp::AddW, Val::V(d), st));
    }
    let end = g.cur;
    g.f.blocks[end].term = Term::Jmp(fast_header);
    // the preheader enters the guard instead of the loop
    let pre = sh.pre;
    retarget(&mut f.blocks[pre].term, header, g0);
    let _ = sh.exit;
    true
}

struct Guard<'a> {
    f: &'a mut IrFunc,
    cur: usize,
    /// Where the guard goes when a condition fails: the original loop.
    slow: usize,
}

impl Guard<'_> {
    fn fresh(&mut self) -> V {
        let v = self.f.nvregs;
        self.f.nvregs += 1;
        self.f.vt.push(T::I64);
        v
    }
    fn emit(&mut self, i: Inst) {
        self.f.blocks[self.cur].insts.push(i);
    }
    /// Continue when `a cc b` holds; otherwise run the original loop.
    fn check(&mut self, cc: Cc, a: Val, b: Val) {
        // the emitter wants a register on the left
        let (cc, a, b) = match (a, b) {
            (Val::Imm(_), Val::Imm(_)) => {
                let t = self.fresh();
                self.emit(Inst::Mov(t, a));
                (cc, Val::V(t), b)
            }
            (Val::Imm(_), Val::V(_)) => (cc.mirror(), b, a),
            _ => (cc, a, b),
        };
        let next = self.f.blocks.len();
        self.f.blocks.push(Block { insts: vec![], term: Term::Trap(0) });
        self.f.blocks[self.cur].term = Term::Br(cc, a, b, next, self.slow);
        self.cur = next;
    }
    /// The value of a polynomial, computed with wrapping instructions (the guard has proved nothing wraps).
    fn poly(&mut self, p: &Poly) -> Val {
        let mut acc: Option<Val> = None;
        for (mono, coef) in &p.0 {
            let mut t = match mono.split_first() {
                None => Val::Imm(*coef as i64),
                Some((v, rest)) => {
                    let mut t = Val::V(*v);
                    for w in rest {
                        let d = self.fresh();
                        self.emit(Inst::Bin(d, BinOp::MulW, t, Val::V(*w)));
                        t = Val::V(d);
                    }
                    if *coef != 1 {
                        let d = self.fresh();
                        self.emit(Inst::Bin(d, BinOp::MulW, t, Val::Imm(*coef as i64)));
                        t = Val::V(d);
                    }
                    t
                }
            };
            if let Some(a) = acc {
                let d = self.fresh();
                self.emit(Inst::Bin(d, BinOp::AddW, a, t));
                t = Val::V(d);
            }
            acc = Some(t);
        }
        acc.unwrap_or(Val::Imm(0))
    }
}

fn retarget(t: &mut Term, from: usize, to: usize) {
    match t {
        Term::Jmp(b) => {
            if *b == from {
                *b = to;
            }
        }
        Term::Br(_, _, _, a, c) | Term::FBr(_, _, _, a, c) => {
            if *a == from {
                *a = to;
            }
            if *c == from {
                *c = to;
            }
        }
        Term::Ret(_) | Term::Trap(_) => {}
    }
}
