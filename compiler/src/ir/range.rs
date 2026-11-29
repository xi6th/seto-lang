//! Value-range analysis. Computes, for every integer register at every point, an interval that
//! contains each value it can have there, and uses the intervals to prove that checked operations
//! cannot trap and that comparisons are decided:
//!
//! * `+ - *` and unary `-` that cannot overflow become their wrapping forms (`AddW`, `SubW`, `MulW`),
//!   which cost nothing and which the dead-code pass may remove;
//! * a comparison or branch whose outcome the intervals decide becomes a constant;
//! * a `//` or `%` of a value known to be non-negative by a positive constant becomes `UDiv` / `UMod`,
//!   which the emitter turns into a shorter multiply-and-shift sequence.
//!
//! The analysis is a forward dataflow over the CFG with widening after a few visits to a block and then
//! narrowing passes. A branch refines the intervals on its two edges (`i < 5000` bounds `i` in the
//! body). The IR is not in SSA form, so the state is one interval per register per block entry.
//!
//! Widening alone loses the bound of an accumulator (`total += x` in a loop reaches `+inf`). A second
//! step recovers it: a register whose every definition is either "set to a value of known range" or
//! "add a value of known range to itself" cannot exceed its initial range plus (the number of times
//! each addition runs) times (the largest addend), and the number of times a block runs is bounded by
//! the product of the trip counts of the loops around it, where a loop with a counter that only
//! ever increases by a constant (and whose counter range is known) runs at most
//! `(hi - lo) / step + 1` times per entry. The bound is a fact about every execution, so it is used
//! to clamp the registers in a second run of the analysis.

use super::alloc::{def, succs};
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Iv {
    pub lo: i64,
    pub hi: i64,
}

pub const TOP: Iv = Iv { lo: i64::MIN, hi: i64::MAX };

impl Iv {
    pub fn one(c: i64) -> Iv {
        Iv { lo: c, hi: c }
    }
    fn hull(self, o: Iv) -> Iv {
        Iv { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) }
    }
    fn meet(self, o: Iv) -> Option<Iv> {
        let r = Iv { lo: self.lo.max(o.lo), hi: self.hi.min(o.hi) };
        (r.lo <= r.hi).then_some(r)
    }
    pub fn nonneg(self) -> bool {
        self.lo >= 0
    }
}

type St = Vec<Iv>;

fn val(st: &St, v: Val) -> Iv {
    match v {
        Val::Imm(c) => Iv::one(c),
        Val::V(x) => st[x],
    }
}

/// The interval of an exact result `[lo, hi]` computed in 128 bits, for an operation that traps when
/// the result is out of range (so the part outside can never be observed).
fn trapping(lo: i128, hi: i128) -> Iv {
    Iv { lo: lo.max(i64::MIN as i128) as i64, hi: hi.min(i64::MAX as i128) as i64 }
}

/// The interval of an exact result of an operation that wraps: when it does not fit it could be anything.
fn wrapping(lo: i128, hi: i128) -> Iv {
    if lo >= i64::MIN as i128 && hi <= i64::MAX as i128 {
        Iv { lo: lo as i64, hi: hi as i64 }
    } else {
        TOP
    }
}

fn fits(lo: i128, hi: i128) -> bool {
    lo >= i64::MIN as i128 && hi <= i64::MAX as i128
}

/// The exact (128-bit) range of `a op b` for the operations whose overflow is of interest.
pub fn exact(op: BinOp, a: Iv, b: Iv) -> Option<(i128, i128)> {
    let (al, ah, bl, bh) = (a.lo as i128, a.hi as i128, b.lo as i128, b.hi as i128);
    match op {
        BinOp::Add | BinOp::AddW => Some((al + bl, ah + bh)),
        BinOp::Sub | BinOp::SubW => Some((al - bh, ah - bl)),
        BinOp::Mul | BinOp::MulW => {
            let c = [al * bl, al * bh, ah * bl, ah * bh];
            Some((*c.iter().min().unwrap(), *c.iter().max().unwrap()))
        }
        _ => None,
    }
}

