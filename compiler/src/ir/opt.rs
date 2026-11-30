//! IR optimizations. Each pass keeps the program's observable behavior, in particular every trap:
//! an operation that can trap (a checked add, a division, a shift by a variable amount) is never
//! removed or reordered, and a fold happens only when the operation would not have trapped.
//!
//! * propagation: within a block, constants and copies are substituted into later operands and the
//!   instructions that become constant are folded; identities (`x + 0`, `x * 1`, `x - x`, ...) go.
//! * CFG simplification: branches on constants, jump threading, merging a block into its only
//!   predecessor, removal of unreachable blocks.
//! * coalescing: `t = a op b; v = t` becomes `v = a op b` when `t` has no other use.
//! * dead code: an instruction whose result is never used and that cannot trap is removed.
//! * common subexpressions: within a block, a pure operation computed twice on unchanged operands is
//!   computed once (the second one could not have trapped, the first did not).
//! * loop-invariant code motion: an operation that cannot trap and whose operands do not change in the
//!   loop is computed once before it, in a block of its own that only entry to the loop passes through.

use super::alloc::{def, liveness, map_def, map_uses, succs, term_uses, uses};
use super::*;

fn fixpoint(f: &mut IrFunc) {
    for _ in 0..12 {
        let mut changed = gprop(f);
        changed |= propagate(f);
        changed |= cse(f);
        changed |= simplify_cfg(f);
        changed |= coalesce(f);
        changed |= coalesce_copies(f);
        changed |= dce(f);
        if !changed {
            break;
        }
    }
}

/// The `f64` constants a loop uses (`2.0`, `4.0`) are loaded into registers once, at the start of the function, instead
/// of being rebuilt (a 64-bit immediate moved through a general register) on every iteration.
fn hoist_fconsts(f: &mut IrFunc) -> bool {
    let depth = super::range::loop_depth(f);
    let mut weight: HashMap<i64, u64> = HashMap::new();
    for (b, blk) in f.blocks.iter().enumerate() {
        if depth[b] == 0 {
            continue;
        }
        let w = 10u64.pow(depth[b].min(4));
        let mut note = |x: &Val| {
            if let Val::Imm(bits) = x {
                if *bits != 0 {
                    *weight.entry(*bits).or_insert(0) += w;
                }
            }
        };
        for i in &blk.insts {
            if let Inst::FBin(_, _, a, c) | Inst::FCmp(_, _, a, c) = i {
                note(a);
                note(c);
            }
        }
        if let Term::FBr(_, a, c, ..) = &blk.term {
            note(a);
            note(c);
        }
    }
    let mut ks: Vec<(i64, u64)> = weight.into_iter().collect();
    ks.sort_by_key(|&(k, w)| (std::cmp::Reverse(w), k));
    ks.truncate(4);
    if ks.is_empty() {
        return false;
    }
    let mut regs: HashMap<i64, V> = HashMap::new();
    let mut movs: Vec<Inst> = Vec::new();
    for (bits, _) in ks {
        let r = f.nvregs;
        f.nvregs += 1;
        f.vt.push(T::F64);
        regs.insert(bits, r);
        movs.push(Inst::Mov(r, Val::Imm(bits)));
    }
    let sub = |x: &mut Val| {
        if let Val::Imm(bits) = x {
            if let Some(&r) = regs.get(bits) {
                *x = Val::V(r);
            }
        }
    };
    for (b, blk) in f.blocks.iter_mut().enumerate() {
        if depth[b] == 0 {
            continue;
        }
        for i in &mut blk.insts {
            if let Inst::FBin(_, _, a, c) | Inst::FCmp(_, _, a, c) = i {
                sub(a);
                sub(c);
            }
        }
        if let Term::FBr(_, a, c, ..) = &mut blk.term {
            sub(a);
            sub(c);
        }
    }
    let mut head = movs;
    head.append(&mut f.blocks[0].insts);
    f.blocks[0].insts = head;
    true
}

/// A block that ends in `jmp x`, where `x` is a short block with two or more predecessors that ends in a conditional
/// branch (the tail of an `if`/`else` inside a loop: an increment and the loop test), gets its own copy of `x`: one
/// taken jump fewer on that path.
fn dup_tails(f: &mut IrFunc) -> bool {
    let n = f.blocks.len();
    let depth = super::range::loop_depth(f);
    let mut preds = vec![0usize; n];
    for blk in &f.blocks {
        for s in succs(&blk.term) {
            preds[s] += 1;
        }
    }
    let mut changed = false;
    for b in 0..n {
        let Term::Jmp(x) = f.blocks[b].term else { continue };
        // only inside loops: elsewhere the copy is code growth for a jump that is taken once
        if x == b || preds[x] < 2 || b == 0 || depth[b] == 0 || depth[x] == 0 {
            continue;
        }
        let tail = &f.blocks[x];
        if tail.insts.len() > 3 || !matches!(tail.term, Term::Br(..)) || tail.insts.iter().any(|i| matches!(i, Inst::Call(..))) {
            continue;
        }
        // never into a block that is itself a copy target of the same tail twice, and never a self loop
        if succs(&tail.term).contains(&b) && b == x {
            continue;
        }
        let (insts, term) = (tail.insts.clone(), tail.term.clone());
        // the first copy keeps the original for the other predecessor
        f.blocks[b].insts.extend(insts);
        f.blocks[b].term = term;
        preds[x] -= 1;
        changed = true;
    }
    changed
}

/// A register that starts at a small constant and is only ever changed by `v = v + 1` (or `v = v - 1`) cannot
/// overflow: it would take more than 2^62 increments, which no machine executes in a century. Such a counter
/// (`steps += 1`, `count += 1`) does not need its overflow check.
fn unit_counters(f: &mut IrFunc) -> bool {
    if !f.checked {
        return false;
    }
    let nv = f.nvregs;
    let mut ok = vec![true; nv];
    let mut init = vec![false; nv];
    ok.iter_mut().take(f.nparams).for_each(|o| *o = false);
    for b in &f.blocks {
        for i in &b.insts {
            match i {
                Inst::Mov(d, Val::Imm(c)) if c.unsigned_abs() <= 1 << 40 => {
                    init[*d] = true;
                }
                Inst::Bin(d, BinOp::Add | BinOp::AddW | BinOp::Sub | BinOp::SubW, Val::V(a), Val::Imm(1)) if a == d => {}
                other => {
                    if let Some(d) = def(other) {
                        ok[d] = false;
                    }
                }
            }
        }
    }
    // a register defined only by those forms, and by at least one increment, is a counter
    let mut changed = false;
    for b in &mut f.blocks {
        for i in &mut b.insts {
            if let Inst::Bin(d, op @ (BinOp::Add | BinOp::Sub), Val::V(a), Val::Imm(1)) = i {
                if a == d && ok[*d] && init[*d] {
                    *op = if *op == BinOp::Add { BinOp::AddW } else { BinOp::SubW };
                    changed = true;
                }
            }
        }
    }
    changed
}

