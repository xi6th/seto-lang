//! Liveness, live intervals and a linear-scan register allocator.
//!
//! Registers: `rax`, `rcx`, `rdx` are scratch (division, shifts, moves through memory) and never
//! allocated. A value that is live across a call goes in a callee-saved register (`rbx`, `r12`..`r15`)
//! or in memory; any other value prefers a caller-saved one (`rsi`, `rdi`, `r8`..`r11`). When no
//! register is free, the interval with the smallest use count (each use weighted by loop depth, 10^d)
//! goes to a stack slot, which may be the one being allocated.

use super::*;

pub const CS: [&str; 5] = ["rbx", "r12", "r13", "r14", "r15"];
pub const CR: [&str; 6] = ["rsi", "rdi", "r8", "r9", "r10", "r11"];
/// `xmm0` and `xmm1` are scratch. All SSE registers are caller-saved, so an `f64` live across a call
/// is kept in memory.
pub const XR: [&str; 14] = ["xmm2", "xmm3", "xmm4", "xmm5", "xmm6", "xmm7", "xmm8", "xmm9", "xmm10", "xmm11", "xmm12", "xmm13", "xmm14", "xmm15"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loc {
    Reg(&'static str),
    Spill(usize),
    /// Never read or written.
    Unused,
}

pub struct Alloc {
    pub loc: Vec<Loc>,
    pub nspill: usize,
    /// Callee-saved registers the function uses (saved in the prologue, restored before each `ret`).
    pub saved: Vec<&'static str>,
}

pub fn def(i: &Inst) -> Option<V> {
    match i {
        Inst::Mov(d, _) | Inst::Bin(d, ..) | Inst::Neg(d, _) | Inst::Compl(d, _) | Inst::NotB(d, _) | Inst::Cmp(d, ..) => Some(*d),
        Inst::Call(d, ..) => *d,
        Inst::FBin(d, ..) | Inst::FNeg(d, _) | Inst::FCmp(d, ..) | Inst::CvtIF(d, _) | Inst::DivTest(d, ..) => Some(*d),
        Inst::GLoad(d, _) | Inst::Load(d, ..) => Some(*d),
        Inst::GStore(..) | Inst::Store(..) => None,
    }
}

fn push_val(v: &Val, out: &mut Vec<V>) {
    if let Val::V(x) = v {
        out.push(*x);
    }
}

pub fn uses(i: &Inst) -> Vec<V> {
    let mut out = Vec::new();
    match i {
        Inst::Mov(_, a) | Inst::Neg(_, a) | Inst::Compl(_, a) | Inst::NotB(_, a) | Inst::FNeg(_, a) | Inst::CvtIF(_, a) | Inst::DivTest(_, a, _) => push_val(a, &mut out),
        Inst::Bin(_, _, a, b) | Inst::Cmp(_, _, a, b) | Inst::FBin(_, _, a, b) | Inst::FCmp(_, _, a, b) => {
            push_val(a, &mut out);
            push_val(b, &mut out);
        }
        Inst::Call(_, _, args) => args.iter().for_each(|a| push_val(a, &mut out)),
        Inst::GLoad(..) => {}
        Inst::GStore(_, a) => push_val(a, &mut out),
        Inst::Load(_, b, i, _, _) => {
            push_val(b, &mut out);
            if let Some(i) = i {
                push_val(i, &mut out);
            }
        }
        Inst::Store(b, i, _, v, _) => {
            push_val(b, &mut out);
            if let Some(i) = i {
                push_val(i, &mut out);
            }
            push_val(v, &mut out);
        }
    }
    out
}

/// Apply `f` to every register an instruction reads.
pub fn map_uses(i: &mut Inst, f: &mut impl FnMut(&mut V)) {
    let mut val = |v: &mut Val| {
        if let Val::V(x) = v {
            f(x);
        }
    };
    match i {
        Inst::Mov(_, a) | Inst::Neg(_, a) | Inst::Compl(_, a) | Inst::NotB(_, a) | Inst::FNeg(_, a) | Inst::CvtIF(_, a) | Inst::DivTest(_, a, _) => val(a),
        Inst::Bin(_, _, a, b) | Inst::Cmp(_, _, a, b) | Inst::FBin(_, _, a, b) | Inst::FCmp(_, _, a, b) => {
            val(a);
            val(b);
        }
        Inst::Call(_, _, args) => args.iter_mut().for_each(val),
        Inst::GLoad(..) => {}
        Inst::GStore(_, a) => val(a),
        Inst::Load(_, b, i, _, _) => {
            val(b);
            if let Some(i) = i {
                val(i);
            }
        }
        Inst::Store(b, i, _, v, _) => {
            val(b);
            if let Some(i) = i {
                val(i);
            }
            val(v);
        }
    }
}

/// Apply `f` to the register an instruction writes, if any.
pub fn map_def(i: &mut Inst, f: &mut impl FnMut(&mut V)) {
    match i {
        Inst::Mov(d, _) | Inst::Bin(d, ..) | Inst::Neg(d, _) | Inst::Compl(d, _) | Inst::NotB(d, _) | Inst::Cmp(d, ..) => f(d),
        Inst::FBin(d, ..) | Inst::FNeg(d, _) | Inst::FCmp(d, ..) | Inst::CvtIF(d, _) | Inst::GLoad(d, _) | Inst::DivTest(d, ..) | Inst::Load(d, ..) => f(d),
        Inst::Call(d, ..) => {
            if let Some(d) = d {
                f(d)
            }
        }
        Inst::GStore(..) | Inst::Store(..) => {}
    }
}

pub fn term_uses(t: &Term) -> Vec<V> {
    let mut out = Vec::new();
    match t {
        Term::Jmp(_) => {}
        Term::Br(_, a, b, ..) | Term::FBr(_, a, b, ..) => {
            push_val(a, &mut out);
            push_val(b, &mut out);
        }
        Term::Ret(v) => push_val(v, &mut out),
        Term::Trap(_) => {}
    }
    out
}

pub fn succs(t: &Term) -> Vec<usize> {
    match t {
        Term::Jmp(b) => vec![*b],
        Term::Br(_, _, _, a, b) | Term::FBr(_, _, _, a, b) => vec![*a, *b],
        Term::Ret(_) | Term::Trap(_) => vec![],
    }
}

pub struct Liveness {
    pub live_in: Vec<Vec<bool>>,
    pub live_out: Vec<Vec<bool>>,
}

/// Which virtual registers are live at the start and the end of each block.
pub fn liveness(f: &IrFunc) -> Liveness {
    let n = f.blocks.len();
    let nv = f.nvregs;
    // per block: upward-exposed uses and definitions
    let mut upexp = vec![vec![false; nv]; n];
    let mut kill = vec![vec![false; nv]; n];
    for (b, blk) in f.blocks.iter().enumerate() {
        for i in &blk.insts {
            for u in uses(i) {
                if !kill[b][u] {
                    upexp[b][u] = true;
                }
            }
            if let Some(d) = def(i) {
                kill[b][d] = true;
            }
        }
        for u in term_uses(&blk.term) {
            if !kill[b][u] {
                upexp[b][u] = true;
            }
        }
    }
    let mut live_in = vec![vec![false; nv]; n];
    let mut live_out = vec![vec![false; nv]; n];
    loop {
        let mut changed = false;
        for b in (0..n).rev() {
            let mut out = vec![false; nv];
            for s in succs(&f.blocks[b].term) {
                for (o, i) in out.iter_mut().zip(&live_in[s]) {
                    *o |= *i;
                }
            }
            let inn: Vec<bool> = (0..nv).map(|v| upexp[b][v] || (out[v] && !kill[b][v])).collect();
            if out != live_out[b] || inn != live_in[b] {
                live_out[b] = out;
                live_in[b] = inn;
                changed = true;
            }
        }
        if !changed {
            return Liveness { live_in, live_out };
        }
    }
}

pub fn allocate(f: &IrFunc) -> Alloc {
    let nv = f.nvregs;
    let live = liveness(f);
    debug_assert_eq!(f.vt.len(), nv);
    // loop depth of each block: a backward edge (to a block at or before this one) encloses the range
    let depth = super::range::loop_depth(f);
    // Positions: instruction number `p` reads its operands at 2p and writes its result at 2p+1, so a value
    // read by an instruction may share a register with the value that instruction defines. The
    // parameters are all defined at 1 (the entry); the first instruction is number 1.
    let mut start = vec![usize::MAX; nv];
    let mut end = vec![0usize; nv];
    let mut weight = vec![0u64; nv];
    let mut calls: Vec<usize> = Vec::new(); // the read point (2p) of each call
    let touch = |v: V, p: usize, start: &mut Vec<usize>, end: &mut Vec<usize>| {
        start[v] = start[v].min(p);
        end[v] = end[v].max(p);
    };
    for p in 0..f.nparams {
        touch(p, 1, &mut start, &mut end);
    }
    let mut pos = 1;
    for (b, blk) in f.blocks.iter().enumerate() {
        let bstart = 2 * pos;
        let w = 10u64.pow(depth[b].min(4));
        for i in &blk.insts {
            for u in uses(i) {
                touch(u, 2 * pos, &mut start, &mut end);
                weight[u] += w;
            }
            if let Some(d) = def(i) {
                touch(d, 2 * pos + 1, &mut start, &mut end);
                weight[d] += w;
            }
            if matches!(i, Inst::Call(..)) {
                calls.push(2 * pos);
            }
            pos += 1;
        }
        for u in term_uses(&blk.term) {
            touch(u, 2 * pos, &mut start, &mut end);
            weight[u] += w;
        }
        let bend = 2 * pos + 1;
        pos += 1;
        for v in 0..nv {
            if live.live_in[b][v] {
                touch(v, bstart, &mut start, &mut end);
            }
            if live.live_out[b][v] {
                touch(v, bend, &mut start, &mut end);
            }
        }
    }
    for w in weight.iter_mut().take(f.nparams) {
        *w += 1;
    }

    // The registers whose value is still needed after some call: only those must survive it. (The interval
    // of a register may span a call it is not live across, e.g. a value defined after the call on the slow path.)
    let mut crossing = vec![false; nv];
    for (bi, blk) in f.blocks.iter().enumerate() {
        let mut alive = live.live_out[bi].clone();
        for u in term_uses(&blk.term) {
            alive[u] = true;
        }
        for i in blk.insts.iter().rev() {
            // the slow paths of list access (COLD_CALLS) keep every register: the emitter saves and restores the
            // allocated caller-saved ones around them, so values may live in any register across them
            if matches!(i, Inst::Call(_, s, _) if !super::opt::COLD_CALLS.contains(&s.as_str())) {
                for (v, &a) in alive.iter().enumerate() {
                    if a && def(i) != Some(v) {
                        crossing[v] = true;
                    }
                }
            }
            if let Some(d) = def(i) {
                alive[d] = false;
            }
            for u in uses(i) {
                alive[u] = true;
            }
        }
    }
    let mut hint: Vec<Option<V>> = vec![None; nv];
    for blk in &f.blocks {
        for i in &blk.insts {
            let src = match i {
                Inst::Mov(_, Val::V(a)) | Inst::Bin(_, _, Val::V(a), _) | Inst::Neg(_, Val::V(a)) | Inst::Compl(_, Val::V(a)) | Inst::NotB(_, Val::V(a)) => Some(*a),
                _ => None,
            };
            if let (Some(a), Some(d)) = (src, def(i)) {
                if hint[d].is_none() && a != d {
                    hint[d] = Some(a);
                }
            }
        }
    }
    let mut loc = vec![Loc::Unused; nv];
    // a parameter nothing reads needs no register (its only touch is the entry definition)
    let mut order: Vec<V> = (0..nv).filter(|&v| start[v] != usize::MAX && !(v < f.nparams && end[v] == 1)).collect();
    order.sort_by_key(|&v| (start[v], v));
    let mut free: Vec<&'static str> = CR.iter().chain(CS.iter()).chain(XR.iter()).copied().collect();
    let mut active: Vec<(usize, V, &'static str)> = Vec::new(); // (end, vreg, register)
    let is_cs = |r: &str| CS.contains(&r);
    for &v in &order {
        // intervals that ended before this start give their register back
        active.retain(|&(e, _, r)| {
            if e < start[v] {
                free.push(r);
                false
            } else {
                true
            }
        });
        // live across a call: defined at or before its read point and still live after it
        let crosses = crossing[v];
        let fl = f.vt[v] == T::F64;
        if fl && crosses {
            loc[v] = Loc::Spill(0); // every SSE register is clobbered by a call
            continue;
        }
        // an f64 takes an SSE register, anything else a general one (a callee-saved one when it crosses a call)
        let ok = |r: &str| if fl { r.starts_with("xmm") } else { !r.starts_with("xmm") && (!crosses || is_cs(r)) };
        // a parameter prefers the register it arrives in
        let arg = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"].get(v).copied().filter(|_| v < f.nparams && !fl);
        // a result prefers the register of the first operand of the instruction that computes it (when that
        // operand is not needed afterwards): the emitter then needs no move
        let hinted = hint[v].and_then(|src| match loc[src] {
            Loc::Reg(r) if free.contains(&r) && ok(r) => Some(r),
            _ => None,
        });
        let pick = arg
            .filter(|r| free.contains(r) && ok(r))
            .or(hinted)
            .or_else(|| XR.iter().chain(CR.iter()).chain(CS.iter()).find(|&&r| free.contains(&r) && ok(r)).copied());
        match pick {
            Some(r) => {
                free.retain(|&x| x != r);
                active.push((end[v], v, r));
                loc[v] = Loc::Reg(r);
            }
            None => {
                // spill the cheapest of the active intervals whose register this one may use, if it is
                // cheaper than this one; otherwise this one
                let victim = active.iter().enumerate().filter(|(_, &(_, _, r))| ok(r)).min_by_key(|(_, &(_, u, _))| weight[u]).map(|(i, &(_, u, r))| (i, u, r));
                match victim {
                    Some((i, u, r)) if weight[u] < weight[v] => {
                        loc[u] = Loc::Spill(0);
                        active[i] = (end[v], v, r);
                        loc[v] = Loc::Reg(r);
                    }
                    _ => loc[v] = Loc::Spill(0),
                }
            }
        }
    }
    let mut nspill = 0;
    for l in loc.iter_mut() {
        if let Loc::Spill(s) = l {
            *s = nspill;
            nspill += 1;
        }
    }
    let saved: Vec<&'static str> = CS.iter().copied().filter(|r| loc.contains(&Loc::Reg(r))).collect();
    Alloc { loc, nspill, saved }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn func(nparams: usize, nvregs: usize, insts: Vec<Inst>, term: Term) -> IrFunc {
        IrFunc { sym: "f".into(), nparams, blocks: vec![Block { insts, term }], nvregs, vt: vec![T::I64; nvregs], wrap: None, checked: true, msgs: vec![], nonnull: Default::default() }
    }

    #[test]
    fn two_live_parameters_never_share_a_register() {
        // fn(p0, p1): the first parameter is never read, the second is returned
        let f = func(2, 2, vec![], Term::Ret(Val::V(1)));
        let a = allocate(&f);
        assert_eq!(a.loc[0], Loc::Unused);
        assert!(matches!(a.loc[1], Loc::Reg(_)));
        // both read: they must differ
        let f = func(2, 3, vec![Inst::Bin(2, BinOp::Add, Val::V(0), Val::V(1))], Term::Ret(Val::V(2)));
        let a = allocate(&f);
        assert_ne!(a.loc[0], a.loc[1]);
    }

    #[test]
    fn a_value_read_by_an_instruction_may_share_a_register_with_its_result() {
        let f = func(1, 2, vec![Inst::Bin(1, BinOp::Add, Val::V(0), Val::Imm(1))], Term::Ret(Val::V(1)));
        let a = allocate(&f);
        assert_eq!(a.loc[0], a.loc[1]);
    }

    #[test]
    fn a_value_live_across_a_call_gets_a_callee_saved_register_or_memory() {
        let f = func(
            1,
            3,
            vec![Inst::Call(Some(1), "g".into(), vec![Val::Imm(1)]), Inst::Bin(2, BinOp::Add, Val::V(0), Val::V(1))],
            Term::Ret(Val::V(2)),
        );
        let a = allocate(&f);
        match a.loc[0] {
            Loc::Reg(r) => assert!(CS.contains(&r), "{r}"),
            Loc::Spill(_) => {}
            Loc::Unused => panic!("p0 is read after the call"),
        }
    }

    #[test]
    fn more_live_values_than_registers_spill_some() {
        // 14 values defined and all read at the end
        let n = 14;
        let mut insts = Vec::new();
        for v in 1..=n {
            insts.push(Inst::Mov(v, Val::Imm(v as i64)));
        }
        for v in 1..=n {
            insts.push(Inst::Bin(n + 1, BinOp::Add, Val::V(n + 1), Val::V(v)));
        }
        let f = func(0, n + 2, insts, Term::Ret(Val::V(n + 1)));
        let a = allocate(&f);
        assert!(a.nspill > 0);
        // registers handed out to simultaneously live values are all distinct
        let regs: Vec<_> = a.loc[1..=n].iter().filter_map(|l| if let Loc::Reg(r) = l { Some(*r) } else { None }).collect();
        let mut sorted = regs.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), regs.len());
    }

    #[test]
    fn an_f64_gets_an_sse_register_unless_it_lives_across_a_call() {
        // p0: f64 read after a call (memory), v2: f64 computed and returned at once (a register)
        let mut f = func(
            1,
            4,
            vec![
                Inst::Call(Some(1), "g".into(), vec![Val::Imm(1)]),
                Inst::FBin(2, FOp::Add, Val::V(0), Val::V(0)),
                Inst::FBin(3, FOp::Mul, Val::V(2), Val::V(2)),
            ],
            Term::Ret(Val::V(3)),
        );
        f.vt = vec![T::F64, T::I64, T::F64, T::F64];
        let a = allocate(&f);
        assert!(matches!(a.loc[0], Loc::Spill(_)), "{:?}", a.loc);
        match a.loc[3] {
            Loc::Reg(r) => assert!(r.starts_with("xmm"), "{r}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_integer_never_gets_an_sse_register() {
        let mut insts = Vec::new();
        for v in 1..=12 {
            insts.push(Inst::Mov(v, Val::Imm(v as i64)));
        }
        for v in 1..=12 {
            insts.push(Inst::Bin(13, BinOp::Add, Val::V(13), Val::V(v)));
        }
        let f = func(0, 14, insts, Term::Ret(Val::V(13)));
        let a = allocate(&f);
        assert!(a.loc.iter().all(|l| !matches!(l, Loc::Reg(r) if r.starts_with("xmm"))), "{:?}", a.loc);
    }
}