fn bin(op: BinOp, a: Iv, b: Iv, checked: bool) -> Iv {
    if let Some((lo, hi)) = exact(op, a, b) {
        return if checked && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) { trapping(lo, hi) } else { wrapping(lo, hi) };
    }
    match op {
        BinOp::Div | BinOp::UDiv => {
            if b.lo > 0 {
                let c = [a.lo as i128 / b.lo as i128, a.lo as i128 / b.hi as i128, a.hi as i128 / b.lo as i128, a.hi as i128 / b.hi as i128];
                trapping(*c.iter().min().unwrap(), *c.iter().max().unwrap())
            } else if b.hi < 0 && b.hi != -1 || b.hi < 0 && b.lo > i64::MIN {
                let c = [a.lo as i128 / b.lo as i128, a.lo as i128 / b.hi as i128, a.hi as i128 / b.lo as i128, a.hi as i128 / b.hi as i128];
                trapping(*c.iter().min().unwrap(), *c.iter().max().unwrap())
            } else {
                TOP
            }
        }
        BinOp::Mod | BinOp::UMod => {
            // |a % b| < |b| and the sign follows `a`
            let m = (b.lo as i128).abs().max((b.hi as i128).abs()) - 1;
            if b.lo <= 0 && b.hi >= 0 {
                // the divisor may be zero (that traps) or either sign: bounded by the larger magnitude
            }
            let m = m.max(0);
            let (lo, hi) = if a.lo >= 0 {
                (0, m.min(a.hi as i128))
            } else if a.hi <= 0 {
                (-m.min(-(a.lo as i128)), 0)
            } else {
                (-m.min(-(a.lo as i128)), m.min(a.hi as i128))
            };
            trapping(lo, hi)
        }
        BinOp::And => {
            if a.lo >= 0 && b.lo >= 0 {
                Iv { lo: 0, hi: a.hi.min(b.hi) }
            } else if b.lo >= 0 {
                Iv { lo: 0, hi: b.hi }
            } else if a.lo >= 0 {
                Iv { lo: 0, hi: a.hi }
            } else {
                TOP
            }
        }
        BinOp::Or | BinOp::Xor => {
            if a.lo >= 0 && b.lo >= 0 {
                let m = a.hi.max(b.hi) as u64;
                let hi = if m == 0 { 0 } else { (u64::MAX >> m.leading_zeros()) as i64 };
                Iv { lo: 0, hi }
            } else {
                TOP
            }
        }
        BinOp::Shl => {
            if b.lo == b.hi && (0..63).contains(&b.lo) {
                wrapping((a.lo as i128) << b.lo, (a.hi as i128) << b.lo)
            } else {
                TOP
            }
        }
        BinOp::Shr => {
            if b.lo >= 0 && b.hi <= 63 {
                let lo = if a.lo < 0 { a.lo >> b.lo } else { a.lo >> b.hi };
                let hi = if a.hi < 0 { a.hi >> b.hi } else { a.hi >> b.lo };
                Iv { lo, hi }
            } else {
                TOP
            }
        }
        _ => TOP,
    }
}

/// Apply one instruction to the state.
fn transfer(st: &mut St, inst: &Inst, checked: bool, init: &HashMap<String, i64>) {
    let r = match inst {
        Inst::Mov(d, v) => Some((*d, val(st, *v))),
        Inst::Bin(d, op, a, b) => Some((*d, bin(*op, val(st, *a), val(st, *b), checked))),
        Inst::Neg(d, a) => {
            let a = val(st, *a);
            Some((*d, if checked { trapping(-(a.hi as i128), -(a.lo as i128)) } else { wrapping(-(a.hi as i128), -(a.lo as i128)) }))
        }
        Inst::Compl(d, a) => {
            let a = val(st, *a);
            Some((*d, Iv { lo: !a.hi, hi: !a.lo }))
        }
        Inst::NotB(d, _) | Inst::DivTest(d, ..) => Some((*d, Iv { lo: 0, hi: 1 })),
        Inst::Cmp(d, cc, a, b) => {
            let (a, b) = (val(st, *a), val(st, *b));
            Some((*d, match decide(*cc, a, b) {
                Some(t) => Iv::one(t as i64),
                None => Iv { lo: 0, hi: 1 },
            }))
        }
        Inst::GLoad(d, name) => Some((*d, init.get(name).map_or(TOP, |&c| Iv::one(c)))),
        // offsets 16 and 24 of a string, list, dict or enum are a length, a capacity or a variant number: never negative
        Inst::Load(d, _, None, 16 | 24, _) => Some((*d, Iv { lo: 0, hi: 1 << 56 })),
        other => def(other).map(|d| (d, TOP)),
    };
    if let Some((d, iv)) = r {
        st[d] = iv;
    }
}