pub fn optimize(f: &mut IrFunc, init: &HashMap<String, i64>) {
    if !f.checked {
        // nothing traps in a release build: say so, so that every pass treats the arithmetic as plain wrapping
        for b in &mut f.blocks {
            for i in &mut b.insts {
                if let Inst::Bin(_, op, ..) = i {
                    *op = match *op {
                        BinOp::Add => BinOp::AddW,
                        BinOp::Sub => BinOp::SubW,
                        BinOp::Mul => BinOp::MulW,
                        o => o,
                    };
                }
            }
        }
    }
    fixpoint(f);
    if unit_counters(f) {
        fixpoint(f);
    }
    if super::range::narrow(f, init) {
        fixpoint(f);
    }
    if div_tests(f) {
        fixpoint(f);
    }
    if if_convert(f) {
        fixpoint(f);
    }
    if super::mempromo::promote(f) {
        fixpoint(f);
    }
    if rotate_loops(f) {
        simplify_cfg(f);
    }
    if super::versioning::run(f) {
        simplify_cfg(f);
        fixpoint(f);
    }
    if hoist_invariants(f) {
        simplify_cfg(f);
    }
    dup_tails(f);
    hoist_fconsts(f);
    layout(f);
    shrink_wrap(f);
}

/// Where the callee-saved registers can be saved later than the prologue. A function that tests its
/// arguments first and answers some of them without a call (a recursive base case) should not pay for
/// saving and restoring registers on that path. When the entry block branches to a block `e` that only
/// the entry reaches, and everything reachable from `e` can only be entered through `e`, the calls are
/// all behind `e`: the values live into `e` are copied to new registers there (so the entry code uses
/// no callee-saved register) and the emitter saves the registers at `e` and restores them at the
/// returns behind it.
#[allow(clippy::needless_range_loop)]
fn shrink_wrap(f: &mut IrFunc) {
    f.wrap = None;
    let n = f.blocks.len();
    if n < 3 {
        return;
    }
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    if !preds[0].is_empty() {
        return;
    }
    let Some((a, b)) = br_targets(&f.blocks[0].term) else { return };
    let has_call = |f: &IrFunc, x: usize| f.blocks[x].insts.iter().any(|i| matches!(i, Inst::Call(..)));
    for e in [a, b] {
        if e == 0 || preds[e] != [0] {
            continue;
        }
        let mut region = reach_from(f, e);
        region[e] = true;
        if region[0] {
            continue;
        }
        // every way into the region goes through `e`
        if (0..n).any(|x| region[x] && x != e && preds[x].iter().any(|&p| !region[p])) {
            continue;
        }
        if !(0..n).any(|x| region[x] && has_call(f, x)) || (0..n).any(|x| !region[x] && has_call(f, x)) {
            continue;
        }
        // copy what is live into `e` to new registers inside the region
        let live = liveness(f);
        let mut copies = Vec::new();
        for v in 0..f.nvregs {
            if live.live_in[e][v] {
                let nv = f.nvregs;
                f.nvregs += 1;
                f.vt.push(f.vt[v]);
                copies.push((v, nv));
            }
        }
        for x in 0..n {
            if !region[x] {
                continue;
            }
            for inst in &mut f.blocks[x].insts {
                for &(v, nv) in &copies {
                    map_uses(inst, &mut |u| {
                        if *u == v {
                            *u = nv
                        }
                    });
                    map_def(inst, &mut |d| {
                        if *d == v {
                            *d = nv
                        }
                    });
                }
            }
            let rename = |val: &mut Val| {
                if let Val::V(u) = val {
                    for &(v, nv) in &copies {
                        if *u == v {
                            *u = nv;
                            break;
                        }
                    }
                }
            };
            match &mut f.blocks[x].term {
                Term::Ret(v) => rename(v),
                Term::Br(_, p, q, ..) | Term::FBr(_, p, q, ..) => {
                    rename(p);
                    rename(q);
                }
                Term::Jmp(_) | Term::Trap(_) => {}
            }
        }
        let movs: Vec<Inst> = copies.iter().map(|&(v, nv)| Inst::Mov(nv, Val::V(v))).collect();
        f.blocks[e].insts.splice(0..0, movs);
        // lay out the blocks outside the region first: the registers' live ranges are measured on the
        // block order, and a value the early-exit path returns should not look live across the calls
        let mut order: Vec<usize> = vec![0];
        order.extend((1..n).filter(|&x| !region[x]));
        order.extend((1..n).filter(|&x| region[x]));
        let mut new_index = vec![0usize; n];
        for (i, &x) in order.iter().enumerate() {
            new_index[x] = i;
        }
        let mut old: Vec<Option<Block>> = std::mem::take(&mut f.blocks).into_iter().map(Some).collect();
        f.blocks = order.iter().map(|&x| old[x].take().unwrap()).collect();
        for blk in &mut f.blocks {
            retarget(&mut blk.term, &|t| new_index[t]);
        }
        f.wrap = Some(new_index[e]);
        return;
    }
}

/// `x % c == 0` and `x % c != 0` on a value known to be non-negative (`UMod` after range analysis): the
/// remainder is replaced by a divisibility test, which is a multiply and a compare. A `UMod` whose result is
/// only compared with 0 becomes `DivTest` (1 when divisible), and the comparisons are flipped to match.
fn div_tests(f: &mut IrFunc) -> bool {
    let nv = f.nvregs;
    let mut ndefs = vec![0usize; nv];
    let mut bad = vec![false; nv];
    for b in &f.blocks {
        for i in &b.insts {
            if let Some(d) = def(i) {
                ndefs[d] += 1;
            }
            match i {
                Inst::Cmp(_, Cc::Eq | Cc::Ne, Val::V(_), Val::Imm(0)) => {}
                other => {
                    for u in uses(other) {
                        bad[u] = true;
                    }
                }
            }
        }
        match &b.term {
            Term::Br(Cc::Eq | Cc::Ne, Val::V(_), Val::Imm(0), ..) => {}
            t => {
                for u in term_uses(t) {
                    bad[u] = true;
                }
            }
        }
    }
    let mut targets: Vec<V> = Vec::new();
    for b in &mut f.blocks {
        for i in &mut b.insts {
            // `x % c == 0` of a signed `x` is the same test for a power of two (the low bits decide, whatever the sign)
            if let Inst::Bin(t, op @ (BinOp::UMod | BinOp::Mod), a, Val::Imm(c)) = *i {
                if op == BinOp::Mod && !(c >= 2 && c & (c - 1) == 0) {
                    continue;
                }
                if ndefs[t] == 1 && !bad[t] && c >= 2 && t >= f.nparams && !matches!(a, Val::V(x) if x == t) {
                    *i = Inst::DivTest(t, a, c);
                    targets.push(t);
                }
            }
        }
    }
    if targets.is_empty() {
        return false;
    }
    for b in &mut f.blocks {
        for i in &mut b.insts {
            if let Inst::Cmp(_, cc, Val::V(x), Val::Imm(0)) = i {
                if targets.contains(x) {
                    *cc = cc.invert();
                }
            }
        }
        if let Term::Br(cc, Val::V(x), Val::Imm(0), ..) = &mut b.term {
            if targets.contains(x) {
                *cc = cc.invert();
            }
        }
    }
    true
}