/// Is `a cc b` the same for every pair of values in the two intervals?
pub fn decide(cc: Cc, a: Iv, b: Iv) -> Option<bool> {
    let cc = match signed_equiv(cc, a, b) {
        Some(c) => c,
        None => return None,
    };
    let always = match cc {
        Cc::Lt => a.hi < b.lo,
        Cc::Le => a.hi <= b.lo,
        Cc::Gt => a.lo > b.hi,
        Cc::Ge => a.lo >= b.hi,
        Cc::Eq => a.lo == a.hi && b.lo == b.hi && a.lo == b.lo,
        Cc::Ne => a.hi < b.lo || a.lo > b.hi,
        _ => return None,
    };
    if always {
        return Some(true);
    }
    let never = match cc {
        Cc::Lt => a.lo >= b.hi,
        Cc::Le => a.lo > b.hi,
        Cc::Gt => a.hi <= b.lo,
        Cc::Ge => a.hi < b.lo,
        Cc::Eq => a.hi < b.lo || a.lo > b.hi,
        Cc::Ne => a.lo == a.hi && b.lo == b.hi && a.lo == b.lo,
        _ => return None,
    };
    never.then_some(false)
}

/// An unsigned comparison of two non-negative values is the signed one; a signed one stays as it is.
fn signed_equiv(cc: Cc, a: Iv, b: Iv) -> Option<Cc> {
    let s = match cc {
        Cc::Ult => Cc::Lt,
        Cc::Ule => Cc::Le,
        Cc::Ugt => Cc::Gt,
        Cc::Uge => Cc::Ge,
        c => return Some(c),
    };
    (a.lo >= 0 && b.lo >= 0).then_some(s)
}

/// The state on the edge where `a cc b` holds, or `None` when no value can take that edge.
fn refine(st: &St, cc: Cc, a: Val, b: Val) -> Option<St> {
    let (ia, ib) = (val(st, a), val(st, b));
    let Some(cc) = signed_equiv(cc, ia, ib) else {
        // `a <u b` with `b` non-negative leaves `a` in 0..b: that is what a passed bounds check says
        if cc == Cc::Ult && ib.lo >= 0 {
            if let Val::V(x) = a {
                let mut out = st.clone();
                out[x] = Iv { lo: 0, hi: ib.hi.saturating_sub(1).max(0) };
                if let Some(m) = st[x].meet(out[x]) {
                    out[x] = m;
                    return Some(out);
                }
            }
        }
        return Some(st.clone());
    };
    let (mut na, mut nb) = (ia, ib);
    let tighten = |x: &mut Iv, lo: i128, hi: i128| -> bool {
        let lo = lo.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        let hi = hi.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        match x.meet(Iv { lo, hi }) {
            Some(r) => {
                *x = r;
                true
            }
            None => false,
        }
    };
    let ok = match cc {
        Cc::Lt => tighten(&mut na, i64::MIN as i128, ib.hi as i128 - 1) && tighten(&mut nb, ia.lo as i128 + 1, i64::MAX as i128),
        Cc::Le => tighten(&mut na, i64::MIN as i128, ib.hi as i128) && tighten(&mut nb, ia.lo as i128, i64::MAX as i128),
        Cc::Gt => tighten(&mut na, ib.lo as i128 + 1, i64::MAX as i128) && tighten(&mut nb, i64::MIN as i128, ia.hi as i128 - 1),
        Cc::Ge => tighten(&mut na, ib.lo as i128, i64::MAX as i128) && tighten(&mut nb, i64::MIN as i128, ia.hi as i128),
        Cc::Eq => tighten(&mut na, ib.lo as i128, ib.hi as i128) && tighten(&mut nb, ia.lo as i128, ia.hi as i128),
        Cc::Ne => {
            // only an endpoint can be cut off
            if ib.lo == ib.hi {
                if na.lo == ib.lo {
                    na.lo = na.lo.saturating_add(1);
                }
                if na.hi == ib.lo {
                    na.hi = na.hi.saturating_sub(1);
                }
            }
            if ia.lo == ia.hi {
                if nb.lo == ia.lo {
                    nb.lo = nb.lo.saturating_add(1);
                }
                if nb.hi == ia.lo {
                    nb.hi = nb.hi.saturating_sub(1);
                }
            }
            na.lo <= na.hi && nb.lo <= nb.hi
        }
        _ => unreachable!("signed_equiv returns a signed comparison"),
    };
    if !ok {
        return None;
    }
    let mut out = st.clone();
    if let Val::V(x) = a {
        out[x] = na;
    }
    if let Val::V(y) = b {
        // the same register on both sides: keep the intersection of what each side learned
        out[y] = if matches!(a, Val::V(x) if x == y) { na.meet(nb)? } else { nb };
    }
    Some(out)
}

/// The states that flow along the edges out of a block, given the state at its end.
fn edges(t: &Term, st: &St) -> Vec<(usize, St)> {
    match t {
        Term::Jmp(x) => vec![(*x, st.clone())],
        Term::Br(cc, a, b, yes, no) => {
            let mut v = Vec::new();
            if let Some(s) = refine(st, *cc, *a, *b) {
                v.push((*yes, s));
            }
            if let Some(s) = refine(st, cc.invert(), *a, *b) {
                v.push((*no, s));
            }
            v
        }
        Term::FBr(_, _, _, yes, no) => vec![(*yes, st.clone()), (*no, st.clone())],
        Term::Ret(_) | Term::Trap(_) => vec![],
    }
}

/// Widening goes to the next constant of the program rather than straight to infinity: the bound of a
/// counted loop is such a constant, and widening an inner loop's registers all the way would lose it.
fn join(old: &St, new: &St, widen: Option<&[i64]>) -> St {
    old.iter()
        .zip(new)
        .map(|(o, n)| match widen {
            None => o.hull(*n),
            Some(th) => {
                let lo = if n.lo < o.lo { th.iter().rev().copied().find(|&t| t <= n.lo).unwrap_or(i64::MIN) } else { o.lo };
                let hi = if n.hi > o.hi { th.iter().copied().find(|&t| t >= n.hi).unwrap_or(i64::MAX) } else { o.hi };
                Iv { lo, hi }
            }
        })
        .collect()
}

/// The constants of the function and their neighbours, sorted.
fn thresholds(f: &IrFunc) -> Vec<i64> {
    let mut t: Vec<i64> = vec![-1, 0, 1];
    let mut add = |v: &Val| {
        if let Val::Imm(c) = v {
            for d in [-1i64, 0, 1] {
                if let Some(x) = c.checked_add(d) {
                    t.push(x);
                }
            }
        }
    };
    for b in &f.blocks {
        for i in &b.insts {
            match i {
                Inst::Mov(_, a) | Inst::Neg(_, a) | Inst::Compl(_, a) | Inst::NotB(_, a) => add(a),
                Inst::Bin(_, _, a, c) | Inst::Cmp(_, _, a, c) => {
                    add(a);
                    add(c);
                }
                Inst::Call(_, _, args) => args.iter().for_each(&mut add),
                _ => {}
            }
        }
        if let Term::Br(_, a, c, ..) = &b.term {
            add(a);
            add(c);
        }
    }
    t.sort_unstable();
    t.dedup();
    t
}

pub struct Facts {
    /// The state at the start of each block (`None`: unreachable).
    pub ins: Vec<Option<St>>,
}

fn clamp_state(st: &mut St, bounds: &HashMap<V, Iv>) {
    for (&v, &b) in bounds {
        if let Some(m) = st[v].meet(b) {
            st[v] = m;
        }
    }
}