/// `if cond: v += 1` (or `-= 1`) without a branch: `v = v + (cond as 0/1)`. The update must not trap (the range
/// analysis has turned it into a wrapping one), the block that does it has no other instruction and no other way in.
fn if_convert(f: &mut IrFunc) -> bool {
    let n = f.blocks.len();
    let mut npreds = vec![0usize; n];
    for b in &f.blocks {
        for s in succs(&b.term) {
            npreds[s] += 1;
        }
    }
    let mut changed = false;
    for x in 0..n {
        let Term::Br(cc, a, c, yes, no) = f.blocks[x].term.clone() else { continue };
        for (t, j, when) in [(yes, no, cc), (no, yes, cc.invert())] {
            if t == x || j == x || t == j || npreds[t] != 1 || f.blocks[t].term != Term::Jmp(j) || f.blocks[t].insts.len() != 1 {
                continue;
            }
            let Inst::Bin(v, op @ (BinOp::AddW | BinOp::SubW), Val::V(v2), Val::Imm(1)) = f.blocks[t].insts[0] else { continue };
            if v != v2 || f.vt[v] != T::I64 {
                continue;
            }
            // the condition as a value: reuse a divisibility test that this block ends with
            let reuse = match (f.blocks[x].insts.last(), a, c) {
                (Some(Inst::DivTest(d, ..)), Val::V(r), Val::Imm(0)) if *d == r && when == Cc::Ne => Some(*d),
                _ => None,
            };
            let cond = match reuse {
                Some(d) => d,
                None => {
                    let nv = f.nvregs;
                    f.nvregs += 1;
                    f.vt.push(T::I64);
                    f.blocks[x].insts.push(Inst::Cmp(nv, when, a, c));
                    nv
                }
            };
            if cond == v {
                continue;
            }
            f.blocks[x].insts.push(Inst::Bin(v, op, Val::V(v), Val::V(cond)));
            f.blocks[x].term = Term::Jmp(j);
            f.blocks[t].insts.clear();
            f.blocks[t].term = Term::Jmp(j);
            changed = true;
            break;
        }
    }
    changed
}

/// Copy coalescing: `d = s` where `d` and `s` are never live at the same time with different values is a
/// no-op once the two are one register. This is what turns the copies that inlining and the join of
/// several `return`s leave (`p = acc` for a parameter, `acc = result` after a `match`) into nothing.
/// Interference is computed from per-instruction liveness: a register that is defined interferes with
/// everything live right after the definition, except with the source of the move that defines it.
fn coalesce_copies(f: &mut IrFunc) -> bool {
    let nv = f.nvregs;
    let live = liveness(f);
    let mut adj: Vec<std::collections::HashSet<V>> = vec![Default::default(); nv];
    let mut moves: Vec<(V, V)> = Vec::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        let mut alive = live.live_out[bi].clone();
        for u in term_uses(&b.term) {
            alive[u] = true;
        }
        for i in b.insts.iter().rev() {
            if let Some(d) = def(i) {
                let src = match i {
                    Inst::Mov(_, Val::V(s)) => Some(*s),
                    _ => None,
                };
                for v in 0..nv {
                    if alive[v] && v != d && Some(v) != src {
                        adj[d].insert(v);
                        adj[v].insert(d);
                    }
                }
                alive[d] = false;
            }
            for u in uses(i) {
                alive[u] = true;
            }
            if let Inst::Mov(d, Val::V(s)) = i {
                if d != s {
                    moves.push((*d, *s));
                }
            }
        }
    }
    // the parameters are all live (defined) together at the entry
    for p in 0..f.nparams {
        for q in 0..p {
            adj[p].insert(q);
            adj[q].insert(p);
        }
    }
    let mut rename: Vec<V> = (0..nv).collect();
    fn find(r: &mut [V], mut x: V) -> V {
        while r[x] != x {
            r[x] = r[r[x]];
            x = r[x];
        }
        x
    }
    let mut changed = false;
    for (d, s) in moves {
        let (a, b) = (find(&mut rename, d), find(&mut rename, s));
        if a == b || f.vt[a] != f.vt[b] || adj[a].contains(&b) {
            continue;
        }
        // keep a parameter's number: the entry defines it
        let (keep, gone) = if b < f.nparams && a >= f.nparams {
            (b, a)
        } else if a < f.nparams && b >= f.nparams {
            (a, b)
        } else if a < f.nparams && b < f.nparams {
            continue;
        } else {
            (a.min(b), a.max(b))
        };
        rename[gone] = keep;
        let moved: Vec<V> = adj[gone].drain().collect();
        for c in moved {
            adj[c].remove(&gone);
            adj[c].insert(keep);
            adj[keep].insert(c);
        }
        changed = true;
    }
    if !changed {
        return false;
    }
    let map: Vec<V> = (0..nv).map(|v| find(&mut rename, v)).collect();
    // a merged register holds a non-null pointer only when every register merged into it does
    let mut total = vec![0usize; nv];
    let mut nn = vec![0usize; nv];
    for v in 0..nv {
        total[map[v]] += 1;
        nn[map[v]] += usize::from(f.nonnull.contains(&v));
    }
    f.nonnull = (0..nv).filter(|&r| map[r] == r && total[r] > 0 && nn[r] == total[r]).collect();
    for b in &mut f.blocks {
        for i in &mut b.insts {
            map_uses(i, &mut |u| *u = map[*u]);
            map_def(i, &mut |d| *d = map[*d]);
        }
        let fix = |v: &mut Val| {
            if let Val::V(x) = v {
                *x = map[*x];
            }
        };
        match &mut b.term {
            Term::Ret(v) => fix(v),
            Term::Br(_, a, c, ..) | Term::FBr(_, a, c, ..) => {
                fix(a);
                fix(c);
            }
            Term::Jmp(_) | Term::Trap(_) => {}
        }
    }
    true
}

/// The expression an instruction computes, as a hashable key (its result register left out), or `None`
/// for anything that is not a pure operation on registers and constants.
fn expr_key(i: &Inst) -> Option<String> {
    match i {
        Inst::Bin(_, op, a, b) => Some(format!("B{op:?} {a:?} {b:?}")),
        Inst::Neg(_, a) => Some(format!("N {a:?}")),
        Inst::Compl(_, a) => Some(format!("C {a:?}")),
        Inst::NotB(_, a) => Some(format!("T {a:?}")),
        Inst::Cmp(_, cc, a, b) => Some(format!("P{cc:?} {a:?} {b:?}")),
        Inst::FBin(_, op, a, b) => Some(format!("F{op:?} {a:?} {b:?}")),
        Inst::FNeg(_, a) => Some(format!("G {a:?}")),
        Inst::FCmp(_, cc, a, b) => Some(format!("Q{cc:?} {a:?} {b:?}")),
        Inst::CvtIF(_, a) => Some(format!("I {a:?}")),
        Inst::DivTest(_, a, c) => Some(format!("D {a:?} {c}")),
        _ => None,
    }
}