pub fn analyze(f: &IrFunc, init: &HashMap<String, i64>, bounds: &HashMap<V, Iv>) -> Facts {
    let n = f.blocks.len();
    let mut ins: Vec<Option<St>> = vec![None; n];
    let mut start: St = vec![TOP; f.nvregs];
    clamp_state(&mut start, bounds);
    ins[0] = Some(start.clone());
    let mut changes = vec![0usize; n];
    let th = thresholds(f);
    let dom = dominators(f);
    let is_header: Vec<bool> = (0..n).map(|h| (0..n).any(|t| dom[t][h] && succs(&f.blocks[t].term).contains(&h))).collect();
    let mut work: VecDeque<usize> = VecDeque::new();
    work.push_back(0);
    let mut steps = 0usize;
    while let Some(b) = work.pop_front() {
        steps += 1;
        if steps > 200 * n + 1000 {
            // give up: everything is unknown (still sound)
            return Facts { ins: vec![Some(vec![TOP; f.nvregs]); n] };
        }
        let mut st = ins[b].clone().unwrap();
        for inst in &f.blocks[b].insts {
            transfer(&mut st, inst, f.checked, init);
            if let Some(d) = def(inst) {
                if let Some(bd) = bounds.get(&d) {
                    if let Some(m) = st[d].meet(*bd) {
                        st[d] = m;
                    }
                }
            }
        }
        for (s, mut est) in edges(&f.blocks[b].term, &st) {
            clamp_state(&mut est, bounds);
            let new = match &ins[s] {
                None => est,
                Some(old) => {
                    let mut j = join(old, &est, if is_header[s] && changes[s] >= 3 { Some(&th[..]) } else { None });
                    clamp_state(&mut j, bounds);
                    j
                }
            };
            if ins[s].as_ref() != Some(&new) {
                ins[s] = Some(new);
                changes[s] += 1;
                if !work.contains(&s) {
                    work.push_back(s);
                }
            }
        }
    }
    // narrowing: recompute every entry state from the current one, a few times
    for _ in 0..3 {
        let mut new: Vec<Option<St>> = vec![None; n];
        new[0] = Some(start.clone());
        for b in 0..n {
            let Some(st0) = &ins[b] else { continue };
            let mut st = st0.clone();
            for inst in &f.blocks[b].insts {
                transfer(&mut st, inst, f.checked, init);
                if let Some(d) = def(inst) {
                    if let Some(bd) = bounds.get(&d) {
                        if let Some(m) = st[d].meet(*bd) {
                            st[d] = m;
                        }
                    }
                }
            }
            for (s, mut est) in edges(&f.blocks[b].term, &st) {
                clamp_state(&mut est, bounds);
                new[s] = Some(match &new[s] {
                    None => est,
                    Some(o) => join(o, &est, None),
                });
            }
        }
        // keep the result only where it is tighter than what we had
        let mut changed = false;
        for b in 0..n {
            match (&ins[b], &new[b]) {
                (Some(old), Some(nw)) => {
                    let m: St = old.iter().zip(nw).map(|(o, n)| o.meet(*n).unwrap_or(*o)).collect();
                    if &m != old {
                        ins[b] = Some(m);
                        changed = true;
                    }
                }
                (Some(_), None) => {
                    ins[b] = None;
                    changed = true;
                }
                _ => {}
            }
        }
        if !changed {
            break;
        }
    }
    Facts { ins }
}

// ---- loops, trip counts, accumulators ----------------------------------------------------------------

pub(super) fn dominators(f: &IrFunc) -> Vec<Vec<bool>> {
    let n = f.blocks.len();
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    let mut dom = vec![vec![true; n]; n];
    dom[0] = vec![false; n];
    dom[0][0] = true;
    let mut changed = true;
    while changed {
        changed = false;
        for b in 1..n {
            let mut nd = vec![true; n];
            let mut any = false;
            for &p in &preds[b] {
                any = true;
                for (x, &y) in nd.iter_mut().zip(&dom[p]) {
                    *x &= y;
                }
            }
            if !any {
                nd = vec![false; n];
            }
            nd[b] = true;
            if nd != dom[b] {
                dom[b] = nd;
                changed = true;
            }
        }
    }
    dom
}

pub(super) struct Loop {
    pub header: usize,
    pub body: Vec<bool>,
    pub latches: Vec<usize>,
}

/// How many loops enclose each block (natural loops, found with the dominators).
pub fn loop_depth(f: &IrFunc) -> Vec<u32> {
    let dom = dominators(f);
    let mut depth = vec![0u32; f.blocks.len()];
    for l in find_loops(f, &dom) {
        for (b, d) in depth.iter_mut().enumerate() {
            if l.body[b] {
                *d += 1;
            }
        }
    }
    depth
}