/// Common-subexpression elimination over extended basic blocks: a block whose only predecessor is another block starts
/// with the expressions that block had computed (the squares a loop test computes are not computed again in the body).
fn cse(f: &mut IrFunc) -> bool {
    type Avail = HashMap<String, (V, Vec<V>)>;
    let n = f.blocks.len();
    let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for s in succs(&blk.term) {
            preds[s].push(b);
        }
    }
    // depth-first order from the entry: a block comes after its only predecessor
    let mut order: Vec<usize> = Vec::new();
    let mut seen = vec![false; n];
    let mut stack = vec![0usize];
    while let Some(b) = stack.pop() {
        if std::mem::replace(&mut seen[b], true) {
            continue;
        }
        order.push(b);
        for s in succs(&f.blocks[b].term).into_iter().rev() {
            stack.push(s);
        }
    }
    let mut out: Vec<Option<Avail>> = vec![None; n];
    let mut changed = false;
    for b in order.into_iter().chain((0..n).filter(|&x| !seen[x])) {
        // key -> (register holding the value, the registers the key reads)
        let mut avail: Avail = match preds[b].as_slice() {
            [p] if *p != b => out[*p].clone().unwrap_or_default(),
            _ => Avail::new(),
        };
        for inst in &mut f.blocks[b].insts {
            let key = expr_key(inst);
            let d = def(inst);
            if let (Some(k), Some(d)) = (&key, d) {
                if let Some((prev, _)) = avail.get(k) {
                    *inst = Inst::Mov(d, Val::V(*prev));
                    changed = true;
                }
            }
            if let Some(d) = d {
                avail.retain(|_, (v, reads)| *v != d && !reads.contains(&d));
                if let (Some(k), Inst::Bin(..) | Inst::Neg(..) | Inst::Compl(..) | Inst::NotB(..) | Inst::Cmp(..) | Inst::FBin(..) | Inst::FNeg(..) | Inst::FCmp(..) | Inst::CvtIF(..) | Inst::DivTest(..)) = (key, &*inst) {
                    let reads = uses(inst);
                    if !reads.contains(&d) {
                        avail.insert(k, (d, reads));
                    }
                }
            }
        }
        out[b] = Some(avail);
    }
    changed
}

/// Loop-invariant code motion (see the header of this file).
#[allow(clippy::needless_range_loop)]
fn hoist_invariants(f: &mut IrFunc) -> bool {
    let mut changed = false;
    let checked = f.checked;
    let mut h = 0;
    while h < f.blocks.len() {
        let n = f.blocks.len();
        let from_h = reach_from(f, h);
        let mut preds: Vec<Vec<usize>> = vec![vec![]; n];
        for (b, blk) in f.blocks.iter().enumerate() {
            for s in succs(&blk.term) {
                preds[s].push(b);
            }
        }
        // the loop: blocks on a cycle through `h`
        let in_loop: Vec<bool> = (0..n).map(|x| from_h[h] && (x == h || (from_h[x] && reach_from(f, x)[h]))).collect();
        let outside: Vec<usize> = preds[h].iter().copied().filter(|&p| !in_loop[p]).collect();
        let back = preds[h].iter().any(|&p| in_loop[p]);
        if !back || outside.len() != 1 || h == 0 {
            h += 1;
            continue;
        }
        let q = outside[0];
        // registers written in the loop, and how often each is written overall
        let mut ndefs = vec![0usize; f.nvregs];
        let mut written_in_loop = vec![false; f.nvregs];
        for (b, blk) in f.blocks.iter().enumerate() {
            for i in &blk.insts {
                if let Some(d) = def(i) {
                    ndefs[d] += 1;
                    if in_loop[b] {
                        written_in_loop[d] = true;
                    }
                }
            }
        }
        // does anything in the loop write memory (a store, or a call that may)? Then a load cannot move
        let clobbers = (0..n).any(|b| {
            in_loop[b]
                && f.blocks[b].insts.iter().any(|i| match i {
                    Inst::Store(..) => true,
                    Inst::Call(_, s, _) => !PURE_CALLS.contains(&s.as_str()),
                    _ => false,
                })
        });
        let mut hoisted: Vec<Inst> = Vec::new();
        let mut moved = vec![false; f.nvregs];
        loop {
            let mut progress = false;
            for b in 0..n {
                if !in_loop[b] {
                    continue;
                }
                let mut k = 0;
                while k < f.blocks[b].insts.len() {
                    let inst = &f.blocks[b].insts[k];
                    let pure = (expr_key(inst).is_some() && !can_trap(inst, checked))
                        || (!clobbers && matches!(inst, Inst::Load(_, Val::V(b), _, _, _) if f.nonnull.contains(b)));
                    let ok = pure
                        && def(inst).is_some_and(|d| ndefs[d] == 1 && d >= f.nparams)
                        && uses(inst).iter().all(|&u| !written_in_loop[u] || moved[u]);
                    if ok {
                        let inst = f.blocks[b].insts.remove(k);
                        let d = def(&inst).unwrap();
                        moved[d] = true;
                        hoisted.push(inst);
                        progress = true;
                    } else {
                        k += 1;
                    }
                }
            }
            if !progress {
                break;
            }
        }
        if hoisted.is_empty() {
            h += 1;
            continue;
        }
        changed = true;
        // the preheader: entered from `q` only, falls into `h`
        let pre = f.blocks.len();
        f.blocks.push(Block { insts: hoisted, term: Term::Jmp(h) });
        retarget_edge(&mut f.blocks[q].term, h, pre);
        h += 1;
    }
    changed
}

/// Redirect the edges of a terminator that go to `from` so that they go to `to`.
fn retarget_edge(t: &mut Term, from: usize, to: usize) {
    retarget(t, &|x| if x == from { to } else { x });
}

/// Blocks reachable from `from` (not counting `from` itself unless it is on a cycle).
fn reach_from(f: &IrFunc, from: usize) -> Vec<bool> {
    let mut seen = vec![false; f.blocks.len()];
    let mut stack = succs(&f.blocks[from].term);
    while let Some(x) = stack.pop() {
        if !std::mem::replace(&mut seen[x], true) {
            stack.extend(succs(&f.blocks[x].term));
        }
    }
    seen
}

/// Loop inversion: a block that only tests and branches (the header of a `while` or `for`) is copied
/// into the blocks that jump back to it, so each iteration ends in one conditional branch instead of a
/// jump followed by the test.
#[allow(clippy::needless_range_loop)]
fn rotate_loops(f: &mut IrFunc) -> bool {
    let mut changed = false;
    for h in 0..f.blocks.len() {
        if !f.blocks[h].insts.is_empty() || br_targets(&f.blocks[h].term).is_none() {
            continue;
        }
        let from_h = reach_from(f, h);
        let term = f.blocks[h].term.clone();
        for b in 0..f.blocks.len() {
            if b != h && from_h[b] && f.blocks[b].term == Term::Jmp(h) {
                f.blocks[b].term = term.clone();
                changed = true;
            }
        }
    }
    changed
}

/// Order the blocks so that a block's likelier successor follows it (a trace through the CFG:
/// loop bodies before their exits), which lets the emitter fall through instead of jumping. The
/// entry stays first.
/// A block that is rarely entered: it stops the program, or calls the slow path of a runtime routine.
fn is_cold(b: &Block) -> bool {
    matches!(b.term, Term::Trap(_)) || b.insts.iter().any(|i| matches!(i, Inst::Call(_, s, _) if COLD_CALLS.contains(&s.as_str())))
}

/// Runtime routines that read memory but never write what the program's loads read.
const PURE_CALLS: [&str; 4] = ["rt_list_get_slow", "rt_f2i", "rt_pow", "rt_float_rem"];

pub const COLD_CALLS: [&str; 3] = ["rt_list_get_slow", "rt_list_set", "rt_list_grow"];

fn layout(f: &mut IrFunc) {
    let n = f.blocks.len();
    let depth = super::range::loop_depth(f);
    let mut placed = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut pending = vec![0usize];
    while let Some(start) = pending.pop() {
        let mut b = start;
        while !placed[b] {
            placed[b] = true;
            order.push(b);
            let next = match &f.blocks[b].term {
                Term::Jmp(t) => Some(*t),
                t @ (Term::Br(..) | Term::FBr(..)) => {
                    let (y, nn) = br_targets(t).unwrap();
                    let cold = |x: usize| is_cold(&f.blocks[x]);
                    let pick = match (placed[y], placed[nn]) {
                        (true, true) => None,
                        (true, false) => Some(nn),
                        (false, true) => Some(y),
                        (false, false) if cold(y) != cold(nn) => Some(if cold(y) { nn } else { y }),
                        (false, false) => Some(if depth[y] > depth[nn] { y } else { nn }),
                    };
                    if let Some(p) = pick {
                        let other = if p == y { nn } else { y };
                        if !placed[other] {
                            pending.push(other);
                        }
                    }
                    pick
                }
                Term::Ret(_) | Term::Trap(_) => None,
            };
            match next {
                Some(t) => b = t,
                None => break,
            }
        }
    }
    if order.len() != n || order.iter().enumerate().all(|(i, &b)| i == b) {
        return;
    }
    let mut new_index = vec![0usize; n];
    for (i, &b) in order.iter().enumerate() {
        new_index[b] = i;
    }
    let mut old: Vec<Option<Block>> = std::mem::take(&mut f.blocks).into_iter().map(Some).collect();
    f.blocks = order.iter().map(|&b| old[b].take().unwrap()).collect();
    for b in &mut f.blocks {
        retarget(&mut b.term, &|t| new_index[t]);
    }
}

/// Blocks that lie on a cycle of the CFG.
fn in_cycle(f: &IrFunc) -> Vec<bool> {
    let n = f.blocks.len();
    (0..n)
        .map(|b| {
            let mut seen = vec![false; n];
            let mut stack = succs(&f.blocks[b].term);
            while let Some(x) = stack.pop() {
                if x == b {
                    return true;
                }
                if !std::mem::replace(&mut seen[x], true) {
                    stack.extend(succs(&f.blocks[x].term));
                }
            }
            false
        })
        .collect()
}