pub(super) fn find_loops(f: &IrFunc, dom: &[Vec<bool>]) -> Vec<Loop> {
    let n = f.blocks.len();
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    let mut loops: Vec<Loop> = Vec::new();
    for (t, blk) in f.blocks.iter().enumerate() {
        for h in succs(&blk.term) {
            if dom[t][h] {
                // a back edge t -> h
                let mut l = match loops.iter().position(|l| l.header == h) {
                    Some(i) => loops.swap_remove(i),
                    None => Loop { header: h, body: vec![false; n], latches: vec![] },
                };
                l.latches.push(t);
                l.body[h] = true;
                let mut stack = vec![t];
                while let Some(x) = stack.pop() {
                    if !l.body[x] {
                        l.body[x] = true;
                        stack.extend(preds[x].iter().copied());
                    }
                }
                loops.push(l);
            }
        }
    }
    loops
}

/// Bounds on registers that only ever grow or shrink by bounded amounts (see the header of this file).
fn accumulator_bounds(f: &IrFunc, facts: &Facts, init: &HashMap<String, i64>) -> HashMap<V, Iv> {
    let n = f.blocks.len();
    let dom = dominators(f);
    let loops = find_loops(f, &dom);
    // per block: the states before each instruction
    let mut before: Vec<Vec<St>> = vec![vec![]; n];
    for b in 0..n {
        let Some(mut st) = facts.ins[b].clone() else { continue };
        for inst in &f.blocks[b].insts {
            before[b].push(st.clone());
            transfer(&mut st, inst, f.checked, init);
        }
    }
    // the innermost loop of each block (the one with the smallest body)
    let size = |l: &Loop| l.body.iter().filter(|&&x| x).count();
    let innermost = |b: usize| loops.iter().filter(|l| l.body[b]).min_by_key(|l| size(l)).map(|l| l.header);
    // trip count of each loop per entry
    let mut trips: HashMap<usize, Option<u128>> = HashMap::new();
    for l in &loops {
        let mut best: Option<u128> = None;
        for b in 0..n {
            if !l.body[b] || facts.ins[b].is_none() || innermost(b) != Some(l.header) {
                continue;
            }
            if !l.latches.iter().all(|&t| dom[t][b]) {
                continue;
            }
            for (k, inst) in f.blocks[b].insts.iter().enumerate() {
                let (v, c) = match inst {
                    Inst::Bin(d, BinOp::Add | BinOp::AddW, Val::V(a), Val::Imm(c)) if a == d && *c > 0 => (*d, *c as i128),
                    Inst::Bin(d, BinOp::Sub | BinOp::SubW, Val::V(a), Val::Imm(c)) if a == d && *c > 0 => (*d, -(*c as i128)),
                    _ => continue,
                };
                // the only definition of `v` inside the loop
                let mut defs = 0;
                for (bb, blk) in f.blocks.iter().enumerate() {
                    if l.body[bb] {
                        defs += blk.insts.iter().filter(|i| def(i) == Some(v)).count();
                    }
                }
                if defs != 1 {
                    continue;
                }
                let r = before[b][k][v];
                let span = (r.hi as i128 - r.lo as i128).unsigned_abs() / c.unsigned_abs() + 1;
                if span < (1u128 << 62) && best.is_none_or(|x| span < x) {
                    best = Some(span);
                }
            }
        }
        trips.insert(l.header, best);
    }
    // how often each block can run at most (None: no bound)
    let runs = |b: usize| -> Option<u128> {
        let mut total: u128 = 1;
        for l in &loops {
            if l.body[b] {
                let t = (*trips.get(&l.header)?)?;
                total = total.checked_mul(t)?;
                if total >= 1 << 100 {
                    return None;
                }
            }
        }
        Some(total)
    };
    let mut bounds: HashMap<V, Iv> = HashMap::new();
    'regs: for v in f.nparams..f.nvregs {
        if f.vt[v] == T::F64 {
            continue;
        }
        let mut base: Option<Iv> = None;
        let mut up: i128 = 0;
        let mut down: i128 = 0;
        let mut any = false;
        for (b, blk) in f.blocks.iter().enumerate() {
            for (k, inst) in blk.insts.iter().enumerate() {
                if def(inst) != Some(v) {
                    continue;
                }
                any = true;
                if facts.ins[b].is_none() {
                    continue;
                }
                let st = &before[b][k];
                let add = match inst {
                    Inst::Bin(d, BinOp::Add | BinOp::AddW, Val::V(a), x) if a == d => Some((*x, 1)),
                    Inst::Bin(d, BinOp::Add | BinOp::AddW, x, Val::V(a)) if a == d => Some((*x, 1)),
                    Inst::Bin(d, BinOp::Sub | BinOp::SubW, Val::V(a), x) if a == d => Some((*x, -1)),
                    _ => None,
                };
                match add {
                    Some((x, sign)) => {
                        if matches!(x, Val::V(y) if y == v) {
                            continue 'regs;
                        }
                        let Some(runs) = runs(b) else { continue 'regs };
                        let d = val(st, x);
                        let (lo, hi) = if sign > 0 { (d.lo as i128, d.hi as i128) } else { (-(d.hi as i128), -(d.lo as i128)) };
                        up += runs as i128 * hi.max(0);
                        down += runs as i128 * (-lo).max(0);
                        if up > 1 << 100 || down > 1 << 100 {
                            continue 'regs;
                        }
                    }
                    None => {
                        let mut s2 = st.clone();
                        transfer(&mut s2, inst, f.checked, init);
                        let r = s2[v];
                        // a definition that reads `v` itself is not an initial value
                        if uses_of(inst).contains(&v) {
                            continue 'regs;
                        }
                        base = Some(base.map_or(r, |b0| b0.hull(r)));
                    }
                }
            }
        }
        if !any {
            continue;
        }
        let Some(base) = base else { continue };
        let lo = base.lo as i128 - down;
        let hi = base.hi as i128 + up;
        if lo >= i64::MIN as i128 && hi <= i64::MAX as i128 {
            let b = Iv { lo: lo as i64, hi: hi as i64 };
            if b != TOP {
                bounds.insert(v, b);
            }
        }
    }
    bounds
}

fn uses_of(i: &Inst) -> Vec<V> {
    super::alloc::uses(i)
}

// ---- the rewrite --------------------------------------------------------------------------------------

/// Prove what can be proved and rewrite. Returns true when something changed.
pub fn narrow(f: &mut IrFunc, init: &HashMap<String, i64>) -> bool {
    let first = analyze(f, init, &HashMap::new());
    let bounds = accumulator_bounds(f, &first, init);
    let facts = if bounds.is_empty() { first } else { analyze(f, init, &bounds) };
    let checked = f.checked;
    let mut changed = false;
    if std::env::var("SETOC_RANGE_DEBUG").is_ok() {
        eprintln!("{}", super::dump(f));
        for (b, s) in facts.ins.iter().enumerate() {
            eprintln!("b{b}: {:?}", s.as_ref().map(|s| s.iter().map(|i| (i.lo, i.hi)).collect::<Vec<_>>()));
        }
        eprintln!("bounds {bounds:?}");
    }
    for b in 0..f.blocks.len() {
        let Some(mut st) = facts.ins[b].clone() else { continue };
        for k in 0..f.blocks[b].insts.len() {
            let inst = f.blocks[b].insts[k].clone();
            let mut new: Option<Inst> = None;
            match &inst {
                Inst::Bin(d, op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), a, c) if checked => {
                    if let Some((lo, hi)) = exact(*op, val(&st, *a), val(&st, *c)) {
                        if fits(lo, hi) {
                            let w = match op {
                                BinOp::Add => BinOp::AddW,
                                BinOp::Sub => BinOp::SubW,
                                _ => BinOp::MulW,
                            };
                            new = Some(Inst::Bin(*d, w, *a, *c));
                        }
                    }
                }
                Inst::Neg(d, a) if checked && val(&st, *a).lo > i64::MIN => new = Some(Inst::Bin(*d, BinOp::SubW, Val::Imm(0), *a)),
                Inst::Bin(d, op @ (BinOp::Div | BinOp::Mod), a, Val::Imm(c)) if *c > 1 && val(&st, *a).nonneg() => {
                    new = Some(Inst::Bin(*d, if *op == BinOp::Div { BinOp::UDiv } else { BinOp::UMod }, *a, Val::Imm(*c)));
                }
                Inst::Cmp(d, cc, a, c) => {
                    if let Some(t) = decide(*cc, val(&st, *a), val(&st, *c)) {
                        new = Some(Inst::Mov(*d, Val::Imm(t as i64)));
                    }
                }
                _ => {}
            }
            if let Some(n) = new {
                f.blocks[b].insts[k] = n;
                changed = true;
            }
            transfer(&mut st, &inst, checked, init);
            if let Some(d) = def(&inst) {
                if let Some(bd) = bounds.get(&d) {
                    if let Some(m) = st[d].meet(*bd) {
                        st[d] = m;
                    }
                }
            }
        }
        if let Term::Br(cc, a, c, yes, no) = f.blocks[b].term.clone() {
            if let Some(t) = decide(cc, val(&st, a), val(&st, c)) {
                f.blocks[b].term = Term::Jmp(if t { yes } else { no });
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func(blocks: Vec<Block>, nparams: usize, nvregs: usize) -> IrFunc {
        IrFunc { sym: "f".into(), nparams, blocks, nvregs, vt: vec![T::I64; nvregs], wrap: None, checked: true, msgs: vec![], nonnull: Default::default() }
    }

    /// `i = 0; while i < 100: s = s + i ...` with the counter bounded by the loop test.
    #[test]
    fn a_counter_bounded_by_its_loop_test_cannot_overflow() {
        // b0: i = 0; jmp b1    b1: br i < 100 -> b2 else b3    b2: t = i * 3; i = i + 1 (wrapping); jmp b1    b3: ret
        let f0 = vec![
            Block { insts: vec![Inst::Mov(0, Val::Imm(0))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Br(Cc::Lt, Val::V(0), Val::Imm(100), 2, 3) },
            Block { insts: vec![Inst::Bin(1, BinOp::Mul, Val::V(0), Val::Imm(3)), Inst::Bin(0, BinOp::AddW, Val::V(0), Val::Imm(1))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Ret(Val::V(0)) },
        ];
        let mut f = func(f0, 0, 2);
        assert!(narrow(&mut f, &HashMap::new()));
        assert!(matches!(f.blocks[2].insts[0], Inst::Bin(1, BinOp::MulW, ..)), "{:?}", f.blocks[2].insts);
    }

    #[test]
    fn an_accumulator_is_bounded_by_the_trip_count() {
        // s = 0; i = 0; while i < 1000: s = s + 5; i = i + 1
        let f0 = vec![
            Block { insts: vec![Inst::Mov(0, Val::Imm(0)), Inst::Mov(1, Val::Imm(0))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Br(Cc::Lt, Val::V(0), Val::Imm(1000), 2, 3) },
            Block { insts: vec![Inst::Bin(1, BinOp::Add, Val::V(1), Val::Imm(5)), Inst::Bin(0, BinOp::AddW, Val::V(0), Val::Imm(1))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Ret(Val::V(1)) },
        ];
        let mut f = func(f0, 0, 2);
        assert!(narrow(&mut f, &HashMap::new()));
        assert!(matches!(f.blocks[2].insts[0], Inst::Bin(1, BinOp::AddW, ..)), "{:?}", f.blocks[2].insts);
    }

    #[test]
    fn an_unbounded_accumulator_keeps_its_check() {
        // the loop runs until a parameter says stop: no trip count, so `s` may overflow
        let f0 = vec![
            Block { insts: vec![Inst::Mov(1, Val::Imm(0)), Inst::Mov(2, Val::Imm(0))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Br(Cc::Lt, Val::V(1), Val::V(0), 2, 3) },
            Block { insts: vec![Inst::Bin(2, BinOp::Add, Val::V(2), Val::Imm(1)), Inst::Bin(1, BinOp::AddW, Val::V(1), Val::Imm(1))], term: Term::Jmp(1) },
            Block { insts: vec![], term: Term::Ret(Val::V(2)) },
        ];
        let mut f = func(f0, 1, 3);
        narrow(&mut f, &HashMap::new());
        assert!(matches!(f.blocks[2].insts[0], Inst::Bin(2, BinOp::Add, ..)), "{:?}", f.blocks[2].insts);
    }

    #[test]
    fn a_branch_refines_the_operand_range() {
        // if n < 2 return n; else n - 1 cannot overflow
        let f0 = vec![
            Block { insts: vec![], term: Term::Br(Cc::Lt, Val::V(0), Val::Imm(2), 1, 2) },
            Block { insts: vec![], term: Term::Ret(Val::V(0)) },
            Block { insts: vec![Inst::Bin(1, BinOp::Sub, Val::V(0), Val::Imm(1))], term: Term::Ret(Val::V(1)) },
        ];
        let mut f = func(f0, 1, 2);
        assert!(narrow(&mut f, &HashMap::new()));
        assert!(matches!(f.blocks[2].insts[0], Inst::Bin(1, BinOp::SubW, ..)));
    }
}