/// Whole-function propagation. A register with one definition `v = imm` is that constant wherever it
/// is read; one with one definition `v = s` is `s` wherever it is read when `s` itself cannot change
/// after it is set (a parameter nothing assigns, or a register defined once outside any loop).
fn gprop(f: &mut IrFunc) -> bool {
    let nv = f.nvregs;
    let mut ndefs = vec![0usize; nv];
    let mut def_block = vec![0usize; nv];
    for (bi, b) in f.blocks.iter().enumerate() {
        for i in &b.insts {
            if let Some(d) = def(i) {
                ndefs[d] += 1;
                def_block[d] = bi;
            }
        }
    }
    let cyc = in_cycle(f);
    let stable = |s: V| if s < f.nparams { ndefs[s] == 0 } else { ndefs[s] == 1 && !cyc[def_block[s]] };
    let mut map: HashMap<V, Val> = HashMap::new();
    for b in &f.blocks {
        for i in &b.insts {
            if let Inst::Mov(d, src) = i {
                if *d >= f.nparams && ndefs[*d] == 1 {
                    match src {
                        Val::Imm(_) => {
                            map.insert(*d, *src);
                        }
                        Val::V(s) if s != d && stable(*s) => {
                            map.insert(*d, *src);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    if map.is_empty() {
        return false;
    }
    // resolve chains
    let keys: Vec<V> = map.keys().copied().collect();
    for k in keys {
        let mut cur = map[&k];
        let mut hops = 0;
        while let Val::V(x) = cur {
            match map.get(&x) {
                Some(&n) if hops < 64 => {
                    cur = n;
                    hops += 1;
                }
                _ => break,
            }
        }
        map.insert(k, cur);
    }
    let mut changed = false;
    let mut fix = |v: &mut Val| {
        if let Val::V(x) = *v {
            if let Some(&n) = map.get(&x) {
                *v = n;
                changed = true;
            }
        }
    };
    for b in &mut f.blocks {
        for i in &mut b.insts {
            match i {
                Inst::Mov(_, a) | Inst::Neg(_, a) | Inst::Compl(_, a) | Inst::NotB(_, a) | Inst::FNeg(_, a) | Inst::CvtIF(_, a) | Inst::DivTest(_, a, _) => fix(a),
                Inst::Bin(_, _, a, c) | Inst::Cmp(_, _, a, c) | Inst::FBin(_, _, a, c) | Inst::FCmp(_, _, a, c) => {
                    fix(a);
                    fix(c);
                }
                Inst::Call(_, _, args) => args.iter_mut().for_each(&mut fix),
                Inst::GStore(_, a) => fix(a),
                Inst::GLoad(..) => {}
                Inst::Load(_, bs, ix, _, _) => {
                    fix(bs);
                    if let Some(ix) = ix {
                        fix(ix);
                    }
                }
                Inst::Store(bs, ix, _, v, _) => {
                    fix(bs);
                    if let Some(ix) = ix {
                        fix(ix);
                    }
                    fix(v);
                }
            }
        }
        match &mut b.term {
            Term::Ret(v) => fix(v),
            Term::Br(_, a, c, ..) | Term::FBr(_, a, c, ..) => {
                fix(a);
                fix(c);
            }
            Term::Jmp(_) | Term::Trap(_) => {}
        }
    }
    changed
}

fn sub(map: &HashMap<V, Val>, v: Val) -> Val {
    match v {
        Val::V(x) => map.get(&x).copied().unwrap_or(v),
        _ => v,
    }
}

/// The value of `a op b` when computing it cannot trap.
fn const_bin(op: BinOp, x: i64, y: i64, checked: bool) -> Option<i64> {
    match op {
        BinOp::Add => {
            if checked {
                x.checked_add(y)
            } else {
                Some(x.wrapping_add(y))
            }
        }
        BinOp::Sub => {
            if checked {
                x.checked_sub(y)
            } else {
                Some(x.wrapping_sub(y))
            }
        }
        BinOp::Mul => {
            if checked {
                x.checked_mul(y)
            } else {
                Some(x.wrapping_mul(y))
            }
        }
        BinOp::AddW => Some(x.wrapping_add(y)),
        BinOp::SubW => Some(x.wrapping_sub(y)),
        BinOp::MulW => Some(x.wrapping_mul(y)),
        BinOp::UDiv => (x >= 0 && y > 0).then(|| x / y),
        BinOp::UMod => (x >= 0 && y > 0).then(|| x % y),
        BinOp::Div => x.checked_div(y),
        BinOp::Mod => x.checked_rem(y),
        BinOp::And => Some(x & y),
        BinOp::Or => Some(x | y),
        BinOp::Xor => Some(x ^ y),
        BinOp::Shl => (0..64).contains(&y).then(|| ((x as u64) << y) as i64),
        BinOp::Shr => (0..64).contains(&y).then(|| x >> y),
    }
}

fn fold(i: &mut Inst, checked: bool) {
    match i.clone() {
        Inst::Bin(d, op, a, b) => {
            let (a, b) = if op.commutative() && matches!(a, Val::Imm(_)) && matches!(b, Val::V(_)) { (b, a) } else { (a, b) };
            if let (Val::Imm(x), Val::Imm(y)) = (a, b) {
                if let Some(r) = const_bin(op, x, y, checked) {
                    *i = Inst::Mov(d, Val::Imm(r));
                    return;
                }
            }
            *i = match (op, a, b) {
                (BinOp::Add | BinOp::Sub | BinOp::AddW | BinOp::SubW | BinOp::Or | BinOp::Xor | BinOp::Shl | BinOp::Shr, x, Val::Imm(0))
                | (BinOp::Mul | BinOp::MulW | BinOp::Div | BinOp::UDiv, x, Val::Imm(1))
                | (BinOp::And, x, Val::Imm(-1)) => Inst::Mov(d, x),
                (BinOp::Mul | BinOp::MulW | BinOp::And, _, Val::Imm(0)) | (BinOp::Mod | BinOp::UMod, _, Val::Imm(1)) => Inst::Mov(d, Val::Imm(0)),
                (BinOp::Sub | BinOp::SubW | BinOp::Xor, Val::V(x), Val::V(y)) if x == y => Inst::Mov(d, Val::Imm(0)),
                _ => Inst::Bin(d, op, a, b),
            };
        }
        Inst::Neg(d, Val::Imm(a)) => {
            if !checked {
                *i = Inst::Mov(d, Val::Imm(a.wrapping_neg()));
            } else if let Some(r) = a.checked_neg() {
                *i = Inst::Mov(d, Val::Imm(r));
            }
        }
        Inst::Compl(d, Val::Imm(a)) => *i = Inst::Mov(d, Val::Imm(!a)),
        Inst::NotB(d, Val::Imm(a)) => *i = Inst::Mov(d, Val::Imm(a ^ 1)),
        Inst::Cmp(d, cc, a, b) => {
            let (cc, a, b) = if matches!(a, Val::Imm(_)) && matches!(b, Val::V(_)) { (cc.mirror(), b, a) } else { (cc, a, b) };
            *i = match (a, b) {
                (Val::Imm(x), Val::Imm(y)) => Inst::Mov(d, Val::Imm(cc.holds(x, y) as i64)),
                (Val::V(x), Val::V(y)) if x == y => Inst::Mov(d, Val::Imm(cc.holds(0, 0) as i64)),
                _ => Inst::Cmp(d, cc, a, b),
            };
        }
        _ => {}
    }
}

fn propagate(f: &mut IrFunc) -> bool {
    let checked = f.checked;
    let mut changed = false;
    for b in &mut f.blocks {
        let mut map: HashMap<V, Val> = HashMap::new();
        for inst in &mut b.insts {
            let before = inst.clone();
            match inst {
                Inst::Mov(_, s) => *s = sub(&map, *s),
                Inst::Neg(_, a) | Inst::Compl(_, a) | Inst::NotB(_, a) | Inst::FNeg(_, a) | Inst::CvtIF(_, a) | Inst::DivTest(_, a, _) => *a = sub(&map, *a),
                Inst::Bin(_, _, a, c) | Inst::Cmp(_, _, a, c) | Inst::FBin(_, _, a, c) | Inst::FCmp(_, _, a, c) => {
                    *a = sub(&map, *a);
                    *c = sub(&map, *c);
                }
                Inst::Call(_, _, args) => args.iter_mut().for_each(|a| *a = sub(&map, *a)),
                Inst::GStore(_, a) => *a = sub(&map, *a),
                Inst::GLoad(..) => {}
                Inst::Load(_, bs, ix, _, _) => {
                    *bs = sub(&map, *bs);
                    if let Some(ix) = ix {
                        *ix = sub(&map, *ix);
                    }
                }
                Inst::Store(bs, ix, _, v, _) => {
                    *bs = sub(&map, *bs);
                    if let Some(ix) = ix {
                        *ix = sub(&map, *ix);
                    }
                    *v = sub(&map, *v);
                }
            }
            fold(inst, checked);
            if *inst != before {
                changed = true;
            }
            if let Some(d) = def(inst) {
                map.remove(&d);
                map.retain(|_, val| *val != Val::V(d));
            }
            if let Inst::Mov(d, s) = inst {
                if *s != Val::V(*d) {
                    map.insert(*d, *s);
                }
            }
        }
        let before = b.term.clone();
        match &mut b.term {
            Term::Ret(v) => *v = sub(&map, *v),
            Term::Br(cc, a, c, t, e) => {
                *a = sub(&map, *a);
                *c = sub(&map, *c);
                if matches!(a, Val::Imm(_)) && matches!(c, Val::V(_)) {
                    std::mem::swap(a, c);
                    *cc = cc.mirror();
                }
                if let (Val::Imm(x), Val::Imm(y)) = (*a, *c) {
                    b.term = Term::Jmp(if cc.holds(x, y) { *t } else { *e });
                } else if matches!((*a, *c), (Val::V(x), Val::V(y)) if x == y) {
                    b.term = Term::Jmp(if cc.holds(0, 0) { *t } else { *e });
                } else if t == e {
                    b.term = Term::Jmp(*t);
                }
            }
            Term::FBr(_, a, c, t, e) => {
                *a = sub(&map, *a);
                *c = sub(&map, *c);
                if t == e {
                    b.term = Term::Jmp(*t);
                }
            }
            Term::Jmp(_) | Term::Trap(_) => {}
        }
        if b.term != before {
            changed = true;
        }
    }
    changed
}

fn retarget(t: &mut Term, map: &impl Fn(usize) -> usize) {
    match t {
        Term::Jmp(b) => *b = map(*b),
        Term::Br(_, _, _, a, c) | Term::FBr(_, _, _, a, c) => {
            *a = map(*a);
            *c = map(*c);
        }
        Term::Ret(_) | Term::Trap(_) => {}
    }
}

fn simplify_cfg(f: &mut IrFunc) -> bool {
    let mut changed = false;
    // thread jumps through empty blocks
    let n = f.blocks.len();
    let mut fwd: Vec<usize> = (0..n).collect();
    for (b, slot) in fwd.iter_mut().enumerate() {
        let mut cur = b;
        let mut hops = 0;
        while f.blocks[cur].insts.is_empty() && hops < n {
            match f.blocks[cur].term {
                Term::Jmp(t) if t != cur => {
                    cur = t;
                    hops += 1;
                }
                _ => break,
            }
        }
        if hops < n {
            *slot = cur;
        }
    }
    for b in 0..n {
        let before = f.blocks[b].term.clone();
        retarget(&mut f.blocks[b].term, &|t| fwd[t]);
        if let Some((t, e)) = br_targets(&f.blocks[b].term) {
            if t == e {
                f.blocks[b].term = Term::Jmp(t);
            }
        }
        if f.blocks[b].term != before {
            changed = true;
        }
    }
    // merge a block into its only predecessor
    loop {
        let mut preds = vec![0usize; n];
        let mut reach = vec![false; n];
        let mut stack = vec![0usize];
        while let Some(b) = stack.pop() {
            if std::mem::replace(&mut reach[b], true) {
                continue;
            }
            for s in succs(&f.blocks[b].term) {
                stack.push(s);
            }
        }
        for (b, &r) in reach.iter().enumerate() {
            if r {
                for s in succs(&f.blocks[b].term) {
                    preds[s] += 1;
                }
            }
        }
        let mut merged = false;
        for a in 0..n {
            if !reach[a] {
                continue;
            }
            if let Term::Jmp(b) = f.blocks[a].term {
                if b != a && b != 0 && preds[b] == 1 && reach[b] {
                    let moved = std::mem::take(&mut f.blocks[b].insts);
                    let term = std::mem::replace(&mut f.blocks[b].term, Term::Ret(Val::Imm(0)));
                    f.blocks[a].insts.extend(moved);
                    f.blocks[a].term = term;
                    merged = true;
                    changed = true;
                    break;
                }
            }
        }
        if !merged {
            break;
        }
    }
    // drop unreachable blocks, keeping the order
    let mut reach = vec![false; n];
    let mut stack = vec![0usize];
    while let Some(b) = stack.pop() {
        if std::mem::replace(&mut reach[b], true) {
            continue;
        }
        for s in succs(&f.blocks[b].term) {
            stack.push(s);
        }
    }
    if reach.iter().any(|r| !r) {
        let mut new_index = vec![usize::MAX; n];
        let mut k = 0;
        for b in 0..n {
            if reach[b] {
                new_index[b] = k;
                k += 1;
            }
        }
        let old = std::mem::take(&mut f.blocks);
        f.blocks = old.into_iter().enumerate().filter(|(i, _)| reach[*i]).map(|(_, b)| b).collect();
        for b in &mut f.blocks {
            retarget(&mut b.term, &|t| new_index[t]);
        }
        changed = true;
    }
    changed
}

fn coalesce(f: &mut IrFunc) -> bool {
    let mut nreads = vec![0usize; f.nvregs];
    let mut ndefs = vec![0usize; f.nvregs];
    for b in &f.blocks {
        for i in &b.insts {
            for u in uses(i) {
                nreads[u] += 1;
            }
            if let Some(d) = def(i) {
                ndefs[d] += 1;
            }
        }
        for u in term_uses(&b.term) {
            nreads[u] += 1;
        }
    }
    let mut changed = false;
    for b in &mut f.blocks {
        let mut i = 0;
        while i + 1 < b.insts.len() {
            if let Inst::Mov(v, Val::V(t)) = b.insts[i + 1].clone() {
                if t != v && nreads[t] == 1 && ndefs[t] == 1 && def(&b.insts[i]) == Some(t) && t >= f.nparams {
                    match &mut b.insts[i] {
                        Inst::Mov(d, _) | Inst::Bin(d, ..) | Inst::Neg(d, _) | Inst::Compl(d, _) | Inst::NotB(d, _) | Inst::Cmp(d, ..) => *d = v,
                        Inst::FBin(d, ..) | Inst::FNeg(d, _) | Inst::FCmp(d, ..) | Inst::CvtIF(d, _) | Inst::DivTest(d, ..) => *d = v,
                        Inst::Call(d, ..) => *d = Some(v),
                        Inst::GLoad(d, _) | Inst::Load(d, ..) => *d = v,
                        Inst::GStore(..) | Inst::Store(..) => unreachable!(),
                    }
                    b.insts.remove(i + 1);
                    changed = true;
                    continue;
                }
            }
            i += 1;
        }
    }
    changed
}

fn can_trap(i: &Inst, checked: bool) -> bool {
    match i {
        Inst::Bin(_, op, _, b) => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => checked,
            BinOp::Div | BinOp::Mod => !matches!(b, Val::Imm(c) if *c != 0 && *c != -1),
            BinOp::Shl | BinOp::Shr => checked && !matches!(b, Val::Imm(k) if (0..64).contains(k)),
            BinOp::AddW | BinOp::SubW | BinOp::MulW | BinOp::UDiv | BinOp::UMod | BinOp::And | BinOp::Or | BinOp::Xor => false,
        },
        Inst::Neg(..) => checked,
        Inst::Call(..) => true,
        Inst::Mov(..) | Inst::Compl(..) | Inst::NotB(..) | Inst::Cmp(..) | Inst::GLoad(..) | Inst::Load(..) => false,
        Inst::FBin(..) | Inst::FNeg(..) | Inst::FCmp(..) | Inst::CvtIF(..) | Inst::DivTest(..) => false,
        Inst::GStore(..) | Inst::Store(..) => true,
    }
}

fn dce(f: &mut IrFunc) -> bool {
    let live = liveness(f);
    let checked = f.checked;
    let mut changed = false;
    for (bi, b) in f.blocks.iter_mut().enumerate() {
        let mut alive = live.live_out[bi].clone();
        for u in term_uses(&b.term) {
            alive[u] = true;
        }
        let mut keep: Vec<bool> = vec![true; b.insts.len()];
        for k in (0..b.insts.len()).rev() {
            let inst = &mut b.insts[k];
            if matches!(inst, Inst::Mov(d, Val::V(s)) if d == s) {
                keep[k] = false;
                changed = true;
                continue;
            }
            match def(inst) {
                Some(d) if !alive[d] => {
                    if let Inst::Call(dst, ..) = inst {
                        *dst = None; // the call stays, its unused result does not
                        changed = true;
                    } else if !can_trap(inst, checked) {
                        keep[k] = false;
                        changed = true;
                        continue;
                    }
                }
                _ => {}
            }
            if let Some(d) = def(inst) {
                alive[d] = false;
            }
            for u in uses(inst) {
                alive[u] = true;
            }
        }
        if keep.iter().any(|k| !k) {
            let mut it = keep.iter();
            b.insts.retain(|_| *it.next().unwrap());
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func(checked: bool, nparams: usize, nvregs: usize, insts: Vec<Inst>, term: Term) -> IrFunc {
        IrFunc { sym: "f".into(), nparams, blocks: vec![Block { insts, term }], nvregs, vt: vec![T::I64; nvregs], wrap: None, checked, msgs: vec![], nonnull: Default::default() }
    }

    #[test]
    fn constants_fold_and_propagate() {
        let mut f = func(
            true,
            0,
            3,
            vec![Inst::Mov(0, Val::Imm(6)), Inst::Bin(1, BinOp::Mul, Val::V(0), Val::Imm(7)), Inst::Bin(2, BinOp::Add, Val::V(1), Val::Imm(0))],
            Term::Ret(Val::V(2)),
        );
        optimize(&mut f, &HashMap::new());
        assert!(f.blocks[0].insts.is_empty());
        assert_eq!(f.blocks[0].term, Term::Ret(Val::Imm(42)));
    }

    #[test]
    fn an_overflowing_constant_operation_is_kept_so_it_still_traps() {
        let big = i64::MAX;
        let mut f = func(true, 0, 1, vec![Inst::Bin(0, BinOp::Add, Val::Imm(big), Val::Imm(1))], Term::Ret(Val::V(0)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].insts.len(), 1, "{:?}", f.blocks[0]);
        // in a release build it wraps, and folds
        let mut f = func(false, 0, 1, vec![Inst::Bin(0, BinOp::Add, Val::Imm(big), Val::Imm(1))], Term::Ret(Val::V(0)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].term, Term::Ret(Val::Imm(i64::MIN)));
    }

    #[test]
    fn a_dead_operation_that_can_trap_is_not_removed() {
        // v1 = p0 + p0 is unused, but in a checked build it may overflow
        let mut f = func(true, 1, 2, vec![Inst::Bin(1, BinOp::Add, Val::V(0), Val::V(0))], Term::Ret(Val::Imm(0)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].insts.len(), 1);
        // in a release build nothing can trap, so it goes
        let mut f = func(false, 1, 2, vec![Inst::Bin(1, BinOp::Add, Val::V(0), Val::V(0))], Term::Ret(Val::Imm(0)));
        optimize(&mut f, &HashMap::new());
        assert!(f.blocks[0].insts.is_empty());
        // a division by a variable can always trap
        let mut f = func(false, 2, 3, vec![Inst::Bin(2, BinOp::Div, Val::V(0), Val::V(1))], Term::Ret(Val::Imm(0)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].insts.len(), 1);
    }

    #[test]
    fn division_edge_cases_are_not_folded() {
        for (a, b) in [(5, 0), (i64::MIN, -1)] {
            let mut f = func(true, 0, 1, vec![Inst::Bin(0, BinOp::Div, Val::Imm(a), Val::Imm(b))], Term::Ret(Val::V(0)));
            optimize(&mut f, &HashMap::new());
            assert_eq!(f.blocks[0].insts.len(), 1, "{a} // {b}");
        }
        let mut f = func(true, 0, 1, vec![Inst::Bin(0, BinOp::Div, Val::Imm(-7), Val::Imm(2))], Term::Ret(Val::V(0)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].term, Term::Ret(Val::Imm(-3)), "truncates toward zero");
    }

    #[test]
    fn branches_on_constants_and_empty_blocks_disappear() {
        let f0 = Block { insts: vec![], term: Term::Br(Cc::Lt, Val::Imm(1), Val::Imm(2), 1, 2) };
        let f1 = Block { insts: vec![], term: Term::Ret(Val::Imm(10)) };
        let f2 = Block { insts: vec![], term: Term::Ret(Val::Imm(20)) };
        let mut f = IrFunc { sym: "f".into(), nparams: 0, blocks: vec![f0, f1, f2], nvregs: 0, vt: vec![], wrap: None, checked: true, msgs: vec![], nonnull: Default::default() };
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks.len(), 1);
        assert_eq!(f.blocks[0].term, Term::Ret(Val::Imm(10)));
    }

    #[test]
    fn copies_are_forwarded_and_temporaries_coalesced() {
        // t = a + 1; v = t; return v  ->  v = a + 1; return v
        let mut f = func(true, 1, 3, vec![Inst::Bin(1, BinOp::Add, Val::V(0), Val::Imm(1)), Inst::Mov(2, Val::V(1))], Term::Ret(Val::V(2)));
        optimize(&mut f, &HashMap::new());
        assert_eq!(f.blocks[0].insts.len(), 1, "{:?}", f.blocks[0]);
    }

    #[test]
    fn a_repeated_pure_operation_is_computed_once() {
        // v2 = p0 ^ p1; v3 = p0 ^ p1; return v2 + v3
        let mut f = func(
            false,
            2,
            5,
            vec![
                Inst::Bin(2, BinOp::Xor, Val::V(0), Val::V(1)),
                Inst::Bin(3, BinOp::Xor, Val::V(0), Val::V(1)),
                Inst::Bin(4, BinOp::AddW, Val::V(2), Val::V(3)),
            ],
            Term::Ret(Val::V(4)),
        );
        optimize(&mut f, &HashMap::new());
        let xors = f.blocks.iter().flat_map(|b| &b.insts).filter(|i| matches!(i, Inst::Bin(_, BinOp::Xor, ..))).count();
        assert_eq!(xors, 1, "{f:?}");
    }

    #[test]
    fn an_operation_is_not_reused_after_an_operand_changed() {
        // v2 = p0 ^ p1; p0 = 5; v3 = p0 ^ p1  (different value)
        let mut f = func(
            false,
            2,
            5,
            vec![
                Inst::Bin(2, BinOp::Xor, Val::V(0), Val::V(1)),
                Inst::Mov(0, Val::Imm(5)),
                Inst::Bin(3, BinOp::Xor, Val::V(0), Val::V(1)),
                Inst::Bin(4, BinOp::AddW, Val::V(2), Val::V(3)),
            ],
            Term::Ret(Val::V(4)),
        );
        optimize(&mut f, &HashMap::new());
        let xors = f.blocks.iter().flat_map(|b| &b.insts).filter(|i| matches!(i, Inst::Bin(_, BinOp::Xor, ..))).count();
        assert_eq!(xors, 2, "{f:?}");
    }

    #[test]
    fn an_invariant_operation_leaves_the_loop_but_a_trapping_one_stays() {
        // b0: i = 0; jmp b1        b1: t = p0 ^ p1; i += 1; br i < p2 -> b1, b2      b2: ret t
        let build = |op: BinOp| {
            let b0 = Block { insts: vec![Inst::Mov(3, Val::Imm(0))], term: Term::Jmp(1) };
            let b1 = Block {
                insts: vec![Inst::Bin(4, op, Val::V(0), Val::V(1)), Inst::Bin(3, BinOp::AddW, Val::V(3), Val::Imm(1))],
                term: Term::Br(Cc::Lt, Val::V(3), Val::V(2), 1, 2),
            };
            let b2 = Block { insts: vec![], term: Term::Ret(Val::V(4)) };
            IrFunc { sym: "f".into(), nparams: 3, blocks: vec![b0, b1, b2], nvregs: 5, vt: vec![T::I64; 5], wrap: None, checked: true, msgs: vec![], nonnull: Default::default() }
        };
        let in_loop = |f: &IrFunc, op: BinOp| {
            // the blocks on the cycle: the ones that can reach themselves
            (0..f.blocks.len()).any(|b| {
                let reach = reach_from(f, b);
                reach[b] && f.blocks[b].insts.iter().any(|i| matches!(i, Inst::Bin(_, o, ..) if *o == op))
            })
        };
        let mut f = build(BinOp::Xor);
        optimize(&mut f, &HashMap::new());
        assert!(!in_loop(&f, BinOp::Xor), "xor stays in the loop: {f:?}");
        let mut f = build(BinOp::Add); // can overflow in a checked build: must not move
        optimize(&mut f, &HashMap::new());
        assert!(in_loop(&f, BinOp::Add), "a trapping add left the loop: {f:?}");
    }
}
